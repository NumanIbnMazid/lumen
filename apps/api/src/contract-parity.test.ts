// Contract-parity net: the /sync/* + /me/paid-path-status responses the desktop
// Rust client (apps/desktop/src-tauri/src/cloud/sync.rs) deserializes MUST match
// the published zod schemas. Parsing real responses through the schemas catches
// wire drift before it reaches a client. (LUM-0025 / LUM-0051 / LUM-0043.)
import { defaultRoutingPolicy } from '@lumen/ai-providers';
import {
  AnnotationListResponse,
  AnnotationSyncResponse,
  NamedSpeakerListResponse,
  NamedSpeakerSyncResponse,
  PaidPathStatus,
  SpeakerCorrectionListResponse,
  SpeakerCorrectionSyncResponse,
  type Subscription,
} from '@lumen/shared-contracts';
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

const unusedPaddle = new Proxy(
  {},
  {
    get() {
      return () => {
        throw new Error('paddle must not be called here');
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

const put = (body: unknown): RequestInit => ({
  method: 'PUT',
  headers: { 'content-type': 'application/json', authorization: 'Bearer tok-pro' },
  body: JSON.stringify(body),
});
const get = (): RequestInit => ({ headers: { authorization: 'Bearer tok-pro' } });

const correctionWrite = {
  id: 'c1',
  meetingId: 'm1',
  segmentRef: 's1',
  fromLabel: 'S2',
  toLabel: 'Rahim',
  namedSpeakerId: null,
  correctedAt: NOW,
  deviceId: 'd',
  baseRevision: 0,
};
const speakerWrite = {
  id: 'spk1',
  displayName: 'Rahim',
  embeddingRef: null,
  createdAt: NOW,
  updatedAt: NOW,
  deviceId: 'd',
  baseRevision: 0,
};
const annotationWrite = {
  id: 'ann1',
  meetingId: 'm1',
  anchor: { segmentId: 'seg-1', startWord: 0, endSegmentId: 'seg-1', endWord: 3 },
  kind: 'action',
  body: 'Send the recap',
  assignee: 'Mina',
  dueAt: NOW,
  resolvedAt: null,
  createdAt: NOW,
  updatedAt: NOW,
  deletedAt: null,
  deviceId: 'd',
  baseRevision: 0,
};

describe('contract parity: responses match published zod schemas', () => {
  it('speaker-correction PUT + GET parse as their contracts', async () => {
    const app = createApp(makeDeps());
    const putRes = await app.request(
      '/sync/speaker-corrections',
      put({ corrections: [correctionWrite] })
    );
    expect(putRes.status).toBe(200);
    const putBody = await putRes.json();
    expect(() => SpeakerCorrectionSyncResponse.parse(putBody)).not.toThrow();
    const listBody = await (await app.request('/sync/speaker-corrections', get())).json();
    expect(() => SpeakerCorrectionListResponse.parse(listBody)).not.toThrow();
  });

  it('named-speaker PUT + GET parse as their contracts', async () => {
    const app = createApp(makeDeps());
    const putRes = await app.request('/sync/named-speakers', put({ speakers: [speakerWrite] }));
    expect(putRes.status).toBe(200);
    const putBody = await putRes.json();
    expect(() => NamedSpeakerSyncResponse.parse(putBody)).not.toThrow();
    const listBody = await (await app.request('/sync/named-speakers', get())).json();
    expect(() => NamedSpeakerListResponse.parse(listBody)).not.toThrow();
  });

  it('annotation PUT + GET parse as their contracts', async () => {
    const app = createApp(makeDeps());
    const putRes = await app.request('/sync/annotations', put({ annotations: [annotationWrite] }));
    expect(putRes.status).toBe(200);
    const putBody = await putRes.json();
    expect(() => AnnotationSyncResponse.parse(putBody)).not.toThrow();
    const listBody = await (
      await app.request('/sync/annotations?kind=action&openOnly=1', get())
    ).json();
    expect(() => AnnotationListResponse.parse(listBody)).not.toThrow();
  });

  it('paid-path-status parses as PaidPathStatus', async () => {
    const app = createApp(makeDeps());
    const res = await app.request('/me/paid-path-status', get());
    expect(res.status).toBe(200);
    const body = await res.json();
    expect(() => PaidPathStatus.parse(body)).not.toThrow();
  });
});
