import type { Server as HttpServer } from 'node:http';
import { serve } from '@hono/node-server';
import { defaultRoutingPolicy } from '@lumen/ai-providers';
import { createApp } from './app.js';
import { buildAuthVerifier } from './auth/verifier.js';
import { generateSignerKeys, keysFromPrivatePem } from './crypto/signing.js';
import { createControlPlaneStore } from './db/factory.js';
import { seedDevDashboardUsers } from './dev-seed.js';
import { loadEnv } from './env.js';
import { FakeBatchTranscriber, HttpSpeechmaticsBatchTranscriber } from './providers/batch.js';
import { HttpSpeechmaticsLanguageDetector } from './providers/language.js';
import { FakeLlmGateway, HttpLlmGateway } from './providers/llm.js';
import { FakeSpeechmaticsMinter, HttpSpeechmaticsMinter } from './providers/speechmatics.js';
import { attachLiveRelay } from './relay/live-relay.js';
import { startPricingMonitorScheduler } from './services/pricing-monitor.js';
import { ensureDefaultRoutingPolicy } from './services/seed-routing-policy.js';

export async function buildDeps() {
  const env = loadEnv();
  if (process.env.NODE_ENV === 'production') {
    if (!env.signingPrivateKeyPem) {
      throw new Error(
        'LUMEN_SIGNING_PRIVATE_KEY is required in production so desktop clients can verify signed entitlements/config'
      );
    }
    if (!env.supabaseJwksUrl && process.env.LUMEN_ALLOW_DEV_AUTH !== '1') {
      throw new Error(
        'LUMEN_SUPABASE_JWKS_URL is required in production; static dev auth is disabled'
      );
    }
  }
  const signer = env.signingPrivateKeyPem
    ? keysFromPrivatePem(env.signingPrivateKeyPem)
    : generateSignerKeys();

  const verifier = buildAuthVerifier(env.supabaseJwksUrl, env.supabaseJwtIssuer);

  const speechmatics = env.speechmaticsApiKey
    ? new HttpSpeechmaticsMinter(env.speechmaticsApiKey)
    : new FakeSpeechmaticsMinter();

  const llm = env.assemblyAiApiKey
    ? new HttpLlmGateway(env.assemblyAiApiKey)
    : new FakeLlmGateway();

  const { store, backend } = await createControlPlaneStore(env);
  if (backend === 'memory' && process.env.NODE_ENV !== 'production') {
    await seedDevDashboardUsers(store);
  }
  // LUM-0043: make the default routing policy concrete on first boot so the admin
  // editor + preview always load a real versioned policy. Idempotent — never
  // overwrites an operator-edited policy on restart.
  await ensureDefaultRoutingPolicy(store, Date.now());

  return {
    env,
    store,
    backend,
    verifier,
    signer,
    speechmatics,
    llm,
    batch: env.speechmaticsApiKey
      ? new HttpSpeechmaticsBatchTranscriber(env.speechmaticsApiKey)
      : new FakeBatchTranscriber(),
    // LUM-0051: real language auto-detection on `auto` batch requests. Gated on a key
    // AND the explicit LUMEN_LANGUAGE_DETECT opt-in — the LID adapter runs a full
    // transcription job, so enabling it double-transcribes `auto` requests (a cost the
    // operator opts into). Left undefined otherwise → the handler skips detection and
    // uses the declared/fallback language, exactly as before.
    languageDetector:
      env.speechmaticsApiKey && env.languageDetectEnabled
        ? new HttpSpeechmaticsLanguageDetector(env.speechmaticsApiKey, env.speechmaticsRegion)
        : undefined,
    // LUM-0043: wire the default vendor routing policy so batch transcription
    // resolves its vendor by capability on the live path. Dashboard-owned policy
    // persistence replaces this default in a follow-up.
    routingPolicy: defaultRoutingPolicy(Date.now()),
  };
}

async function main() {
  const deps = await buildDeps();
  const app = createApp(deps);
  const now = () => Date.now();
  const stopMonitor = startPricingMonitorScheduler(deps.store, now);
  const server = serve({ fetch: app.fetch, port: deps.env.port }) as unknown as HttpServer;
  // Audio relay fallback for server-proxy vendors: holds the vendor key, forwards
  // desktop PCM, streams normalized transcript frames back (LUM-0062).
  attachLiveRelay(server, {
    sonioxApiKey: deps.env.sonioxApiKey,
    assemblyAiApiKey: deps.env.assemblyAiApiKey,
    metaApiKey: deps.env.metaApiKey ?? null,
    signingPublicKey: deps.signer.publicKey,
  });
  console.log(`[lumen-api] listening on :${deps.env.port} (store=${deps.backend})`);
  if (!deps.env.speechmaticsApiKey) {
    console.warn(
      '[lumen-api] LUMEN_SPEECHMATICS_API_KEY is not set — live captions and batch STT will fail until a real Speechmatics key is configured'
    );
  }
  if (process.env.NODE_ENV !== 'production') {
    const paddle = deps.env.paddleClientToken
      ? `${deps.env.paddleClientToken.slice(0, 8)}… (${deps.env.paddleEnvironment})`
      : 'not set — add LUMEN_PADDLE_CLIENT_TOKEN to repo .env';
    console.log(`[lumen-api] paddle checkout: ${paddle}`);
  }
  process.on('SIGINT', () => stopMonitor());
  process.on('SIGTERM', () => stopMonitor());
}

if (process.argv[1]?.endsWith('server.ts') || process.argv[1]?.endsWith('server.js')) {
  main().catch((err) => {
    console.error('[lumen-api] fatal', err);
    process.exit(1);
  });
}
