// End-to-end regression net for the ONE paid path (LUM-0043): drive the real app
// through capture → transcript → correction → sync → readiness for a single Pro
// user, proving every leg composes over the in-memory store. No new assets.
import { defaultRoutingPolicy } from '@lumen/ai-providers';
import type { Subscription } from '@lumen/shared-contracts';
import { describe, expect, it } from 'vitest';
import { type AppDeps, createApp } from './app.js';
import { StaticAuthVerifier } from './auth/verifier.js';
import type { PaddleBillingApi } from './billing/paddle-api.js';
import { generateSignerKeys } from './crypto/signing.js';
import { InMemoryStore } from './db/memory.js';
import type { ApiEnv } from './env.js';
import { FakeBatchTranscriber } from './providers/batch.js';
import { FakeLlmGateway } from './providers/llm.js';
import { FakeSpeechmaticsMinter } from './providers/speechmatics.js';

const NOW = 1_700_000_000_000;

function env(): ApiEnv {
  return {
    port: 0,
    databaseUrl: null,
    signingPrivateKeyPem: null,
    signingKeyId: 'test',
    snapshotTtlMs: 7 * 86_400_000,
    speechmaticsApiKey: null,
    speechmaticsRegion: 'eu1',
    languageDetectEnabled: false,
    elevenLabsApiKey: null,
    sonioxApiKey: null,
    relayWssBaseUrl: 'ws://127.0.0.1:8787/live-relay',
    assemblyAiApiKey: null,
    paddleWebhookSecret: 'test',
    paddleApiKey: 'api_test',
    paddleClientToken: null,
    paddleEnvironment: 'sandbox',
    paddlePriceByRevision: {},
    supabaseJwksUrl: null,
    supabaseJwtIssuer: null,
    corsOrigins: ['http://127.0.0.1:1440'],
    checkoutDefaultUrl: 'http://127.0.0.1:1450/checkout?plan=starter',
  };
}

function proSubscription(userId: string): Subscription {
  return {
    id: `sub_${userId}`,
    userId,
    orgId: null,
    paddleSubscriptionId: 'pad_1',
    paddleCustomerId: 'ctm_test',
    status: 'active',
    planRevisionId: 'rev_pro_1',
    currentPeriodEnd: NOW + 30 * 86_400_000,
    createdAt: NOW,
    canceledAt: null,
  };
}

// The paid path never calls Paddle; a throwing stub proves that and satisfies the type.
const unusedPaddle = new Proxy(
  {},
  {
    get() {
      return () => {
        throw new Error('paddle must not be called on the paid path');
      };
    },
  }
) as PaddleBillingApi;

function makeDeps(): AppDeps {
  const store = new InMemoryStore();
  store.seedSubscription(proSubscription('pro_user'));
  return {
    env: env(),
    store,
    verifier: new StaticAuthVerifier(
      new Map([['tok-pro', { userId: 'pro_user', isAdmin: false }]])
    ),
    signer: generateSignerKeys(),
    speechmatics: new FakeSpeechmaticsMinter(),
    llm: new FakeLlmGateway(),
    batch: new FakeBatchTranscriber(),
    paddleBilling: unusedPaddle,
    now: () => NOW,
    routingPolicy: defaultRoutingPolicy(NOW),
  };
}

const json = (body: unknown, method = 'POST'): RequestInit => ({
  method,
  headers: { 'content-type': 'application/json', authorization: 'Bearer tok-pro' },
  body: JSON.stringify(body),
});

describe('paid path end-to-end (Pro user)', () => {
  it('walks capture → transcript → correction → sync → readiness', async () => {
    const app = createApp(makeDeps());

    // 1. Capture — provision a live session token (stt.live).
    const token = await app.request('/session/token', json({ sessionId: 'e2e-s1' }));
    expect(token.status).toBe(200);
    expect(((await token.json()) as { token: string }).token).toContain('fake-rt-token');

    // 2. Transcript — batch transcription (stt.batch, multipart).
    const form = new FormData();
    form.set('meetingId', 'e2e-m1');
    form.set('durationSeconds', '30');
    form.set('language', 'bn');
    form.set('fallbackLanguage', 'en');
    form.set('reprocess', 'false');
    form.set('audio', new Blob([new Uint8Array([1, 2, 3])], { type: 'audio/wav' }), 'a.wav');
    const batch = await app.request('/transcribe/batch', {
      method: 'POST',
      headers: { authorization: 'Bearer tok-pro' },
      body: form,
    });
    expect(batch.status).toBe(200);
    expect(((await batch.json()) as { jobId: string }).jobId).toContain('fake-batch');

    // 3. Correction — sync a speaker correction (create at revision 1).
    const corr = await app.request(
      '/sync/speaker-corrections',
      json(
        {
          corrections: [
            {
              id: 'e2e-corr-1',
              meetingId: 'e2e-m1',
              segmentRef: 'seg-1',
              fromLabel: 'S2',
              toLabel: 'Rahim',
              namedSpeakerId: 'e2e-spk-1',
              correctedAt: NOW,
              deviceId: 'e2e-dev',
              baseRevision: 0,
            },
          ],
        },
        'PUT'
      )
    );
    expect(corr.status).toBe(200);

    // 4. Correction — sync the named-speaker profile the correction points at.
    const named = await app.request(
      '/sync/named-speakers',
      json(
        {
          speakers: [
            {
              id: 'e2e-spk-1',
              displayName: 'Rahim',
              embeddingRef: null,
              createdAt: NOW,
              updatedAt: NOW,
              deviceId: 'e2e-dev',
              baseRevision: 0,
            },
          ],
        },
        'PUT'
      )
    );
    expect(named.status).toBe(200);

    // Sync round-trips: both reads reflect the writes.
    const corrList = (await (
      await app.request('/sync/speaker-corrections', {
        headers: { authorization: 'Bearer tok-pro' },
      })
    ).json()) as { corrections: { toLabel: string }[] };
    expect(corrList.corrections).toHaveLength(1);
    expect(corrList.corrections[0]?.toLabel).toBe('Rahim');
    const namedList = (await (
      await app.request('/sync/named-speakers', { headers: { authorization: 'Bearer tok-pro' } })
    ).json()) as { speakers: { displayName: string }[] };
    expect(namedList.speakers[0]?.displayName).toBe('Rahim');

    // 5. Readiness — the diagnostic reflects a live, capable account. One session
    // is open (from step 1), still under the Pro concurrency limit of 2.
    const status = await app.request('/me/paid-path-status', {
      headers: { authorization: 'Bearer tok-pro' },
    });
    expect(status.status).toBe(200);
    const body = (await status.json()) as {
      planSlug: string;
      capabilities: { key: string; enabled: boolean }[];
    };
    expect(body.planSlug).toBe('pro');
    expect(body.capabilities.every((c) => c.enabled)).toBe(true);
  });
});
