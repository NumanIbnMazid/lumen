import { serve } from '@hono/node-server';
import { createApp } from './app.js';
import { StaticAuthVerifier, SupabaseJwtVerifier } from './auth/verifier.js';
import { generateSignerKeys, keysFromPrivatePem } from './crypto/signing.js';
import { InMemoryStore } from './db/memory.js';
import { loadEnv } from './env.js';
import { FakeBatchTranscriber } from './providers/batch.js';
import { FakeLlmGateway, HttpLlmGateway } from './providers/llm.js';
import { FakeSpeechmaticsMinter, HttpSpeechmaticsMinter } from './providers/speechmatics.js';

/**
 * Production-ish bootstrap. Uses real vendor adapters when keys are present and
 * Supabase JWT verification when configured; otherwise falls back to safe dev
 * fakes so the API can run locally without secrets.
 *
 * NOTE: the in-memory store is for dev only. Wire a Postgres-backed
 * ControlPlaneStore before serving real customers.
 */
export function buildDeps() {
  const env = loadEnv();
  const signer = env.signingPrivateKeyPem
    ? keysFromPrivatePem(env.signingPrivateKeyPem)
    : generateSignerKeys();

  const verifier =
    env.supabaseJwksUrl !== null
      ? new SupabaseJwtVerifier(env.supabaseJwksUrl, env.supabaseJwtIssuer)
      : new StaticAuthVerifier(new Map());

  const speechmatics = env.speechmaticsApiKey
    ? new HttpSpeechmaticsMinter(env.speechmaticsApiKey)
    : new FakeSpeechmaticsMinter();

  const llm = env.assemblyAiApiKey
    ? new HttpLlmGateway(env.assemblyAiApiKey)
    : new FakeLlmGateway();

  return {
    env,
    store: new InMemoryStore(),
    verifier,
    signer,
    speechmatics,
    llm,
    batch: new FakeBatchTranscriber(),
  };
}

if (process.argv[1]?.endsWith('server.ts') || process.argv[1]?.endsWith('server.js')) {
  const deps = buildDeps();
  const app = createApp(deps);
  serve({ fetch: app.fetch, port: deps.env.port });
  console.log(`[lumen-api] listening on :${deps.env.port}`);
}
