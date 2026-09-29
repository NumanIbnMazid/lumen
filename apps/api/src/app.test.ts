import { createHmac } from 'node:crypto';
import { canaryBucket, defaultRoutingPolicy } from '@lumen/ai-providers';
import type { LiveGrant, Subscription, UsageEvent } from '@lumen/shared-contracts';
import { SignedConfig, SignedEntitlement } from '@lumen/shared-contracts';
import { describe, expect, it, vi } from 'vitest';
import { type AppDeps, createApp } from './app.js';
import { DEV_LIVE_TEST_TOKEN, StaticAuthVerifier } from './auth/verifier.js';
import type { PaddleBillingApi } from './billing/paddle-api.js';
import { generateSignerKeys, verifyPayload } from './crypto/signing.js';
import { InMemoryStore } from './db/memory.js';
import type { ApiEnv } from './env.js';
import type { EventLogEntry } from './observability/event-log.js';
import { FakeBatchTranscriber } from './providers/batch.js';
import { FakeLanguageDetector } from './providers/language.js';
import { verifyRelayTicket } from './providers/live-provisioning.js';
import { FakeLlmGateway, type LlmChatRequest } from './providers/llm.js';
import { FakeSpeechmaticsMinter } from './providers/speechmatics.js';

const NOW = 1_700_000_000_000;
const PADDLE_SECRET = 'test_paddle_webhook_secret';
const LIVE_TEST_USER_ID = '8f970184-3d42-4c5d-8e1a-6c5c1526e175';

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
    paddleWebhookSecret: PADDLE_SECRET,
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

function starterSubscription(userId: string): Subscription {
  return {
    id: `sub_${userId}`,
    userId,
    orgId: null,
    paddleSubscriptionId: 'pad_starter',
    paddleCustomerId: 'ctm_starter',
    status: 'active',
    planRevisionId: 'rev_starter_1',
    currentPeriodEnd: NOW + 30 * 86_400_000,
    createdAt: NOW,
    canceledAt: null,
  };
}

function makeStarterDeps(): AppDeps {
  const store = new InMemoryStore();
  const signer = generateSignerKeys();
  const verifier = new StaticAuthVerifier(
    new Map([['tok-starter', { userId: 'starter_user', isAdmin: false }]])
  );
  store.seedSubscription(starterSubscription('starter_user'));
  return {
    env: env(),
    store,
    verifier,
    signer,
    speechmatics: new FakeSpeechmaticsMinter(),
    llm: new FakeLlmGateway(),
    batch: new FakeBatchTranscriber(),
    paddleBilling: fakePaddle,
    now: () => NOW,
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

const fakePaddle: PaddleBillingApi = {
  async getTransaction(transactionId: string) {
    return {
      id: transactionId,
      subscriptionId: 'sub_pad_1',
      customerId: 'ctm_test',
      customData: { user_id: 'pro_user', plan_revision_id: 'rev_pro_1' },
      status: 'completed',
    };
  },
  async getSubscriptionDetails() {
    return {
      id: 'sub_pad_1',
      customerId: 'ctm_test',
      status: 'active',
      customData: { user_id: 'pro_user', plan_revision_id: 'rev_pro_1' },
      periodEndMs: NOW + 30 * 86_400_000,
    };
  },
  async getSubscriptionCustomerId() {
    return 'ctm_test';
  },
  async listPaymentMethods() {
    return [
      {
        id: 'pm_1',
        type: 'card',
        cardBrand: 'visa',
        last4: '4242',
        expiryMonth: 12,
        expiryYear: 2030,
        savedAt: NOW,
      },
    ];
  },
  async createPortalSession() {
    return {
      overviewUrl: 'https://portal.test/overview',
      updatePaymentUrl: 'https://portal.test/update',
      cancelSubscriptionUrl: 'https://portal.test/cancel',
    };
  },
};

function makeDeps(): AppDeps {
  const store = new InMemoryStore();
  const signer = generateSignerKeys();
  const verifier = new StaticAuthVerifier(
    new Map([
      ['tok-pro', { userId: 'pro_user', isAdmin: false }],
      ['tok-free', { userId: 'free_user', isAdmin: false }],
      ['tok-admin', { userId: 'admin_user', isAdmin: true }],
      [DEV_LIVE_TEST_TOKEN, { userId: LIVE_TEST_USER_ID, isAdmin: false }],
    ])
  );
  store.seedSubscription(proSubscription('pro_user'));
  return {
    env: env(),
    store,
    verifier,
    signer,
    speechmatics: new FakeSpeechmaticsMinter(),
    llm: new FakeLlmGateway(),
    batch: new FakeBatchTranscriber(),
    paddleBilling: fakePaddle,
    now: () => NOW,
  };
}

async function openBoundSession(
  store: AppDeps['store'],
  userId: string,
  sessionId: string,
  vendor: string,
  concurrencyLimit = 10
): Promise<string> {
  const reservation = await store.tryOpenSession(userId, sessionId, concurrencyLimit);
  if (!reservation || reservation.state !== 'opened') {
    throw new Error(`expected a new reservation for ${sessionId}`);
  }
  const durableVendor = await store.finalizeSessionGrant(
    userId,
    sessionId,
    reservation.generation,
    vendor
  );
  if (durableVendor !== vendor) {
    throw new Error(`could not bind ${vendor} to ${sessionId}`);
  }
  return reservation.generation;
}

const json = (body: unknown, token?: string, method = 'POST'): RequestInit => ({
  method,
  headers: {
    'content-type': 'application/json',
    ...(token ? { authorization: `Bearer ${token}` } : {}),
  },
  body: JSON.stringify(body),
});

const auth = (token: string): RequestInit => ({ headers: { authorization: `Bearer ${token}` } });

describe('health + auth', () => {
  it('reports healthy', async () => {
    const res = await createApp(makeDeps()).request('/healthz');
    expect(res.status).toBe(200);
  });

  it('echoes a request id on every response (LUM-0022)', async () => {
    const app = createApp(makeDeps());
    // Generated when absent.
    const gen = await app.request('/healthz');
    expect(gen.headers.get('x-request-id')).toMatch(/^[A-Za-z0-9._-]+$/);
    // A safe inbound id is echoed back verbatim.
    const echoed = await app.request('/healthz', { headers: { 'x-request-id': 'trace-abc_1' } });
    expect(echoed.headers.get('x-request-id')).toBe('trace-abc_1');
    // An unsafe inbound id is replaced, not reflected.
    const unsafe = await app.request('/healthz', { headers: { 'x-request-id': 'a b/<x>' } });
    const got = unsafe.headers.get('x-request-id');
    expect(got).not.toBe('a b/<x>');
    expect(got).toMatch(/^[A-Za-z0-9._-]+$/);
  });

  it('reports component health on /health, degrading to 503 when the store is down (LUM-0022)', async () => {
    // Healthy: store reachable + keys present.
    const okRes = await createApp(makeDeps()).request('/health');
    expect(okRes.status).toBe(200);
    const okBody = (await okRes.json()) as {
      status: string;
      requestId: string;
      components: Record<string, string>;
    };
    expect(okBody.status).toBe('ok');
    expect(okBody.components.store).toBe('ok');
    expect(okBody.requestId).toMatch(/^[A-Za-z0-9._-]+$/);

    // Store down → degraded + 503 (uptime monitors key on the status code).
    const deps = makeDeps();
    const badStore = Object.create(deps.store);
    badStore.getRoutingPolicySnapshot = async () => {
      throw new Error('control-plane down');
    };
    const downRes = await createApp({ ...deps, store: badStore }).request('/health');
    expect(downRes.status).toBe(503);
    expect(((await downRes.json()) as { status: string }).status).toBe('degraded');
  });

  it('reports only the safe store-backend enum to authenticated admins', async () => {
    const postgres = await createApp({ ...makeDeps(), backend: 'postgres' }).request(
      '/admin/overview',
      auth('tok-admin')
    );
    expect(postgres.status).toBe(200);
    const raw = await postgres.text();
    expect(JSON.parse(raw)).toMatchObject({ storeBackend: 'postgres' });
    expect(raw).not.toContain('postgres://');
    expect(raw).not.toContain('postgresql://');
    expect(raw).not.toContain('databaseUrl');

    const memory = await createApp({ ...makeDeps(), backend: 'memory' }).request(
      '/admin/overview',
      auth('tok-admin')
    );
    expect((await memory.json()) as object).toMatchObject({ storeBackend: 'memory' });

    const denied = await createApp({ ...makeDeps(), backend: 'postgres' }).request(
      '/admin/overview',
      auth('tok-pro')
    );
    expect(denied.status).toBe(403);
  });

  it('emits a structured access-log line per request keyed on the request id (LUM-0022)', async () => {
    const lines: Array<Record<string, unknown>> = [];
    const app = createApp({ ...makeDeps(), accessLogSink: (e) => lines.push({ ...e }) });
    const res = await app.request('/healthz', { headers: { 'x-request-id': 'trace-9' } });
    expect(res.status).toBe(200);
    expect(lines).toHaveLength(1);
    expect(lines[0]).toMatchObject({
      requestId: 'trace-9', // same id echoed in the header → traceable end to end
      method: 'GET',
      path: '/healthz',
      status: 200,
    });
    expect(typeof lines[0]?.durationMs).toBe('number');
  });

  it('maps an uncaught handler error to a safe, correlation-tagged 500 (LUM-0060)', async () => {
    const lines: Array<Record<string, unknown>> = [];
    const errors: Array<Record<string, unknown>> = [];
    const deps = makeDeps();
    const badStore = Object.create(deps.store);
    // A raw internal failure with a message that must NEVER reach the client.
    badStore.listPlanRevisions = async () => {
      throw new Error('secret db dsn postgres://user:pw@host/db leaked in message');
    };
    const app = createApp({
      ...deps,
      store: badStore,
      accessLogSink: (e) => lines.push({ ...e }),
      errorLogSink: (e) => errors.push({ ...e }),
    });
    const res = await app.request('/admin/plans', {
      headers: { authorization: 'Bearer tok-admin', 'x-request-id': 'trace-err' },
    });

    expect(res.status).toBe(500);
    expect(res.headers.get('x-request-id')).toBe('trace-err');
    const raw = await res.text();
    // No stack trace or raw error message (which held a fake secret) escapes.
    expect(raw).not.toContain('secret db dsn');
    expect(raw).not.toContain('postgres://');
    const body = JSON.parse(raw) as {
      error: string;
      safe: { code: string; category: string; action: string; correlationId: string };
    };
    expect(body.error).toBe('internal');
    expect(body.safe).toMatchObject({
      code: 'INTERNAL-001',
      category: 'internal',
      action: 'report', // the user's only move is to report — the code + id join it server-side
      correlationId: 'trace-err',
    });

    // The thrown request is still logged (status 500), not silently dropped.
    expect(lines).toHaveLength(1);
    expect(lines[0]).toMatchObject({ path: '/admin/plans', status: 500, requestId: 'trace-err' });

    // The CAUSE is captured server-side (so the 500 is diagnosable) even though it
    // never reaches the client — the whole point of not swallowing `onError`'s error.
    expect(errors).toHaveLength(1);
    expect(errors[0]).toMatchObject({
      path: '/admin/plans',
      requestId: 'trace-err',
      method: 'GET',
    });
    expect(errors[0]?.message).toContain('secret db dsn');
    expect(typeof errors[0]?.stack).toBe('string');
  });

  it('accepts a valid redacted problem report and hands it to the sink (LUM-0060)', async () => {
    const reports: Array<Record<string, unknown>> = [];
    const app = createApp({ ...makeDeps(), reportSink: (r) => reports.push({ ...r }) });
    const body = {
      correlationId: 'req_boundary_9',
      code: 'SYNC-002',
      category: 'sync',
      surface: 'dashboard',
      appVersion: '2.1.0',
      platform: 'macOS 15.5',
      createdAt: 1_700_000_000_000,
      userNote: 'it broke on save',
    };
    const res = await app.request('/report', json(body)); // unauthenticated on purpose
    expect(res.status).toBe(202);
    expect(await res.json()).toMatchObject({ ok: true, correlationId: 'req_boundary_9' });
    expect(reports).toHaveLength(1);
    expect(reports[0]).toMatchObject({ code: 'SYNC-002', surface: 'dashboard' });
  });

  it('throttles the unauthenticated report endpoint after a burst (LUM-0060)', async () => {
    // Fixed clock (makeDeps NOW) → no refill, so the burst capacity is a hard cap.
    const app = createApp({ ...makeDeps(), reportSink: () => {} });
    const body = {
      correlationId: 'req_flood',
      code: 'INTERNAL-001',
      category: 'internal',
      surface: 'desktop',
      appVersion: '1.0.0',
      platform: 'x',
      createdAt: 1_700_000_000_000,
    };
    const post = () =>
      app.request('/report', { ...json(body), headers: { 'content-type': 'application/json' } });
    // Burst capacity is 20; the 21st from the same client is throttled.
    let throttledAt = -1;
    for (let i = 0; i < 25; i += 1) {
      const res = await post();
      if (res.status === 429) {
        throttledAt = i;
        break;
      }
      expect(res.status).toBe(202);
    }
    expect(throttledAt).toBe(20);
  });

  it('rejects a malformed or non-allowlisted problem report with 400 (LUM-0060)', async () => {
    const reports: unknown[] = [];
    const app = createApp({ ...makeDeps(), reportSink: (r) => reports.push(r) });
    const base = {
      correlationId: 'req_x',
      code: 'SYNC-002',
      category: 'sync',
      surface: 'dashboard',
      appVersion: '2.1.0',
      platform: 'macOS',
      createdAt: 1_700_000_000_000,
    };
    // Missing correlationId → invalid.
    const missing = await app.request('/report', json({ ...base, correlationId: '' }));
    expect(missing.status).toBe(400);
    // A stray field (e.g. a smuggled transcript) is rejected by the strict schema,
    // so the endpoint can't be used to write arbitrary data into the logs.
    const stray = await app.request('/report', json({ ...base, transcript: 'secret' }));
    expect(stray.status).toBe(400);
    expect(reports).toHaveLength(0);
  });

  it('emits a session.close domain event keyed by user + correlation id (LUM-0060)', async () => {
    const events: Array<Record<string, unknown>> = [];
    const app = createApp({ ...makeDeps(), eventLog: (e) => events.push({ ...e }) });
    const res = await app.request('/session/close', json({ sessionId: 'sess-1' }, 'tok-pro'));
    expect(res.status).toBe(200);
    expect(events).toHaveLength(1);
    const ev = events[0] as {
      event: string;
      userId: string;
      requestId: string;
      fields: { sessionId: string };
    };
    expect(ev).toMatchObject({
      event: 'session.close',
      userId: 'pro_user',
      fields: { sessionId: 'sess-1' },
    });
    // The event joins its request by the correlation id echoed in the header.
    expect(ev.requestId).toBe(res.headers.get('x-request-id'));
    // No PII in a tracked event — the pseudonymous userId is the only identifier.
    expect(JSON.stringify(ev)).not.toContain('@');
  });

  it('allows CORS preflight from the local admin dashboard', async () => {
    const res = await createApp(makeDeps()).request('/admin/plans', {
      method: 'OPTIONS',
      headers: {
        origin: 'http://127.0.0.1:1440',
        'access-control-request-method': 'GET',
        'access-control-request-headers': 'authorization',
      },
    });
    expect(res.status).toBe(204);
    expect(res.headers.get('access-control-allow-origin')).toBe('http://127.0.0.1:1440');
  });

  it('rejects unauthenticated /me/entitlements', async () => {
    const res = await createApp(makeDeps()).request('/me/entitlements');
    expect(res.status).toBe(401);
  });
});

describe('/me/entitlements', () => {
  it('returns a verifiable signed entitlement for a Pro user', async () => {
    const deps = makeDeps();
    const res = await createApp(deps).request('/me/entitlements', auth('tok-pro'));
    expect(res.status).toBe(200);
    const env = SignedEntitlement.parse(await res.json());
    expect(env.payload.planSlug).toBe('pro');
    expect(env.payload.includedMinutes).toBe(1200);
    expect(verifyPayload(env.payload, env.signature, deps.signer.publicKey)).toBe(true);
  });

  it('exports the caller-scoped cloud data for GDPR portability (LUM-0041)', async () => {
    const res = await createApp(makeDeps()).request('/me/export', auth('tok-pro'));
    expect(res.status).toBe(200);
    const body = (await res.json()) as {
      userId: string;
      subscription: { status: string } | null;
      usage: { periodStart: number; adjustments: unknown };
      speakerCorrections: unknown[];
      namedSpeakers: unknown[];
      note: string;
    };
    expect(body.userId).toBe('pro_user'); // strictly the caller's own data
    expect(body.subscription?.status).toBeTruthy(); // seeded pro subscription
    expect(body.usage).toHaveProperty('adjustments');
    expect(Array.isArray(body.speakerCorrections)).toBe(true);
    expect(Array.isArray(body.namedSpeakers)).toBe(true);
    // No transcript/audio/voiceprint fields leave the cloud in the export.
    expect(body.note).toMatch(/stay on your device/);
  });

  it('rejects an unauthenticated /me/export', async () => {
    const res = await createApp(makeDeps()).request('/me/export');
    expect(res.status).toBe(401);
  });

  it('returns a locked zero-quota snapshot for a user with no plan', async () => {
    const res = await createApp(makeDeps()).request('/me/entitlements', auth('tok-free'));
    const env = SignedEntitlement.parse(await res.json());
    expect(env.payload.planSlug).toBe('none');
    expect(env.payload.minutesRemaining).toBe(0);
    expect(env.payload.features.aiAssistant).toBe(false);
  });

  it('lets the UUID-backed local replay principal claim and use a normal trial', async () => {
    const app = createApp(makeDeps());
    const claim = await app.request(
      '/trial/claim',
      json({ deviceFingerprint: 'desktop-live-replay-test-device' }, DEV_LIVE_TEST_TOKEN)
    );
    expect(claim.status).toBe(200);

    const entitlement = SignedEntitlement.parse(
      await (await app.request('/me/entitlements', auth(DEV_LIVE_TEST_TOKEN))).json()
    );
    expect(entitlement.payload.userId).toBe(LIVE_TEST_USER_ID);
    expect(entitlement.payload.status).toBe('trialing');
    expect(entitlement.payload.minutesRemaining).toBeGreaterThan(0);
  });

  it('rejects suspended app users before returning entitlements', async () => {
    const userId = '11111111-1111-4111-8111-111111111111';
    const store = new InMemoryStore();
    await store.upsertAppUser({
      id: userId,
      email: 'suspended@example.com',
      status: 'suspended',
      createdAt: NOW,
      byokEnabled: false,
    });
    store.seedSubscription(starterSubscription(userId));
    const deps: AppDeps = {
      ...makeDeps(),
      store,
      verifier: new StaticAuthVerifier(new Map([['tok-suspended', { userId, isAdmin: false }]])),
    };
    const res = await createApp(deps).request('/me/entitlements', auth('tok-suspended'));
    expect(res.status).toBe(401);
  });
});

describe('/me/paid-path-status', () => {
  it('reports enabled paid-path capabilities for a Pro user', async () => {
    const res = await createApp(makeDeps()).request('/me/paid-path-status', auth('tok-pro'));
    expect(res.status).toBe(200);
    const body = (await res.json()) as {
      planSlug: string;
      capabilities: { key: string; enabled: boolean }[];
    };
    expect(body.planSlug).toBe('pro');
    expect(body.capabilities.map((c) => c.key)).toEqual([
      'capture',
      'transcript.batch',
      'transcript.ai',
      'correction.sync',
    ]);
    expect(body.capabilities.every((c) => c.enabled)).toBe(true);
  });

  it('blocks the whole path for a user with no plan', async () => {
    const res = await createApp(makeDeps()).request('/me/paid-path-status', auth('tok-free'));
    expect(res.status).toBe(200);
    const body = (await res.json()) as { capabilities: { enabled: boolean }[] };
    expect(body.capabilities.every((c) => !c.enabled)).toBe(true);
  });

  it('rejects unauthenticated access', async () => {
    const res = await createApp(makeDeps()).request('/me/paid-path-status');
    expect(res.status).toBe(401);
  });
});

describe('/me/config', () => {
  it('returns signed managed config', async () => {
    const deps = makeDeps();
    const res = await createApp(deps).request('/me/config', auth('tok-pro'));
    const env = SignedConfig.parse(await res.json());
    expect(env.payload.region.value).toBeTruthy();
    expect(verifyPayload(env.payload, env.signature, deps.signer.publicKey)).toBe(true);
  });
});

describe('/session/token', () => {
  it('explains an unsupported vendor diarization choice without reserving a session', async () => {
    const policy = defaultRoutingPolicy(NOW);
    const live = policy.routes.find((route) => route.capability === 'stt.live');
    if (!live) throw new Error('missing live route');
    live.primaryVendorId = 'elevenlabs';
    live.selectors = [];
    const deps: AppDeps = { ...makeDeps(), routingPolicy: policy };
    await deps.store.setUserConfigOverride('pro_user', { speakerIdentitySource: 'vendor' });
    const response = await createApp(deps).request(
      '/session/token',
      json({ sessionId: 'unsupported-diarization' }, 'tok-pro')
    );
    expect(response.status).toBe(422);
    expect(await response.json()).toMatchObject({ error: 'unsupported_live_diarization' });
    expect(await deps.store.getActiveSessionCount('pro_user')).toBe(0);
  });

  it.each(['assemblyai', 'meta'])(
    'provisions and re-grants %s with the server-owned identity policy',
    async (vendor) => {
      const policy = defaultRoutingPolicy(NOW);
      const live = policy.routes.find((route) => route.capability === 'stt.live');
      if (!live) throw new Error('default policy must contain stt.live');
      live.primaryVendorId = vendor;
      live.selectors = [];
      const deps: AppDeps = {
        ...makeDeps(),
        routingPolicy: policy,
        env: {
          ...env(),
          assemblyAiApiKey: 'assembly-master-fixture',
          metaApiKey: 'meta-master-fixture',
        },
      };
      await deps.store.setUserConfigOverride('pro_user', { speakerIdentitySource: 'vendor' });
      const app = createApp(deps);
      const language = vendor === 'assemblyai' ? 'en' : 'bn';
      const first = await app.request(
        '/session/token',
        json({ sessionId: 'managed-fixture', language }, 'tok-pro')
      );
      expect(first.status).toBe(200);
      const initial = (await first.json()) as { grant: LiveGrant };
      expect(initial.grant).toMatchObject({ mode: 'relay', vendor });
      if (initial.grant.mode !== 'relay') throw new Error('expected relay grant');
      const initialClaims = verifyRelayTicket(initial.grant.relayTicket, deps.signer.publicKey);
      expect(initialClaims).toMatchObject({
        sub: 'pro_user',
        sessionId: 'managed-fixture',
        vendor,
        language,
        speakerIdentitySource: 'vendor',
      });
      expect(JSON.stringify(initial)).not.toContain('master-fixture');

      await deps.store.setUserConfigOverride('pro_user', { speakerIdentitySource: 'local' });
      const renewed = await app.request(
        '/session/token',
        json(
          {
            sessionId: 'managed-fixture',
            expectedVendor: vendor,
            language,
          },
          'tok-pro'
        )
      );
      expect(renewed.status).toBe(200);
      const second = (await renewed.json()) as { grant: LiveGrant };
      if (second.grant.mode !== 'relay') throw new Error('expected relay grant');
      const nextClaims = verifyRelayTicket(second.grant.relayTicket, deps.signer.publicKey);
      expect(nextClaims).toMatchObject({ vendor, language, speakerIdentitySource: 'local' });
      expect(nextClaims?.jti).not.toBe(initialClaims?.jti);
      expect(
        verifyRelayTicket(initial.grant.relayTicket, deps.signer.publicKey)?.speakerIdentitySource
      ).toBe('vendor');
      expect(await deps.store.getActiveSessionCount('pro_user')).toBe(1);
    }
  );

  it.each(['assemblyai', 'meta'])(
    'does not reserve a session when %s is unconfigured',
    async (vendor) => {
      const policy = defaultRoutingPolicy(NOW);
      const live = policy.routes.find((route) => route.capability === 'stt.live');
      if (!live) throw new Error('default policy must contain stt.live');
      live.primaryVendorId = vendor;
      live.selectors = [];
      const deps: AppDeps = { ...makeDeps(), routingPolicy: policy };
      const res = await createApp(deps).request(
        '/session/token',
        json({ sessionId: 'missing-key' }, 'tok-pro')
      );
      expect(res.status).toBe(503);
      expect(await deps.store.getActiveSessionCount('pro_user')).toBe(0);
      expect(await res.json()).not.toHaveProperty('grant');
    }
  );

  it.each([
    ['assemblyai', 'bn'],
    ['meta', 'zz'],
  ])(
    'rejects unsupported %s language %s before reserving audio access',
    async (vendor, language) => {
      const policy = defaultRoutingPolicy(NOW);
      const live = policy.routes.find((route) => route.capability === 'stt.live');
      if (!live) throw new Error('default policy must contain stt.live');
      live.primaryVendorId = vendor;
      live.selectors = [];
      const deps: AppDeps = {
        ...makeDeps(),
        routingPolicy: policy,
        env: {
          ...env(),
          assemblyAiApiKey: 'assembly-master-fixture',
          metaApiKey: 'meta-master-fixture',
        },
      };
      const res = await createApp(deps).request(
        '/session/token',
        json({ sessionId: 'unsupported-language', language }, 'tok-pro')
      );
      expect(res.status).toBe(422);
      expect(await deps.store.getActiveSessionCount('pro_user')).toBe(0);
      expect(await res.json()).toMatchObject({ error: 'unsupported_live_language' });
    }
  );

  it('mints a token for an entitled user', async () => {
    const res = await createApp(makeDeps()).request(
      '/session/token',
      json({ sessionId: 's1' }, 'tok-pro')
    );
    expect(res.status).toBe(200);
    const body = (await res.json()) as { token: string; wssUrl: string };
    expect(body.token).toContain('fake-rt-token');
    expect(body.wssUrl).toContain('rt.speechmatics.com');
  });

  it('blocks (402) when minutes are exhausted', async () => {
    const deps = makeDeps();
    await deps.store.recordUsageEvents('pro_user', [
      {
        clientEventId: '11111111-1111-4111-8111-111111111111',
        userId: 'pro_user',
        kind: 'stt.stream.tick',
        meetingId: null,
        billableSeconds: 1200 * 60,
        estCostUsd: 0,
        createdAt: NOW,
      },
    ]);
    const res = await createApp(deps).request(
      '/session/token',
      json({ sessionId: 's1' }, 'tok-pro')
    );
    expect(res.status).toBe(402);
    expect(((await res.json()) as { reason: string }).reason).toBe('minutes_exhausted');
  });

  it('blocks (429) at the concurrency limit', async () => {
    const deps = makeDeps();
    await deps.store.openSession('pro_user', 'a');
    await deps.store.openSession('pro_user', 'b'); // pro concurrency = 2
    const res = await createApp(deps).request(
      '/session/token',
      json({ sessionId: 'c' }, 'tok-pro')
    );
    expect(res.status).toBe(429);
  });

  it('lets an already-open session re-grant at the concurrency limit (LUM-0138)', async () => {
    // A mid-meeting vendor drop makes the desktop re-mint a token for the SAME
    // session. Counting the slot that session already holds against it deadlocks
    // the reconnect — on a concurrency-1 plan that can silently kill the rest
    // of a recording.
    const events: EventLogEntry[] = [];
    const deps: AppDeps = {
      ...makeDeps(),
      eventLog: (event) => events.push(event),
    };
    await openBoundSession(deps.store, 'pro_user', 'a', 'speechmatics');
    await deps.store.openSession('pro_user', 'b'); // pro concurrency = 2, now full
    const res = await createApp(deps).request(
      '/session/token',
      json({ sessionId: 'a', expectedVendor: 'speechmatics' }, 'tok-pro')
    );
    expect(res.status).toBe(200);
    expect(events.some((event) => event.event === 'session.open')).toBe(false);
  });

  it('still blocks a NEW session once the concurrency limit is full (LUM-0138)', async () => {
    const deps = makeDeps();
    await deps.store.openSession('pro_user', 'a');
    await deps.store.openSession('pro_user', 'b');
    const res = await createApp(deps).request(
      '/session/token',
      json({ sessionId: 'fresh' }, 'tok-pro')
    );
    expect(res.status).toBe(429);
    expect(((await res.json()) as { reason: string }).reason).toBe('concurrency_limit');
  });

  it('emits session.open only when a live session actually starts (LUM-0060)', async () => {
    const events: EventLogEntry[] = [];
    const okDeps: AppDeps = {
      ...makeDeps(),
      eventLog: (e) => {
        events.push(e);
      },
    };
    const ok = await createApp(okDeps).request(
      '/session/token',
      json({ sessionId: 's-ok' }, 'tok-pro')
    );
    expect(ok.status).toBe(200);
    const opens = events.filter((e) => e.event === 'session.open');
    expect(opens).toHaveLength(1);
    expect(opens[0]).toMatchObject({ userId: 'pro_user', fields: { sessionId: 's-ok' } });

    // A blocked request never emits a dangling open.
    const blockedEvents: EventLogEntry[] = [];
    const blockedDeps: AppDeps = {
      ...makeDeps(),
      eventLog: (e) => {
        blockedEvents.push(e);
      },
    };
    await blockedDeps.store.openSession('pro_user', 'a');
    await blockedDeps.store.openSession('pro_user', 'b'); // pro concurrency = 2
    const blocked = await createApp(blockedDeps).request(
      '/session/token',
      json({ sessionId: 'c' }, 'tok-pro')
    );
    expect(blocked.status).toBe(429);
    expect(blockedEvents.some((e) => e.event === 'session.open')).toBe(false);
  });

  it('attributes the call log to speechmatics under the default routing policy', async () => {
    const calls: { provider: string; operation: string }[] = [];
    const recorder = {
      record: async (input: { provider: string; operation: string }) => {
        calls.push({ provider: input.provider, operation: input.operation });
        return null;
      },
    } as unknown as NonNullable<AppDeps['apiCalls']>;
    const deps: AppDeps = {
      ...makeDeps(),
      apiCalls: recorder,
      routingPolicy: defaultRoutingPolicy(NOW),
    };
    const res = await createApp(deps).request(
      '/session/token',
      json({ sessionId: 's-route' }, 'tok-pro')
    );
    expect(res.status).toBe(200);
    const entry = calls.find((e) => e.operation === 'stt.live_session');
    expect(entry?.provider).toBe('speechmatics');
  });

  it('fails closed when persisted live routing names an unknown vendor', async () => {
    const calls: { provider: string; operation: string }[] = [];
    const recorder = {
      record: async (input: { provider: string; operation: string }) => {
        calls.push({ provider: input.provider, operation: input.operation });
        return null;
      },
    } as unknown as NonNullable<AppDeps['apiCalls']>;
    const base = defaultRoutingPolicy(NOW);
    const deps: AppDeps = {
      ...makeDeps(),
      apiCalls: recorder,
      routingPolicy: {
        ...base,
        routes: base.routes.map((r) =>
          r.capability === 'stt.live' ? { ...r, primaryVendorId: 'phantom-live', selectors: [] } : r
        ),
      },
    };
    const res = await createApp(deps).request(
      '/session/token',
      json({ sessionId: 's-phantom' }, 'tok-pro')
    );
    expect(res.status).toBe(503);
    expect(await res.json()).toMatchObject({ error: 'invalid_routing_policy' });
    expect(await deps.store.getActiveSessionCount('pro_user')).toBe(0);
    const entry = calls.find((e) => e.operation === 'stt.live_session');
    expect(entry?.provider).toBe('routing-policy');
  });

  it('fails closed when persisted live routing contains an unknown canary vendor', async () => {
    const policy = defaultRoutingPolicy(NOW);
    const live = policy.routes.find((route) => route.capability === 'stt.live');
    if (!live) throw new Error('default policy must contain stt.live');
    live.canary = { vendorId: 'phantom-live', percent: 100 };
    const deps: AppDeps = { ...makeDeps(), routingPolicy: policy };

    const res = await createApp(deps).request(
      '/session/token',
      json({ sessionId: 's-phantom-canary', allowPrestreamFallback: true }, 'tok-pro')
    );

    expect(res.status).toBe(503);
    expect(await res.json()).toMatchObject({ error: 'invalid_routing_policy' });
    expect(await deps.store.getActiveSessionCount('pro_user')).toBe(0);
  });

  it('fails closed instead of throwing when persisted routing is schema-invalid', async () => {
    const deps = makeDeps();
    deps.store.getRoutingPolicySnapshot = async () => ({
      revision: 9,
      policy: { version: 9, updatedAt: NOW, routes: null },
    });
    const res = await createApp(deps).request(
      '/session/token',
      json({ sessionId: 's-malformed-policy' }, 'tok-pro')
    );
    expect(res.status).toBe(503);
    expect(await res.json()).toMatchObject({ error: 'invalid_routing_policy' });
    expect(await deps.store.getActiveSessionCount('pro_user')).toBe(0);
  });

  it('does not silently restore Speechmatics when the explicit live route is disabled', async () => {
    const deps = makeDeps();
    const policy = defaultRoutingPolicy(NOW);
    policy.routes = policy.routes.map((route) =>
      route.capability === 'stt.live' ? { ...route, enabled: false } : route
    );
    deps.routingPolicy = policy;
    const mintSpy = vi.spyOn(deps.speechmatics, 'mintRealtimeToken');

    const res = await createApp(deps).request(
      '/session/token',
      json({ sessionId: 's-disabled-live-route' }, 'tok-pro')
    );

    expect(res.status).toBe(503);
    expect(await res.json()).toMatchObject({ error: 'invalid_routing_policy' });
    expect(mintSpy).not.toHaveBeenCalled();
    expect(await deps.store.getActiveSessionCount('pro_user')).toBe(0);
  });

  it('applies plan selectors using the authenticated user entitlement', async () => {
    const policy = defaultRoutingPolicy(NOW);
    const live = policy.routes.find((route) => route.capability === 'stt.live');
    if (!live) throw new Error('default policy must contain stt.live');
    live.selectors = [{ kind: 'planSlug', match: 'pro', vendorId: 'soniox' }];
    const deps: AppDeps = {
      ...makeDeps(),
      routingPolicy: policy,
      env: { ...env(), sonioxApiKey: 'soniox-master' },
    };
    const fetchSpy = vi.spyOn(globalThis, 'fetch').mockResolvedValue(
      new Response(
        JSON.stringify({
          api_key: 'temp:soniox-plan',
          expires_at: '2026-07-25T15:00:00.000Z',
        }),
        { status: 201, headers: { 'content-type': 'application/json' } }
      )
    );

    try {
      const res = await createApp(deps).request(
        '/session/token',
        json({ sessionId: 's-plan-selector' }, 'tok-pro')
      );

      expect(res.status).toBe(200);
      expect(await res.json()).toMatchObject({ grant: { vendor: 'soniox' } });
    } finally {
      fetchSpy.mockRestore();
    }
  });

  it('applies live language selectors using the desktop-supplied language', async () => {
    const policy = defaultRoutingPolicy(NOW);
    const live = policy.routes.find((route) => route.capability === 'stt.live');
    if (!live) throw new Error('default policy must contain stt.live');
    live.selectors = [{ kind: 'language', match: 'bn', vendorId: 'soniox' }];
    const deps: AppDeps = {
      ...makeDeps(),
      routingPolicy: policy,
      env: { ...env(), sonioxApiKey: 'soniox-master' },
    };
    const fetchSpy = vi.spyOn(globalThis, 'fetch').mockResolvedValue(
      new Response(
        JSON.stringify({
          api_key: 'temp:soniox-language',
          expires_at: '2026-07-25T15:00:00.000Z',
        }),
        { status: 201, headers: { 'content-type': 'application/json' } }
      )
    );

    try {
      const res = await createApp(deps).request(
        '/session/token',
        json({ sessionId: 's-language-selector', language: 'bn-BD' }, 'tok-pro')
      );

      expect(res.status).toBe(200);
      expect(await res.json()).toMatchObject({ grant: { vendor: 'soniox' } });
    } finally {
      fetchSpy.mockRestore();
    }
  });

  it('buckets live canaries by authenticated user instead of one global empty key', async () => {
    const canaryUser = Array.from({ length: 500 }, (_, index) => `canary_user_${index}`).find(
      (userId) => canaryBucket(userId) < 50
    );
    const primaryUser = Array.from({ length: 500 }, (_, index) => `primary_user_${index}`).find(
      (userId) => canaryBucket(userId) >= 50
    );
    if (!canaryUser || !primaryUser) throw new Error('expected both deterministic canary buckets');
    const deps = makeDeps();
    deps.verifier = new StaticAuthVerifier(
      new Map([
        ['tok-canary', { userId: canaryUser, isAdmin: false }],
        ['tok-primary', { userId: primaryUser, isAdmin: false }],
      ])
    );
    (deps.store as InMemoryStore).seedSubscription(proSubscription(canaryUser));
    (deps.store as InMemoryStore).seedSubscription(proSubscription(primaryUser));
    deps.env = { ...env(), sonioxApiKey: 'soniox-master' };
    const policy = defaultRoutingPolicy(NOW);
    const live = policy.routes.find((route) => route.capability === 'stt.live');
    if (!live) throw new Error('default policy must contain stt.live');
    live.canary = { vendorId: 'soniox', percent: 50 };
    deps.routingPolicy = policy;
    const fetchSpy = vi.spyOn(globalThis, 'fetch').mockResolvedValue(
      new Response(
        JSON.stringify({
          api_key: 'temp:soniox-canary',
          expires_at: '2026-07-25T15:00:00.000Z',
        }),
        { status: 201, headers: { 'content-type': 'application/json' } }
      )
    );
    const app = createApp(deps);

    try {
      const [canaryResponse, primaryResponse] = await Promise.all([
        app.request('/session/token', json({ sessionId: 's-canary' }, 'tok-canary')),
        app.request('/session/token', json({ sessionId: 's-primary' }, 'tok-primary')),
      ]);

      expect(await canaryResponse.json()).toMatchObject({ grant: { vendor: 'soniox' } });
      expect(await primaryResponse.json()).toMatchObject({ grant: { vendor: 'speechmatics' } });
    } finally {
      fetchSpy.mockRestore();
    }
  });

  it('provisions the next configured vendor before streaming and attributes the actual grant', async () => {
    const events: EventLogEntry[] = [];
    const calls: { provider: string; operation: string }[] = [];
    const recorder = {
      record: async (input: { provider: string; operation: string }) => {
        calls.push({ provider: input.provider, operation: input.operation });
        return null;
      },
    } as unknown as NonNullable<AppDeps['apiCalls']>;
    const failingSpeechmatics = new FakeSpeechmaticsMinter();
    vi.spyOn(failingSpeechmatics, 'mintRealtimeToken').mockRejectedValue(
      new Error('speechmatics unavailable')
    );
    const base = defaultRoutingPolicy(NOW);
    const deps: AppDeps = {
      ...makeDeps(),
      speechmatics: failingSpeechmatics,
      apiCalls: recorder,
      eventLog: (event) => events.push(event),
      env: {
        ...env(),
        speechmaticsApiKey: 'speechmatics-master',
        sonioxApiKey: 'soniox-master',
      },
      routingPolicy: {
        ...base,
        routes: base.routes.map((route) =>
          route.capability === 'stt.live'
            ? { ...route, fallbackVendorIds: ['soniox'], selectors: [] }
            : route
        ),
      },
    };
    const fetchSpy = vi.spyOn(globalThis, 'fetch').mockResolvedValue(
      new Response(
        JSON.stringify({
          api_key: 'temp:soniox-fallback',
          expires_at: '2026-07-25T15:00:00.000Z',
        }),
        { status: 201, headers: { 'content-type': 'application/json' } }
      )
    );
    const originalVitest = process.env.VITEST;
    process.env.VITEST = 'false';
    try {
      const res = await createApp(deps).request(
        '/session/token',
        json({ sessionId: 's-prestream-fallback', allowPrestreamFallback: true }, 'tok-pro')
      );
      expect(res.status).toBe(200);
      expect(await res.json()).toMatchObject({
        grant: { mode: 'direct', vendor: 'soniox', token: 'temp:soniox-fallback' },
      });
      expect(calls.find((entry) => entry.operation === 'stt.live_session')?.provider).toBe(
        'soniox'
      );
      expect(events.find((event) => event.event === 'session.open')).toMatchObject({
        fields: { sessionId: 's-prestream-fallback', vendor: 'soniox' },
      });
    } finally {
      fetchSpy.mockRestore();
      if (originalVitest === undefined) Reflect.deleteProperty(process.env, 'VITEST');
      else process.env.VITEST = originalVitest;
    }
  });

  it('pins reconnects to the current vendor and preserves their active slot on failure', async () => {
    const events: EventLogEntry[] = [];
    const failingSpeechmatics = new FakeSpeechmaticsMinter();
    vi.spyOn(failingSpeechmatics, 'mintRealtimeToken').mockRejectedValue(
      new Error('speechmatics unavailable')
    );
    const policy = defaultRoutingPolicy(NOW);
    const live = policy.routes.find((route) => route.capability === 'stt.live');
    if (!live) throw new Error('default policy must contain stt.live');
    live.fallbackVendorIds = ['soniox'];
    const deps: AppDeps = {
      ...makeDeps(),
      speechmatics: failingSpeechmatics,
      eventLog: (event) => events.push(event),
      env: {
        ...env(),
        speechmaticsApiKey: 'speechmatics-master',
        sonioxApiKey: 'soniox-master',
      },
      routingPolicy: policy,
    };
    await openBoundSession(deps.store, 'pro_user', 's-reconnect-pinned', 'speechmatics');
    const fetchSpy = vi.spyOn(globalThis, 'fetch').mockResolvedValue(
      new Response(
        JSON.stringify({
          api_key: 'must-not-be-used',
          expires_at: '2026-07-25T15:00:00.000Z',
        }),
        { status: 201, headers: { 'content-type': 'application/json' } }
      )
    );
    const originalVitest = process.env.VITEST;
    process.env.VITEST = 'false';
    try {
      const res = await createApp(deps).request(
        '/session/token',
        json(
          {
            sessionId: 's-reconnect-pinned',
            expectedVendor: 'speechmatics',
            allowPrestreamFallback: true,
          },
          'tok-pro'
        )
      );

      expect(res.status).toBe(503);
      expect(await res.json()).toMatchObject({ error: 'live_provisioning_failed' });
      expect(fetchSpy).not.toHaveBeenCalled();
      expect(await deps.store.getActiveSessionCount('pro_user')).toBe(1);
      expect(events.some((event) => event.event === 'session.open')).toBe(false);
    } finally {
      fetchSpy.mockRestore();
      if (originalVitest === undefined) Reflect.deleteProperty(process.env, 'VITEST');
      else process.env.VITEST = originalVitest;
    }
  });

  it('re-grants the active fallback vendor without retrying the policy primary', async () => {
    const events: EventLogEntry[] = [];
    const speechmatics = new FakeSpeechmaticsMinter();
    const mintSpy = vi.spyOn(speechmatics, 'mintRealtimeToken');
    const policy = defaultRoutingPolicy(NOW);
    const live = policy.routes.find((route) => route.capability === 'stt.live');
    if (!live) throw new Error('default policy must contain stt.live');
    live.fallbackVendorIds = ['soniox'];
    const deps: AppDeps = {
      ...makeDeps(),
      speechmatics,
      eventLog: (event) => events.push(event),
      env: {
        ...env(),
        speechmaticsApiKey: 'speechmatics-master',
        sonioxApiKey: 'soniox-master',
      },
      routingPolicy: policy,
    };
    await openBoundSession(deps.store, 'pro_user', 's-reconnect-soniox', 'soniox');
    const fetchSpy = vi.spyOn(globalThis, 'fetch').mockResolvedValue(
      new Response(
        JSON.stringify({
          api_key: 'temp:soniox-regrant',
          expires_at: '2026-07-25T15:00:00.000Z',
        }),
        { status: 201, headers: { 'content-type': 'application/json' } }
      )
    );
    const originalVitest = process.env.VITEST;
    process.env.VITEST = 'false';
    try {
      const res = await createApp(deps).request(
        '/session/token',
        json(
          {
            sessionId: 's-reconnect-soniox',
            expectedVendor: 'soniox',
          },
          'tok-pro'
        )
      );

      expect(res.status).toBe(200);
      expect(await res.json()).toMatchObject({
        grant: { mode: 'direct', vendor: 'soniox', token: 'temp:soniox-regrant' },
      });
      expect(mintSpy).not.toHaveBeenCalled();
      expect(fetchSpy).toHaveBeenCalledTimes(1);
      expect(await deps.store.getActiveSessionCount('pro_user')).toBe(1);
      expect(events.some((event) => event.event === 'session.open')).toBe(false);
    } finally {
      fetchSpy.mockRestore();
      if (originalVitest === undefined) Reflect.deleteProperty(process.env, 'VITEST');
      else process.env.VITEST = originalVitest;
    }
  });

  it('rejects a vendor-specific re-grant claim for a fresh session', async () => {
    const policy = defaultRoutingPolicy(NOW);
    const live = policy.routes.find((route) => route.capability === 'stt.live');
    if (!live) throw new Error('default policy must contain stt.live');
    live.fallbackVendorIds = ['soniox'];
    const deps: AppDeps = { ...makeDeps(), routingPolicy: policy };
    const res = await createApp(deps).request(
      '/session/token',
      json({ sessionId: 's-fresh-vendor-claim', expectedVendor: 'soniox' }, 'tok-pro')
    );

    expect(res.status).toBe(409);
    expect(await res.json()).toMatchObject({ error: 'live_regrant_requires_active_session' });
    expect(await deps.store.getActiveSessionCount('pro_user')).toBe(0);
  });

  it('rejects an in-policy processor switch asserted by a reconnecting client', async () => {
    const policy = defaultRoutingPolicy(NOW);
    const live = policy.routes.find((route) => route.capability === 'stt.live');
    if (!live) throw new Error('default policy must contain stt.live');
    live.fallbackVendorIds = ['soniox'];
    const deps: AppDeps = { ...makeDeps(), routingPolicy: policy };
    await openBoundSession(deps.store, 'pro_user', 's-no-processor-switch', 'speechmatics');
    const fetchSpy = vi.spyOn(globalThis, 'fetch');

    try {
      const res = await createApp(deps).request(
        '/session/token',
        json({ sessionId: 's-no-processor-switch', expectedVendor: 'soniox' }, 'tok-pro')
      );

      expect(res.status).toBe(409);
      expect(await res.json()).toMatchObject({ error: 'live_regrant_vendor_mismatch' });
      expect(fetchSpy).not.toHaveBeenCalled();
      expect(await deps.store.getActiveSessionCount('pro_user')).toBe(1);
    } finally {
      fetchSpy.mockRestore();
    }
  });

  it('allows only one concurrent initial mint while the vendor binding is pending', async () => {
    const speechmatics = new FakeSpeechmaticsMinter();
    let releaseMint: (() => void) | undefined;
    const mintGate = new Promise<void>((resolve) => {
      releaseMint = resolve;
    });
    const mintSpy = vi.spyOn(speechmatics, 'mintRealtimeToken').mockImplementation(async (opts) => {
      await mintGate;
      return {
        token: 'first-concurrent-grant',
        expiresAtMs: Date.now() + opts.ttlSeconds * 1000,
        wssUrl: 'wss://eu.rt.speechmatics.com/v2',
      };
    });
    const deps: AppDeps = { ...makeDeps(), speechmatics };
    const app = createApp(deps);
    const first = app.request(
      '/session/token',
      json({ sessionId: 's-concurrent-initial' }, 'tok-pro')
    );
    await vi.waitFor(() => expect(mintSpy).toHaveBeenCalledTimes(1));

    const second = await app.request(
      '/session/token',
      json({ sessionId: 's-concurrent-initial' }, 'tok-pro')
    );
    expect(second.status).toBe(409);
    expect(await second.json()).toMatchObject({ error: 'live_session_initializing' });
    expect(mintSpy).toHaveBeenCalledTimes(1);

    releaseMint?.();
    const firstResponse = await first;
    expect(firstResponse.status).toBe(200);
    expect(await deps.store.tryOpenSession('pro_user', 's-concurrent-initial', 2)).toEqual({
      state: 'refreshed',
      generation: expect.any(String),
      vendor: 'speechmatics',
    });
  });

  it('rejects an old initial mint after close and reuse without binding the new lifecycle', async () => {
    const events: EventLogEntry[] = [];
    const speechmatics = new FakeSpeechmaticsMinter();
    let releaseFirstMint: (() => void) | undefined;
    const firstMintGate = new Promise<void>((resolve) => {
      releaseFirstMint = resolve;
    });
    let callCount = 0;
    const mintSpy = vi.spyOn(speechmatics, 'mintRealtimeToken').mockImplementation(async (opts) => {
      callCount += 1;
      const currentCall = callCount;
      if (currentCall === 1) await firstMintGate;
      return {
        token: `generation-grant-${currentCall}`,
        expiresAtMs: Date.now() + opts.ttlSeconds * 1000,
        wssUrl: 'wss://eu.rt.speechmatics.com/v2',
      };
    });
    const deps: AppDeps = {
      ...makeDeps(),
      speechmatics,
      eventLog: (event) => events.push(event),
    };
    const app = createApp(deps);

    const oldMint = app.request(
      '/session/token',
      json({ sessionId: 's-reused-during-initial-mint' }, 'tok-pro')
    );
    await vi.waitFor(() => expect(mintSpy).toHaveBeenCalledTimes(1));
    expect(
      (
        await app.request(
          '/session/close',
          json({ sessionId: 's-reused-during-initial-mint' }, 'tok-pro')
        )
      ).status
    ).toBe(200);

    const newMint = await app.request(
      '/session/token',
      json({ sessionId: 's-reused-during-initial-mint' }, 'tok-pro')
    );
    expect(newMint.status).toBe(200);
    expect(((await newMint.json()) as { token: string }).token).toBe('generation-grant-2');

    releaseFirstMint?.();
    const staleResponse = await oldMint;
    expect(staleResponse.status).toBe(409);
    expect(await staleResponse.json()).toMatchObject({ error: 'live_session_stale' });
    expect(await deps.store.getActiveSessionCount('pro_user')).toBe(1);
    expect(await deps.store.tryOpenSession('pro_user', 's-reused-during-initial-mint', 2)).toEqual({
      state: 'refreshed',
      generation: expect.any(String),
      vendor: 'speechmatics',
    });
    expect(events.filter((event) => event.event === 'session.open')).toHaveLength(1);
  });

  it('rejects a refreshed mint that finishes after its lifecycle closes', async () => {
    const events: EventLogEntry[] = [];
    const speechmatics = new FakeSpeechmaticsMinter();
    let releaseMint: (() => void) | undefined;
    const mintGate = new Promise<void>((resolve) => {
      releaseMint = resolve;
    });
    const mintSpy = vi.spyOn(speechmatics, 'mintRealtimeToken').mockImplementation(async (opts) => {
      await mintGate;
      return {
        token: 'closed-reconnect-grant',
        expiresAtMs: Date.now() + opts.ttlSeconds * 1000,
        wssUrl: 'wss://eu.rt.speechmatics.com/v2',
      };
    });
    const deps: AppDeps = {
      ...makeDeps(),
      speechmatics,
      eventLog: (event) => events.push(event),
    };
    await openBoundSession(deps.store, 'pro_user', 's-close-during-reconnect', 'speechmatics');
    const app = createApp(deps);

    const reconnect = app.request(
      '/session/token',
      json({ sessionId: 's-close-during-reconnect', expectedVendor: 'speechmatics' }, 'tok-pro')
    );
    await vi.waitFor(() => expect(mintSpy).toHaveBeenCalledTimes(1));
    expect(
      (
        await app.request(
          '/session/close',
          json({ sessionId: 's-close-during-reconnect' }, 'tok-pro')
        )
      ).status
    ).toBe(200);

    releaseMint?.();
    const staleResponse = await reconnect;
    expect(staleResponse.status).toBe(409);
    expect(await staleResponse.json()).toMatchObject({ error: 'live_session_stale' });
    expect(await deps.store.getActiveSessionCount('pro_user')).toBe(0);
    expect(events.some((event) => event.event === 'session.open')).toBe(false);
  });

  it('rejects a refreshed mint after close and reuse without closing the new lifecycle', async () => {
    const events: EventLogEntry[] = [];
    const speechmatics = new FakeSpeechmaticsMinter();
    let releaseFirstMint: (() => void) | undefined;
    const firstMintGate = new Promise<void>((resolve) => {
      releaseFirstMint = resolve;
    });
    let callCount = 0;
    const mintSpy = vi.spyOn(speechmatics, 'mintRealtimeToken').mockImplementation(async (opts) => {
      callCount += 1;
      const currentCall = callCount;
      if (currentCall === 1) await firstMintGate;
      return {
        token: `reconnect-generation-grant-${currentCall}`,
        expiresAtMs: Date.now() + opts.ttlSeconds * 1000,
        wssUrl: 'wss://eu.rt.speechmatics.com/v2',
      };
    });
    const deps: AppDeps = {
      ...makeDeps(),
      speechmatics,
      eventLog: (event) => events.push(event),
    };
    await openBoundSession(deps.store, 'pro_user', 's-reuse-during-reconnect', 'speechmatics');
    const app = createApp(deps);

    const oldReconnect = app.request(
      '/session/token',
      json({ sessionId: 's-reuse-during-reconnect', expectedVendor: 'speechmatics' }, 'tok-pro')
    );
    await vi.waitFor(() => expect(mintSpy).toHaveBeenCalledTimes(1));
    expect(
      (
        await app.request(
          '/session/close',
          json({ sessionId: 's-reuse-during-reconnect' }, 'tok-pro')
        )
      ).status
    ).toBe(200);

    const newMint = await app.request(
      '/session/token',
      json({ sessionId: 's-reuse-during-reconnect' }, 'tok-pro')
    );
    expect(newMint.status).toBe(200);
    expect(((await newMint.json()) as { token: string }).token).toBe(
      'reconnect-generation-grant-2'
    );

    releaseFirstMint?.();
    const staleResponse = await oldReconnect;
    expect(staleResponse.status).toBe(409);
    expect(await staleResponse.json()).toMatchObject({ error: 'live_session_stale' });
    expect(await deps.store.getActiveSessionCount('pro_user')).toBe(1);
    expect(await deps.store.tryOpenSession('pro_user', 's-reuse-during-reconnect', 2)).toEqual({
      state: 'refreshed',
      generation: expect.any(String),
      vendor: 'speechmatics',
    });
    expect(events.filter((event) => event.event === 'session.open')).toHaveLength(1);
  });

  it('returns a stable error and releases the slot when every pre-stream attempt fails', async () => {
    const events: EventLogEntry[] = [];
    const failingSpeechmatics = new FakeSpeechmaticsMinter();
    vi.spyOn(failingSpeechmatics, 'mintRealtimeToken').mockRejectedValue(
      new Error('provider response must stay private')
    );
    const deps: AppDeps = {
      ...makeDeps(),
      speechmatics: failingSpeechmatics,
      eventLog: (event) => events.push(event),
      routingPolicy: defaultRoutingPolicy(NOW),
    };
    const res = await createApp(deps).request(
      '/session/token',
      json({ sessionId: 's-all-provisioning-failed' }, 'tok-pro')
    );
    expect(res.status).toBe(503);
    const raw = await res.text();
    expect(JSON.parse(raw)).toMatchObject({ error: 'live_provisioning_failed' });
    expect(raw).not.toContain('provider response must stay private');
    expect(await deps.store.getActiveSessionCount('pro_user')).toBe(0);
    expect(events.some((event) => event.event === 'session.open')).toBe(false);
  });

  it('skips every unconfigured production vendor and rolls back the new slot', async () => {
    const speechmatics = new FakeSpeechmaticsMinter();
    const mintSpy = vi.spyOn(speechmatics, 'mintRealtimeToken');
    const policy = defaultRoutingPolicy(NOW);
    const live = policy.routes.find((route) => route.capability === 'stt.live');
    if (!live) throw new Error('default policy must contain stt.live');
    live.fallbackVendorIds = ['soniox'];
    const deps: AppDeps = {
      ...makeDeps(),
      speechmatics,
      env: { ...env(), speechmaticsApiKey: null, sonioxApiKey: null },
      routingPolicy: policy,
    };
    const fetchSpy = vi.spyOn(globalThis, 'fetch');
    const originalVitest = process.env.VITEST;
    process.env.VITEST = 'false';
    try {
      const res = await createApp(deps).request(
        '/session/token',
        json({ sessionId: 's-all-unconfigured', allowPrestreamFallback: true }, 'tok-pro')
      );

      expect(res.status).toBe(503);
      expect(await res.json()).toMatchObject({ error: 'live_provisioning_failed' });
      expect(mintSpy).not.toHaveBeenCalled();
      expect(fetchSpy).not.toHaveBeenCalled();
      expect(await deps.store.getActiveSessionCount('pro_user')).toBe(0);
    } finally {
      fetchSpy.mockRestore();
      if (originalVitest === undefined) Reflect.deleteProperty(process.env, 'VITEST');
      else process.env.VITEST = originalVitest;
    }
  });

  it('rolls back a newly reserved slot when managed configuration cannot be built', async () => {
    const deps = makeDeps();
    deps.store.getGlobalConfigDefaults = async () => {
      throw new Error('private configuration failure');
    };

    const res = await createApp(deps).request(
      '/session/token',
      json({ sessionId: 's-config-failed' }, 'tok-pro')
    );

    expect(res.status).toBe(503);
    const raw = await res.text();
    expect(JSON.parse(raw)).toMatchObject({ error: 'live_configuration_failed' });
    expect(raw).not.toContain('private configuration failure');
    expect(await deps.store.getActiveSessionCount('pro_user')).toBe(0);
  });

  it('does not return a grant when the server-side vendor binding cannot be persisted', async () => {
    const deps = makeDeps();
    deps.store.finalizeSessionGrant = async () => {
      throw new Error('private persistence failure');
    };

    const res = await createApp(deps).request(
      '/session/token',
      json({ sessionId: 's-binding-failed' }, 'tok-pro')
    );

    expect(res.status).toBe(503);
    const raw = await res.text();
    expect(JSON.parse(raw)).toMatchObject({ error: 'live_session_binding_failed' });
    expect(raw).not.toContain('private persistence failure');
    expect(await deps.store.getActiveSessionCount('pro_user')).toBe(0);
  });

  it('does not require a Speechmatics key when the live route is Soniox', async () => {
    const base = defaultRoutingPolicy(NOW);
    const deps = makeDeps();
    deps.env = {
      ...deps.env,
      speechmaticsApiKey: null,
      sonioxApiKey: 'soniox-master',
    };
    deps.routingPolicy = {
      ...base,
      routes: base.routes.map((route) =>
        route.capability === 'stt.live'
          ? { ...route, primaryVendorId: 'soniox', selectors: [] }
          : route
      ),
    };
    const originalVitest = process.env.VITEST;
    process.env.VITEST = 'false';
    const fetchSpy = vi.spyOn(globalThis, 'fetch').mockResolvedValue(
      new Response(
        JSON.stringify({
          api_key: 'temp:soniox-route',
          expires_at: '2026-07-25T15:00:00.000Z',
        }),
        { status: 201, headers: { 'content-type': 'application/json' } }
      )
    );
    try {
      const res = await createApp(deps).request(
        '/session/token',
        json({ sessionId: 's-soniox-independent' }, 'tok-pro')
      );
      expect(res.status).toBe(200);
      expect(await res.json()).toMatchObject({
        grant: {
          mode: 'direct',
          vendor: 'soniox',
          token: 'temp:soniox-route',
        },
      });
    } finally {
      fetchSpy.mockRestore();
      if (originalVitest === undefined) Reflect.deleteProperty(process.env, 'VITEST');
      else process.env.VITEST = originalVitest;
    }
  });
});

describe('/sync/speaker-corrections', () => {
  const write = (over: Record<string, unknown> = {}) => ({
    id: 'corr-1',
    meetingId: 'm1',
    segmentRef: 'seg-42',
    fromLabel: 'S2',
    toLabel: 'Rahim',
    namedSpeakerId: null,
    correctedAt: NOW,
    deviceId: 'dev-a',
    baseRevision: 0,
    ...over,
  });

  it('roundtrips: PUT create then GET returns it at revision 1', async () => {
    const deps = makeDeps();
    const app = createApp(deps);
    const put = await app.request(
      '/sync/speaker-corrections',
      json({ corrections: [write()] }, 'tok-pro', 'PUT')
    );
    expect(put.status).toBe(200);
    const putBody = (await put.json()) as { applied: { revision: number }[] };
    expect(putBody.applied[0]?.revision).toBe(1);

    const get = await app.request('/sync/speaker-corrections?meetingId=m1', auth('tok-pro'));
    expect(get.status).toBe(200);
    const body = (await get.json()) as { corrections: { id: string; toLabel: string }[] };
    expect(body.corrections).toHaveLength(1);
    expect(body.corrections[0]?.toLabel).toBe('Rahim');
  });

  it('OCC conflict: stale baseRevision returns 409 with the server state', async () => {
    const deps = makeDeps();
    const app = createApp(deps);
    await app.request(
      '/sync/speaker-corrections',
      json({ corrections: [write()] }, 'tok-pro', 'PUT')
    );
    // Second device writes against baseRevision 0 with DIFFERENT content.
    const res = await app.request(
      '/sync/speaker-corrections',
      json({ corrections: [write({ toLabel: 'Karim', deviceId: 'dev-b' })] }, 'tok-pro', 'PUT')
    );
    expect(res.status).toBe(409);
    const body = (await res.json()) as {
      error: string;
      conflicts: { id: string; server: { toLabel: string; revision: number } }[];
    };
    expect(body.error).toBe('conflict');
    expect(body.conflicts[0]?.server.toLabel).toBe('Rahim');
    expect(body.conflicts[0]?.server.revision).toBe(1);
    // Rebase on the server revision → applies.
    const rebased = await app.request(
      '/sync/speaker-corrections',
      json(
        { corrections: [write({ toLabel: 'Karim', deviceId: 'dev-b', baseRevision: 1 })] },
        'tok-pro',
        'PUT'
      )
    );
    expect(rebased.status).toBe(200);
    const rebasedBody = (await rebased.json()) as { applied: { revision: number }[] };
    expect(rebasedBody.applied[0]?.revision).toBe(2);
  });

  it('idempotent re-put: identical retry after a lost ack is applied, not conflicted', async () => {
    const deps = makeDeps();
    const app = createApp(deps);
    await app.request(
      '/sync/speaker-corrections',
      json({ corrections: [write()] }, 'tok-pro', 'PUT')
    );
    // Same content, same baseRevision (the ack was lost; the client retries).
    const retry = await app.request(
      '/sync/speaker-corrections',
      json({ corrections: [write()] }, 'tok-pro', 'PUT')
    );
    expect(retry.status).toBe(200);
    const body = (await retry.json()) as { applied: { revision: number }[] };
    expect(body.applied[0]?.revision).toBe(1);
  });

  it('scopes corrections per user and rejects unauthenticated access', async () => {
    const deps = makeDeps();
    const app = createApp(deps);
    await app.request(
      '/sync/speaker-corrections',
      json({ corrections: [write()] }, 'tok-pro', 'PUT')
    );
    const other = await app.request('/sync/speaker-corrections', auth('tok-free'));
    expect(((await other.json()) as { corrections: unknown[] }).corrections).toHaveLength(0);
    const anon = await app.request('/sync/speaker-corrections');
    expect(anon.status).toBe(401);
  });
});

describe('/sync/annotations', () => {
  const write = (over: Record<string, unknown> = {}) => ({
    id: 'ann-1',
    meetingId: 'm1',
    anchor: { segmentId: 'seg-1', startWord: 2, endSegmentId: 'seg-1', endWord: 6 },
    kind: 'comment',
    body: 'Follow up on this claim',
    assignee: null,
    dueAt: null,
    resolvedAt: null,
    createdAt: NOW,
    updatedAt: NOW,
    deletedAt: null,
    deviceId: 'dev-a',
    baseRevision: 0,
    ...over,
  });

  it('roundtrips: PUT create then GET by meeting returns it at revision 1', async () => {
    const deps = makeDeps();
    const app = createApp(deps);
    const put = await app.request(
      '/sync/annotations',
      json({ annotations: [write()] }, 'tok-pro', 'PUT')
    );
    expect(put.status).toBe(200);
    const putBody = (await put.json()) as { applied: { revision: number }[] };
    expect(putBody.applied[0]?.revision).toBe(1);

    const get = await app.request('/sync/annotations?meetingId=m1', auth('tok-pro'));
    expect(get.status).toBe(200);
    const body = (await get.json()) as {
      annotations: { id: string; body: string; anchor: { segmentId: string } }[];
    };
    expect(body.annotations).toHaveLength(1);
    expect(body.annotations[0]?.body).toBe('Follow up on this claim');
    expect(body.annotations[0]?.anchor.segmentId).toBe('seg-1');
  });

  it('OCC conflict: stale baseRevision returns 409 with the server state, rebase applies', async () => {
    const deps = makeDeps();
    const app = createApp(deps);
    await app.request('/sync/annotations', json({ annotations: [write()] }, 'tok-pro', 'PUT'));
    // Second device writes against baseRevision 0 with DIFFERENT content.
    const res = await app.request(
      '/sync/annotations',
      json(
        { annotations: [write({ body: 'Different note', deviceId: 'dev-b' })] },
        'tok-pro',
        'PUT'
      )
    );
    expect(res.status).toBe(409);
    const body = (await res.json()) as {
      error: string;
      conflicts: { id: string; server: { body: string; revision: number } }[];
    };
    expect(body.error).toBe('conflict');
    expect(body.conflicts[0]?.server.body).toBe('Follow up on this claim');
    expect(body.conflicts[0]?.server.revision).toBe(1);
    // Rebase on the server revision → applies.
    const rebased = await app.request(
      '/sync/annotations',
      json(
        { annotations: [write({ body: 'Different note', deviceId: 'dev-b', baseRevision: 1 })] },
        'tok-pro',
        'PUT'
      )
    );
    expect(rebased.status).toBe(200);
    const rebasedBody = (await rebased.json()) as { applied: { revision: number }[] };
    expect(rebasedBody.applied[0]?.revision).toBe(2);
  });

  it('idempotent re-put: identical retry after a lost ack is applied, not conflicted', async () => {
    const deps = makeDeps();
    const app = createApp(deps);
    await app.request('/sync/annotations', json({ annotations: [write()] }, 'tok-pro', 'PUT'));
    const retry = await app.request(
      '/sync/annotations',
      json({ annotations: [write()] }, 'tok-pro', 'PUT')
    );
    expect(retry.status).toBe(200);
    const body = (await retry.json()) as { applied: { revision: number }[] };
    expect(body.applied[0]?.revision).toBe(1);
  });

  it('cross-meeting open-action list: kind=action&openOnly=1 spans meetings, skips resolved/tombstoned', async () => {
    const deps = makeDeps();
    const app = createApp(deps);
    const rows = [
      write({ id: 'a-open', meetingId: 'm1', kind: 'action', assignee: 'Mina', dueAt: NOW }),
      write({ id: 'a-done', meetingId: 'm2', kind: 'action', resolvedAt: NOW }),
      write({ id: 'a-gone', meetingId: 'm2', kind: 'action', deletedAt: NOW }),
      write({ id: 'c-1', meetingId: 'm1', kind: 'comment' }),
    ];
    const put = await app.request(
      '/sync/annotations',
      json({ annotations: rows }, 'tok-pro', 'PUT')
    );
    expect(put.status).toBe(200);
    const res = await app.request('/sync/annotations?kind=action&openOnly=1', auth('tok-pro'));
    const body = (await res.json()) as { annotations: { id: string }[] };
    expect(body.annotations.map((a) => a.id)).toEqual(['a-open']);
    // An invalid kind is rejected, not silently ignored.
    const bad = await app.request('/sync/annotations?kind=bogus', auth('tok-pro'));
    expect(bad.status).toBe(400);
  });

  it('scopes annotations per user and rejects unauthenticated access', async () => {
    const deps = makeDeps();
    const app = createApp(deps);
    await app.request('/sync/annotations', json({ annotations: [write()] }, 'tok-pro', 'PUT'));
    const other = await app.request('/sync/annotations', auth('tok-free'));
    expect(((await other.json()) as { annotations: unknown[] }).annotations).toHaveLength(0);
    const anon = await app.request('/sync/annotations');
    expect(anon.status).toBe(401);
  });
});

describe('/sync/named-speakers', () => {
  const write = (over: Record<string, unknown> = {}) => ({
    id: 'spk-1',
    displayName: 'Rahim',
    embeddingRef: null,
    createdAt: NOW,
    updatedAt: NOW,
    deviceId: 'dev-a',
    baseRevision: 0,
    ...over,
  });

  it('roundtrips: PUT create then GET returns it at revision 1', async () => {
    const deps = makeDeps();
    const app = createApp(deps);
    const put = await app.request(
      '/sync/named-speakers',
      json({ speakers: [write()] }, 'tok-pro', 'PUT')
    );
    expect(put.status).toBe(200);
    const putBody = (await put.json()) as { applied: { revision: number }[] };
    expect(putBody.applied[0]?.revision).toBe(1);

    const get = await app.request('/sync/named-speakers', auth('tok-pro'));
    const body = (await get.json()) as { speakers: { displayName: string }[] };
    expect(body.speakers).toHaveLength(1);
    expect(body.speakers[0]?.displayName).toBe('Rahim');
  });

  it('OCC conflict on stale rename returns 409, then rebase applies at revision 2', async () => {
    const deps = makeDeps();
    const app = createApp(deps);
    await app.request('/sync/named-speakers', json({ speakers: [write()] }, 'tok-pro', 'PUT'));
    const res = await app.request(
      '/sync/named-speakers',
      json(
        { speakers: [write({ displayName: 'Rahim Uddin', deviceId: 'dev-b' })] },
        'tok-pro',
        'PUT'
      )
    );
    expect(res.status).toBe(409);
    const body = (await res.json()) as {
      conflicts: { server: { displayName: string; revision: number } }[];
    };
    expect(body.conflicts[0]?.server.displayName).toBe('Rahim');
    expect(body.conflicts[0]?.server.revision).toBe(1);

    const rebased = await app.request(
      '/sync/named-speakers',
      json(
        { speakers: [write({ displayName: 'Rahim Uddin', deviceId: 'dev-b', baseRevision: 1 })] },
        'tok-pro',
        'PUT'
      )
    );
    expect(rebased.status).toBe(200);
    expect(
      ((await rebased.json()) as { applied: { revision: number }[] }).applied[0]?.revision
    ).toBe(2);
  });

  it('idempotent re-put after a lost ack is applied, not conflicted', async () => {
    const deps = makeDeps();
    const app = createApp(deps);
    await app.request('/sync/named-speakers', json({ speakers: [write()] }, 'tok-pro', 'PUT'));
    const retry = await app.request(
      '/sync/named-speakers',
      json({ speakers: [write()] }, 'tok-pro', 'PUT')
    );
    expect(retry.status).toBe(200);
    expect(((await retry.json()) as { applied: { revision: number }[] }).applied[0]?.revision).toBe(
      1
    );
  });

  it('scopes per user and rejects unauthenticated access', async () => {
    const deps = makeDeps();
    const app = createApp(deps);
    await app.request('/sync/named-speakers', json({ speakers: [write()] }, 'tok-pro', 'PUT'));
    const other = await app.request('/sync/named-speakers', auth('tok-free'));
    expect(((await other.json()) as { speakers: unknown[] }).speakers).toHaveLength(0);
    const anon = await app.request('/sync/named-speakers');
    expect(anon.status).toBe(401);
  });
});

describe('/session/batch-token', () => {
  it('mints a batch token for an entitled user', async () => {
    const res = await createApp(makeDeps()).request('/session/batch-token', json({}, 'tok-pro'));
    expect(res.status).toBe(200);
    const body = (await res.json()) as { token: string; region: string };
    expect(body.token).toContain('fake-batch-token');
    expect(body.region).toBeTruthy();
  });

  it('mints a batch token for Starter without batchReprocess (first-time post-meeting)', async () => {
    const res = await createApp(makeStarterDeps()).request(
      '/session/batch-token',
      json({ reprocess: false }, 'tok-starter')
    );
    expect(res.status).toBe(200);
  });

  it('blocks reprocess (402) when batchReprocess is not on plan', async () => {
    const res = await createApp(makeStarterDeps()).request(
      '/session/batch-token',
      json({ reprocess: true }, 'tok-starter')
    );
    expect(res.status).toBe(402);
    const body = (await res.json()) as { reason: string };
    expect(body.reason).toBe('feature_not_in_plan');
  });

  it('blocks (402) when minutes are exhausted', async () => {
    const deps = makeDeps();
    await deps.store.recordUsageEvents('pro_user', [
      {
        clientEventId: '33333333-3333-4333-8333-333333333333',
        userId: 'pro_user',
        kind: 'stt.stream.tick',
        meetingId: null,
        billableSeconds: 1200 * 60,
        estCostUsd: 0,
        createdAt: NOW,
      },
    ]);
    const res = await createApp(deps).request('/session/batch-token', json({}, 'tok-pro'));
    expect(res.status).toBe(402);
  });

  it('does not mint when the authoritative batch route is disabled', async () => {
    const policy = defaultRoutingPolicy(NOW);
    const route = policy.routes.find((candidate) => candidate.capability === 'stt.batch');
    if (!route) throw new Error('default policy must contain stt.batch');
    route.enabled = false;
    const speechmatics = new FakeSpeechmaticsMinter();
    const deps: AppDeps = { ...makeDeps(), routingPolicy: policy, speechmatics };

    const res = await createApp(deps).request('/session/batch-token', json({}, 'tok-pro'));

    expect(res.status).toBe(503);
    expect(await res.json()).toMatchObject({ error: 'invalid_routing_policy' });
    expect(speechmatics.calls).toBe(0);
  });

  it('does not mint a Speechmatics token for a routed vendor without an exact adapter', async () => {
    const policy = defaultRoutingPolicy(NOW);
    const route = policy.routes.find((candidate) => candidate.capability === 'stt.batch');
    if (!route) throw new Error('default policy must contain stt.batch');
    route.primaryVendorId = 'assemblyai';
    route.fallbackVendorIds = ['speechmatics'];
    const speechmatics = new FakeSpeechmaticsMinter();
    const deps: AppDeps = { ...makeDeps(), routingPolicy: policy, speechmatics };

    const res = await createApp(deps).request('/session/batch-token', json({}, 'tok-pro'));

    expect(res.status).toBe(503);
    expect(await res.json()).toMatchObject({ error: 'invalid_routing_policy' });
    expect(speechmatics.calls).toBe(0);
  });

  it('does not mint when stored routing JSON is invalid', async () => {
    const speechmatics = new FakeSpeechmaticsMinter();
    const deps = makeDeps();
    deps.speechmatics = speechmatics;
    deps.store.getRoutingPolicySnapshot = async () => ({
      revision: 8,
      policy: { version: 8, routes: null },
    });

    const res = await createApp(deps).request('/session/batch-token', json({}, 'tok-pro'));

    expect(res.status).toBe(503);
    expect(await res.json()).toMatchObject({ error: 'invalid_routing_policy' });
    expect(speechmatics.calls).toBe(0);
  });
});

describe('/transcribe/batch', () => {
  it('accepts multipart audio and returns a proxied Speechmatics transcript', async () => {
    const form = new FormData();
    form.set('meetingId', 'm-batch');
    form.set('durationSeconds', '12');
    form.set('language', 'auto');
    form.set('fallbackLanguage', 'en');
    form.set('reprocess', 'false');
    form.set('audio', new Blob([new Uint8Array([1, 2, 3, 4])], { type: 'audio/wav' }), 'a.wav');
    const res = await createApp(makeDeps()).request('/transcribe/batch', {
      method: 'POST',
      headers: { authorization: 'Bearer tok-pro' },
      body: form,
    });
    expect(res.status).toBe(200);
    const body = (await res.json()) as {
      mode: string;
      jobId: string;
      transcript: { results: unknown[] };
    };
    expect(body.mode).toBe('proxy');
    expect(body.jobId).toContain('fake-batch');
    expect(body.transcript.results.length).toBeGreaterThan(0);
  });

  it('routes through the capability resolver when a routing policy is wired (LUM-0043)', async () => {
    // With the default routing policy, stt.batch resolves to speechmatics and runs
    // through the SpeechmaticsBatchAdapter; the response is equivalent and the API
    // call is attributed to the resolved vendor.
    const deps: AppDeps = { ...makeDeps(), routingPolicy: defaultRoutingPolicy(NOW) };
    const form = new FormData();
    form.set('meetingId', 'm-routed');
    form.set('durationSeconds', '20');
    form.set('language', 'bn'); // Bengali → the bn selector still resolves speechmatics
    form.set('fallbackLanguage', 'en');
    form.set('reprocess', 'false');
    form.set('audio', new Blob([new Uint8Array([9, 8, 7])], { type: 'audio/wav' }), 'a.wav');
    const res = await createApp(deps).request('/transcribe/batch', {
      method: 'POST',
      headers: { authorization: 'Bearer tok-pro' },
      body: form,
    });
    expect(res.status).toBe(200);
    const body = (await res.json()) as { jobId: string; transcript: { results: unknown[] } };
    expect(body.jobId).toContain('fake-batch'); // still the same underlying transcriber
    expect(body.transcript.results.length).toBeGreaterThan(0);
  });

  it('fails closed when the authoritative batch route is disabled', async () => {
    const policy = defaultRoutingPolicy(NOW);
    const batch = policy.routes.find((route) => route.capability === 'stt.batch');
    if (!batch) throw new Error('default policy must contain stt.batch');
    batch.enabled = false;
    const deps: AppDeps = { ...makeDeps(), routingPolicy: policy };
    const form = new FormData();
    form.set('meetingId', 'm-disabled-batch');
    form.set('durationSeconds', '20');
    form.set('language', 'en');
    form.set('reprocess', 'false');
    form.set('audio', new Blob([new Uint8Array([9, 8, 7])], { type: 'audio/wav' }), 'a.wav');

    const res = await createApp(deps).request('/transcribe/batch', {
      method: 'POST',
      headers: { authorization: 'Bearer tok-pro' },
      body: form,
    });

    expect(res.status).toBe(503);
    expect(await res.json()).toMatchObject({ error: 'invalid_routing_policy' });
  });

  it('does not send audio to language detection when the batch route is disabled', async () => {
    const policy = defaultRoutingPolicy(NOW);
    const route = policy.routes.find((candidate) => candidate.capability === 'stt.batch');
    if (!route) throw new Error('default policy must contain stt.batch');
    route.enabled = false;
    let detectorCalls = 0;
    const deps: AppDeps = {
      ...makeDeps(),
      routingPolicy: policy,
      languageDetector: {
        async detectLanguage() {
          detectorCalls += 1;
          return { primaryLanguage: 'en', languages: [{ language: 'en', confidence: 1 }] };
        },
      },
    };
    const form = new FormData();
    form.set('meetingId', 'm-disabled-auto-batch');
    form.set('durationSeconds', '20');
    form.set('language', 'auto');
    form.set('reprocess', 'false');
    form.set('audio', new Blob([new Uint8Array([9, 8, 7])], { type: 'audio/wav' }), 'a.wav');

    const res = await createApp(deps).request('/transcribe/batch', {
      method: 'POST',
      headers: { authorization: 'Bearer tok-pro' },
      body: form,
    });

    expect(res.status).toBe(503);
    expect(detectorCalls).toBe(0);
  });

  it('never executes the Speechmatics adapter for a different active batch vendor', async () => {
    const policy = defaultRoutingPolicy(NOW);
    const route = policy.routes.find((candidate) => candidate.capability === 'stt.batch');
    if (!route) throw new Error('default policy must contain stt.batch');
    route.primaryVendorId = 'assemblyai';
    route.fallbackVendorIds = ['speechmatics'];
    const batch = new FakeBatchTranscriber();
    const deps: AppDeps = { ...makeDeps(), routingPolicy: policy, batch };
    const form = new FormData();
    form.set('meetingId', 'm-assemblyai-batch');
    form.set('durationSeconds', '20');
    form.set('language', 'en');
    form.set('reprocess', 'false');
    form.set('audio', new Blob([new Uint8Array([9, 8, 7])], { type: 'audio/wav' }), 'a.wav');

    const res = await createApp(deps).request('/transcribe/batch', {
      method: 'POST',
      headers: { authorization: 'Bearer tok-pro' },
      body: form,
    });

    expect(res.status).toBe(503);
    expect(await res.json()).toMatchObject({ error: 'invalid_routing_policy' });
    expect(batch.calls).toBe(0);
  });

  it('does not send auto-language audio to a detector for an unsupported batch vendor', async () => {
    const policy = defaultRoutingPolicy(NOW);
    const route = policy.routes.find((candidate) => candidate.capability === 'stt.batch');
    if (!route) throw new Error('default policy must contain stt.batch');
    route.primaryVendorId = 'assemblyai';
    route.fallbackVendorIds = ['speechmatics'];
    let detectorCalls = 0;
    const deps: AppDeps = {
      ...makeDeps(),
      routingPolicy: policy,
      languageDetector: {
        async detectLanguage() {
          detectorCalls += 1;
          return { primaryLanguage: 'en', languages: [{ language: 'en', confidence: 1 }] };
        },
      },
    };
    const form = new FormData();
    form.set('meetingId', 'm-assemblyai-auto-batch');
    form.set('durationSeconds', '20');
    form.set('language', 'auto');
    form.set('reprocess', 'false');
    form.set('audio', new Blob([new Uint8Array([9, 8, 7])], { type: 'audio/wav' }), 'a.wav');

    const res = await createApp(deps).request('/transcribe/batch', {
      method: 'POST',
      headers: { authorization: 'Bearer tok-pro' },
      body: form,
    });

    expect(res.status).toBe(503);
    expect(detectorCalls).toBe(0);
  });

  const batchForm = (language: string) => {
    const form = new FormData();
    form.set('meetingId', 'm-lang');
    form.set('durationSeconds', '20');
    form.set('language', language);
    form.set('fallbackLanguage', 'en');
    form.set('reprocess', 'false');
    form.set('audio', new Blob([new Uint8Array([1, 2, 3])], { type: 'audio/wav' }), 'a.wav');
    return form;
  };
  const postBatch = (deps: AppDeps, language: string) =>
    createApp(deps).request('/transcribe/batch', {
      method: 'POST',
      headers: { authorization: 'Bearer tok-pro' },
      body: batchForm(language),
    });

  it('auto-detects the language and routes it through the resolver (LUM-0051)', async () => {
    // Detector reports Bengali → the effective language is `bn`, which hits the
    // bn quality selector, and the response records the detection.
    const deps: AppDeps = {
      ...makeDeps(),
      routingPolicy: defaultRoutingPolicy(NOW),
      languageDetector: new FakeLanguageDetector('bn'),
    };
    const res = await postBatch(deps, 'auto');
    expect(res.status).toBe(200);
    const body = (await res.json()) as {
      language: string;
      declaredLanguage: string;
      detectedLanguage: string | null;
      jobId: string;
    };
    expect(body.declaredLanguage).toBe('auto');
    expect(body.detectedLanguage).toBe('bn');
    expect(body.language).toBe('bn'); // effective language used for routing/attribution
    expect(body.jobId).toContain('fake-batch');
  });

  it('falls back to fallbackLanguage for auto when no detector is wired', async () => {
    const deps: AppDeps = { ...makeDeps(), routingPolicy: defaultRoutingPolicy(NOW) };
    const res = await postBatch(deps, 'auto');
    expect(res.status).toBe(200);
    const body = (await res.json()) as { language: string; detectedLanguage: string | null };
    expect(body.language).toBe('en'); // fallbackLanguage
    expect(body.detectedLanguage).toBeNull();
  });

  it('honors a manual language and never calls the detector', async () => {
    let called = false;
    const detector = {
      async detectLanguage() {
        called = true;
        return { primaryLanguage: 'bn', languages: [{ language: 'bn', confidence: 1 }] };
      },
    };
    const deps: AppDeps = {
      ...makeDeps(),
      routingPolicy: defaultRoutingPolicy(NOW),
      languageDetector: detector,
    };
    const res = await postBatch(deps, 'en');
    expect(res.status).toBe(200);
    const body = (await res.json()) as { language: string; detectedLanguage: string | null };
    expect(body.language).toBe('en');
    expect(body.detectedLanguage).toBeNull();
    expect(called).toBe(false);
  });

  it('records a low-confidence detection but routes via the fallback (LUM-0051)', async () => {
    // Detector guesses Bengali at only 0.3 confidence — we record the guess for
    // telemetry yet decline to trust it, routing/attributing via the fallback so
    // a weak detection can't mis-label the whole transcript.
    const detector = {
      async detectLanguage() {
        return { primaryLanguage: 'bn', languages: [{ language: 'bn', confidence: 0.3 }] };
      },
    };
    const deps: AppDeps = {
      ...makeDeps(),
      routingPolicy: defaultRoutingPolicy(NOW),
      languageDetector: detector,
    };
    const res = await postBatch(deps, 'auto');
    expect(res.status).toBe(200);
    const body = (await res.json()) as { language: string; detectedLanguage: string | null };
    expect(body.detectedLanguage).toBe('bn');
    expect(body.language).toBe('en');
  });
});

describe('/admin/vendors', () => {
  it('returns the vendor registry + routing summary for an admin', async () => {
    const res = await createApp(makeDeps()).request('/admin/vendors', auth('tok-admin'));
    expect(res.status).toBe(200);
    const body = (await res.json()) as {
      vendors: { id: string; status: string; supportsBengali: boolean }[];
      routing: { capability: string; primaryVendorId: string; hasBengaliSelector: boolean }[];
    };
    expect(body.vendors.find((v) => v.id === 'speechmatics')?.supportsBengali).toBe(true);
    const batch = body.routing.find((r) => r.capability === 'stt.batch');
    expect(batch?.primaryVendorId).toBe('speechmatics');
    expect(batch?.hasBengaliSelector).toBe(true);
  });

  it('forbids non-admin users', async () => {
    const res = await createApp(makeDeps()).request('/admin/vendors', auth('tok-pro'));
    expect(res.status).toBe(403);
  });
});

describe('GET /admin/routing-policy', () => {
  it('returns the default policy when none is stored, then the stored one after a PUT', async () => {
    const deps = makeDeps();
    const app = createApp(deps);
    const first = await app.request('/admin/routing-policy', auth('tok-admin'));
    expect(first.status).toBe(200);
    const before = (await first.json()) as { policy: { version: number; routes: unknown[] } };
    expect(before.policy.routes.length).toBeGreaterThan(0);

    const custom = { ...defaultRoutingPolicy(NOW), version: 7 };
    const saved = await app.request(
      '/admin/routing-policy',
      json({ expectedVersion: 0, mode: 'update', policy: custom }, 'tok-admin', 'PUT')
    );
    expect(saved.status).toBe(200);
    const after = await app.request('/admin/routing-policy', auth('tok-admin'));
    const body = (await after.json()) as { policy: { version: number } };
    expect(body.policy.version).toBe(1);
  });

  it('forbids non-admin', async () => {
    const res = await createApp(makeDeps()).request('/admin/routing-policy', auth('tok-pro'));
    expect(res.status).toBe(403);
  });
});

describe('PUT /admin/routing-policy', () => {
  it('persists a valid policy; /admin/vendors then reflects it', async () => {
    const deps = makeDeps();
    const app = createApp(deps);
    const policy = defaultRoutingPolicy(NOW);
    const put = await app.request(
      '/admin/routing-policy',
      json({ expectedVersion: 0, mode: 'update', policy }, 'tok-admin', 'PUT')
    );
    expect(put.status).toBe(200);
    // The stored policy is now what /admin/vendors summarizes.
    const view = await app.request('/admin/vendors', auth('tok-admin'));
    const body = (await view.json()) as { policyVersion: number };
    expect(body.policyVersion).toBe(1);
  });

  it('rejects a schema-invalid body with 400', async () => {
    const res = await createApp(makeDeps()).request(
      '/admin/routing-policy',
      json({ not: 'a policy' }, 'tok-admin', 'PUT')
    );
    expect(res.status).toBe(400);
  });

  it('rejects a policy routing to a non-active vendor with 422', async () => {
    // deepgram is benchmark-only in the seed → validateRoutingPolicy flags it.
    const bad = {
      version: 2,
      updatedAt: NOW,
      routes: [
        {
          capability: 'stt.batch',
          primaryVendorId: 'deepgram',
          fallbackVendorIds: [],
          selectors: [],
          failoverAfterConsecutiveErrors: 3,
          enabled: true,
        },
      ],
    };
    const res = await createApp(makeDeps()).request(
      '/admin/routing-policy',
      json({ expectedVersion: 0, mode: 'update', policy: bad }, 'tok-admin', 'PUT')
    );
    expect(res.status).toBe(422);
    const body = (await res.json()) as { problems: string[] };
    expect(body.problems.some((p) => /not active/.test(p))).toBe(true);
  });

  it('rejects a primary duplicated in fallbacks without mutating the stored policy', async () => {
    const deps = makeDeps();
    const baseline = defaultRoutingPolicy(NOW);
    await deps.store.initializeRoutingPolicy(baseline);
    const invalid = structuredClone(baseline);
    invalid.version += 1;
    const route = invalid.routes[0];
    if (!route) throw new Error('default policy must contain stt.batch');
    route.fallbackVendorIds = ['speechmatics'];
    const res = await createApp(deps).request(
      '/admin/routing-policy',
      json(
        { expectedVersion: baseline.version, mode: 'update', policy: invalid },
        'tok-admin',
        'PUT'
      )
    );
    expect(res.status).toBe(422);
    expect(((await res.json()) as { problems: string[] }).problems).toContain(
      "stt.batch fallback: primary vendor 'speechmatics' cannot also be a fallback"
    );
    expect((await deps.store.getRoutingPolicySnapshot()).policy).toEqual(baseline);
  });

  it('rejects an unknown canary vendor without mutating the stored policy', async () => {
    const deps = makeDeps();
    const baseline = defaultRoutingPolicy(NOW);
    await deps.store.initializeRoutingPolicy(baseline);
    const invalid = structuredClone(baseline);
    const live = invalid.routes.find((route) => route.capability === 'stt.live');
    if (!live) throw new Error('default policy must contain stt.live');
    live.canary = { vendorId: 'phantom-live', percent: 100 };

    const res = await createApp(deps).request(
      '/admin/routing-policy',
      json(
        { expectedVersion: baseline.version, mode: 'update', policy: invalid },
        'tok-admin',
        'PUT'
      )
    );

    expect(res.status).toBe(422);
    expect(((await res.json()) as { problems: string[] }).problems).toContain(
      "stt.live canary: unknown vendor 'phantom-live'"
    );
    expect((await deps.store.getRoutingPolicySnapshot()).policy).toEqual(baseline);
  });

  it('forbids non-admin', async () => {
    const res = await createApp(makeDeps()).request(
      '/admin/routing-policy',
      json(defaultRoutingPolicy(NOW), 'tok-pro', 'PUT')
    );
    expect(res.status).toBe(403);
  });

  it('records an audit entry with the changed capabilities', async () => {
    const deps = makeDeps();
    const app = createApp(deps);
    // First write establishes the baseline (all routes are additions from null).
    await app.request(
      '/admin/routing-policy',
      json(
        { expectedVersion: 0, mode: 'update', policy: defaultRoutingPolicy(NOW) },
        'tok-admin',
        'PUT'
      )
    );
    // Second write moves live STT to another deployed adapter → one change.
    const base = defaultRoutingPolicy(NOW);
    const next = {
      ...base,
      version: base.version + 1,
      routes: base.routes.map((r) =>
        r.capability === 'stt.live'
          ? { ...r, primaryVendorId: 'soniox', fallbackVendorIds: ['speechmatics'] }
          : r
      ),
    };
    const res = await app.request(
      '/admin/routing-policy',
      json({ expectedVersion: 1, mode: 'update', policy: next }, 'tok-admin', 'PUT')
    );
    const body = (await res.json()) as {
      changes: { kind: string; capability: string; before: string; after: string }[];
    };
    expect(body.changes).toContainEqual({
      kind: 'primary',
      capability: 'stt.live',
      before: 'speechmatics',
      after: 'soniox',
    });
    const audit = await deps.store.listAuditLog(10);
    expect(audit.some((e) => e.action === 'routing_policy.update')).toBe(true);
  });

  it('rejects a stale save with a safe 409 and leaves policy plus audit unchanged', async () => {
    const deps = makeDeps();
    const base = defaultRoutingPolicy(NOW);
    await deps.store.initializeRoutingPolicy(base);
    const firstDraft = structuredClone(base);
    const live = firstDraft.routes.find((route) => route.capability === 'stt.live');
    if (!live) throw new Error('default policy must contain stt.live');
    live.primaryVendorId = 'soniox';
    live.fallbackVendorIds = ['speechmatics'];
    live.selectors = [];
    const app = createApp(deps);

    const first = await app.request(
      '/admin/routing-policy',
      json({ expectedVersion: 0, mode: 'update', policy: firstDraft }, 'tok-admin', 'PUT')
    );
    expect(first.status).toBe(200);
    const stale = await app.request(
      '/admin/routing-policy',
      json({ expectedVersion: 0, mode: 'update', policy: base }, 'tok-admin', 'PUT')
    );

    expect(stale.status).toBe(409);
    expect(stale.headers.get('content-type')).toContain('application/problem+json');
    expect(await stale.json()).toMatchObject({
      code: 'routing_policy_version_conflict',
      expectedVersion: 0,
      currentVersion: 1,
    });
    expect((await deps.store.getRoutingPolicySnapshot()).policy).toMatchObject({
      version: 1,
      routes: expect.arrayContaining([
        expect.objectContaining({
          capability: 'stt.live',
          primaryVendorId: 'soniox',
        }),
      ]),
    });
    expect(
      (await deps.store.listAuditLog(10)).filter((entry) =>
        entry.action.startsWith('routing_policy.')
      )
    ).toHaveLength(1);
  });

  it('requires an explicit version-bound repair for an invalid stored policy', async () => {
    const deps = makeDeps();
    const invalid = defaultRoutingPolicy(NOW);
    invalid.version = 4;
    const batch = invalid.routes.find((route) => route.capability === 'stt.batch');
    if (!batch) throw new Error('default policy must contain stt.batch');
    batch.primaryVendorId = 'deepgram';
    await deps.store.initializeRoutingPolicy(invalid);
    const app = createApp(deps);

    const read = await app.request('/admin/routing-policy', auth('tok-admin'));
    expect(await read.json()).toMatchObject({
      state: 'invalid',
      revision: 4,
      policy: null,
      suggestedReplacement: { version: 4 },
    });
    const replacement = defaultRoutingPolicy(NOW);
    const normal = await app.request(
      '/admin/routing-policy',
      json({ expectedVersion: 4, mode: 'update', policy: replacement }, 'tok-admin', 'PUT')
    );
    expect(normal.status).toBe(409);
    const repaired = await app.request(
      '/admin/routing-policy',
      json({ expectedVersion: 4, mode: 'repair', policy: replacement }, 'tok-admin', 'PUT')
    );
    expect(repaired.status).toBe(200);
    expect((await deps.store.getRoutingPolicySnapshot()).policy).toMatchObject({ version: 5 });
    expect((await deps.store.listAuditLog(10))[0]).toMatchObject({
      action: 'routing_policy.repair',
      target: 'v5',
    });
  });

  it('stamps version, time, and actor on the server instead of trusting the draft', async () => {
    const deps = makeDeps();
    const candidate = {
      ...defaultRoutingPolicy(1),
      version: 99,
      updatedAt: 1,
      updatedBy: 'forged-client',
    };
    const res = await createApp(deps).request(
      '/admin/routing-policy',
      json({ expectedVersion: 0, mode: 'update', policy: candidate }, 'tok-admin', 'PUT')
    );
    expect(res.status).toBe(200);
    expect((await deps.store.getRoutingPolicySnapshot()).policy).toMatchObject({
      version: 1,
      updatedAt: NOW,
      updatedBy: 'admin_user',
    });
  });
});

describe('POST /admin/routing-policy/preview', () => {
  it.each(['assemblyai', 'meta'])('accepts %s as an implemented live canary', async (vendorId) => {
    const candidate = defaultRoutingPolicy(NOW);
    const live = candidate.routes.find((route) => route.capability === 'stt.live');
    if (!live) throw new Error('default policy must contain stt.live');
    live.canary = { vendorId, percent: 100 };
    const res = await createApp(makeDeps()).request(
      '/admin/routing-policy/preview',
      json({ expectedVersion: 0, mode: 'update', policy: candidate }, 'tok-admin')
    );
    expect(res.status).toBe(200);
  });

  it('rejects repeated fallbacks with descriptive problems', async () => {
    const invalid = defaultRoutingPolicy(NOW);
    const route = invalid.routes[0];
    if (!route) throw new Error('default policy must contain stt.batch');
    route.fallbackVendorIds = ['assemblyai', 'assemblyai'];
    const res = await createApp(makeDeps()).request(
      '/admin/routing-policy/preview',
      json({ expectedVersion: 0, mode: 'update', policy: invalid }, 'tok-admin')
    );
    expect(res.status).toBe(422);
    expect(((await res.json()) as { problems: string[] }).problems).toContain(
      "stt.batch fallback: vendor 'assemblyai' is duplicated"
    );
  });

  it('rejects a canary that does not implement the routed capability', async () => {
    const invalid = defaultRoutingPolicy(NOW);
    const batch = invalid.routes.find((route) => route.capability === 'stt.batch');
    if (!batch) throw new Error('default policy must contain stt.batch');
    batch.canary = { vendorId: 'meta', percent: 100 };

    const res = await createApp(makeDeps()).request(
      '/admin/routing-policy/preview',
      json({ expectedVersion: 0, mode: 'update', policy: invalid }, 'tok-admin')
    );

    expect(res.status).toBe(422);
    expect(((await res.json()) as { problems: string[] }).problems).toContain(
      "stt.batch canary: vendor 'meta' does not advertise 'stt.batch'"
    );
  });

  it('rejects a first-choice vendor whose product capability has no deployed adapter', async () => {
    const invalid = defaultRoutingPolicy(NOW);
    const batch = invalid.routes.find((route) => route.capability === 'stt.batch');
    if (!batch) throw new Error('default policy must contain stt.batch');
    batch.primaryVendorId = 'assemblyai';
    batch.fallbackVendorIds = ['speechmatics'];

    const res = await createApp(makeDeps()).request(
      '/admin/routing-policy/preview',
      json({ expectedVersion: 0, mode: 'update', policy: invalid }, 'tok-admin')
    );

    expect(res.status).toBe(422);
    expect(((await res.json()) as { problems: string[] }).problems).toContain(
      "stt.batch primary: vendor 'assemblyai' has no deployed stt.batch adapter"
    );
  });

  const moveLiveToSoniox = () => {
    const base = defaultRoutingPolicy(NOW);
    return {
      ...base,
      version: base.version + 1,
      routes: base.routes.map((r) =>
        r.capability === 'stt.live'
          ? { ...r, primaryVendorId: 'soniox', fallbackVendorIds: ['speechmatics'] }
          : r
      ),
    };
  };

  it('returns no previews when the candidate changes no primary route', async () => {
    const res = await createApp(makeDeps()).request(
      '/admin/routing-policy/preview',
      json({ expectedVersion: 0, mode: 'update', policy: defaultRoutingPolicy(NOW) }, 'tok-admin')
    );
    expect(res.status).toBe(200);
    const body = (await res.json()) as { changes: unknown[]; previews: unknown[] };
    expect(body.changes).toEqual([]);
    expect(body.previews).toEqual([]);
  });

  it('flags missing rate cards when a route moves to a vendor without matching SKUs', async () => {
    const res = await createApp(makeDeps()).request(
      '/admin/routing-policy/preview',
      json({ expectedVersion: 0, mode: 'update', policy: moveLiveToSoniox() }, 'tok-admin')
    );
    expect(res.status).toBe(200);
    const body = (await res.json()) as {
      previews: {
        capability: string;
        toVendorId: string;
        rateCardsResolved: boolean;
        missingRateCardSkus: string[];
        requiresPricingVerification: boolean;
      }[];
    };
    expect(body.previews).toHaveLength(1);
    const p = body.previews[0];
    expect(p?.capability).toBe('stt.live');
    expect(p?.toVendorId).toBe('soniox');
    // Soniox has no seeded rate cards matching Speechmatics live SKUs.
    expect(p?.rateCardsResolved).toBe(false);
    expect(p?.missingRateCardSkus).toContain('batch_standard');
    expect(p?.requiresPricingVerification).toBe(true);
  });

  it('honors requiredSkusByCapability overrides', async () => {
    const deps = makeDeps();
    const existingRateCard = (await deps.store.listRateCards())[0];
    if (!existingRateCard) throw new Error('expected a seeded rate card');
    await deps.store.updateRateCard({
      ...existingRateCard,
      provider: 'soniox',
      sku: 'soniox:stt-live:test',
      unit: 'hour',
      unitCostUsd: 0.25,
      source: 'test',
      verifiedAt: NOW,
    });
    const res = await createApp(deps).request(
      '/admin/routing-policy/preview',
      json(
        {
          policy: moveLiveToSoniox(),
          expectedVersion: 0,
          mode: 'update',
          requiredSkusByCapability: { 'stt.live': ['soniox:stt-live:test'] },
        },
        'tok-admin'
      )
    );
    expect(res.status).toBe(200);
    const body = (await res.json()) as {
      previews: { missingRateCardSkus: string[]; requiresPricingVerification: boolean }[];
    };
    expect(body.previews[0]?.missingRateCardSkus).toEqual([]);
    expect(body.previews[0]?.requiresPricingVerification).toBe(false);
  });

  it('rejects a schema-invalid body with 400', async () => {
    const res = await createApp(makeDeps()).request(
      '/admin/routing-policy/preview',
      json({ expectedVersion: 0, mode: 'update', policy: { not: 'valid' } }, 'tok-admin')
    );
    expect(res.status).toBe(400);
  });

  it('forbids non-admin', async () => {
    const res = await createApp(makeDeps()).request(
      '/admin/routing-policy/preview',
      json({ policy: defaultRoutingPolicy(NOW) }, 'tok-pro')
    );
    expect(res.status).toBe(403);
  });
});

describe('/chat + /recap proxy', () => {
  it('gates chat behind the aiAssistant feature (free user -> 402)', async () => {
    const res = await createApp(makeDeps()).request(
      '/chat',
      json({ meetingId: 'm1', messages: [{ role: 'user', content: 'hi' }] }, 'tok-free')
    );
    expect(res.status).toBe(402);
  });

  it('meters a cross-meeting ask as its own usage kind (LUM-0059 Gap 3)', async () => {
    const deps = makeDeps();
    const res = await createApp(deps).request(
      '/chat-cross',
      json(
        { meetingId: 'm1', messages: [{ role: 'user', content: 'across meetings?' }] },
        'tok-pro'
      )
    );
    expect(res.status).toBe(200);
    const rows = await deps.store.aggregateUsageInRange(0, Number.MAX_SAFE_INTEGER);
    const crossRow = rows.find((r) => r.kind === 'chat.cross_meeting.complete');
    expect(crossRow).toBeTruthy();
    expect(crossRow?.eventCount).toBe(1);
    // The plain chat kind is untouched by a cross-meeting ask.
    expect(rows.find((r) => r.kind === 'chat.complete')).toBeUndefined();
  });

  it('gates cross-meeting asks behind aiAssistant like regular chat', async () => {
    const res = await createApp(makeDeps()).request(
      '/chat-cross',
      json({ meetingId: 'm1', messages: [{ role: 'user', content: 'hi' }] }, 'tok-free')
    );
    expect(res.status).toBe(402);
  });

  it('proxies chat for a Pro user and records usage', async () => {
    const deps = makeDeps();
    const res = await createApp(deps).request(
      '/chat',
      json({ meetingId: 'm1', messages: [{ role: 'user', content: 'summarise' }] }, 'tok-pro')
    );
    expect(res.status).toBe(200);
    const body = (await res.json()) as { content: string };
    expect(body.content).toContain('fake completion');
    const rollup = await deps.store.getUsageRollup('pro_user');
    expect(rollup.aiCreditsUsed).toBeGreaterThanOrEqual(0);
  });

  it('sends the desktop chat token ceiling and passes the provider stop reason back', async () => {
    // LUM-0143 fix-order item 1 + 2b. Without `finishReason` the desktop guard
    // cannot tell a length cut-off from a grounding failure, so a truncated
    // answer reaches the user as "I couldn't verify that answer". And the
    // managed ceiling must match `CHAT_MAX_TOKENS` in
    // `apps/desktop/src-tauri/src/session_chat_ai.rs` — it had drifted to half.
    const deps = makeDeps();
    let seen: LlmChatRequest | undefined;
    deps.llm = {
      chat: async (req: LlmChatRequest) => {
        seen = req;
        return {
          content: 'cut off mid-sen',
          inTokens: 10,
          outTokens: 2048,
          finishReason: 'length',
        };
      },
    };
    const res = await createApp(deps).request(
      '/chat',
      json({ meetingId: 'm1', messages: [{ role: 'user', content: 'list everything' }] }, 'tok-pro')
    );

    expect(res.status).toBe(200);
    expect(seen?.maxTokens).toBe(2_048);
    expect(await res.json()).toMatchObject({ finishReason: 'length' });

    // The ordinary complete answer reports 'stop' and is not flagged as cut off.
    // (`llm.test.ts` covers the gateway omitting the field entirely — the field
    // is then absent rather than a fabricated 'stop'.)
    const quietRes = await createApp(makeDeps()).request(
      '/chat',
      json({ meetingId: 'm1', messages: [{ role: 'user', content: 'hi' }] }, 'tok-pro')
    );
    expect(await quietRes.json()).toMatchObject({ finishReason: 'stop' });
  });

  it('asks the default recap model for low reasoning and leaves the chat model alone (LUM-0298)', async () => {
    // The default recap model reasons before it writes; unasked, it spent a
    // short meeting's whole output budget, or ran past the gateway deadline.
    const deps = makeDeps();
    const seen: LlmChatRequest[] = [];
    deps.llm = {
      chat: async (req: LlmChatRequest) => {
        seen.push(req);
        return { content: '{}', inTokens: 10, outTokens: 20, finishReason: 'stop' };
      },
    };
    const app = createApp(deps);
    const recap = await app.request(
      '/recap',
      json({ meetingId: 'm1', messages: [{ role: 'user', content: 'recap this' }] }, 'tok-pro')
    );
    const chat = await app.request(
      '/chat',
      json({ meetingId: 'm1', messages: [{ role: 'user', content: 'hi' }] }, 'tok-pro')
    );

    expect(recap.status).toBe(200);
    expect(chat.status).toBe(200);
    expect(seen[0]).toMatchObject({
      model: 'gpt-5-nano',
      reasoningEffort: 'low',
      responseFormat: { type: 'json_object' },
    });
    expect(seen[1]?.model).toBe('gemini-2.5-flash-lite');
    expect(seen[1]).not.toHaveProperty('reasoningEffort');
  });

  it('blocks an unpriced effective model before calling the LLM gateway', async () => {
    const deps = makeDeps();
    await deps.store.setGlobalConfigDefaults({ chatModel: 'unpriced-model' });
    const gateway = deps.llm as FakeLlmGateway;
    const res = await createApp(deps).request(
      '/chat',
      json({ meetingId: 'm1', messages: [{ role: 'user', content: 'summarise' }] }, 'tok-pro')
    );

    expect(res.status).toBe(503);
    expect(await res.json()).toEqual({
      error: 'llm_rate_card_missing',
      reason: 'The configured managed AI model is temporarily unavailable.',
    });
    expect(gateway.calls).toBe(0);
    const rows = await deps.store.aggregateUsageInRange(0, Number.MAX_SAFE_INTEGER);
    expect(rows.find((row) => row.kind === 'chat.complete')).toBeUndefined();
  });

  // Capture recorder: test users aren't UUIDs so entries never persist to the
  // store (isPersistableUserId gate) — observe attribution at the record() call.
  const captureRecorder = () => {
    const calls: { provider: string; operation: string }[] = [];
    const recorder = {
      record: async (input: { provider: string; operation: string }) => {
        calls.push({ provider: input.provider, operation: input.operation });
        return null;
      },
    } as unknown as NonNullable<AppDeps['apiCalls']>;
    return { calls, recorder };
  };

  it('attributes the call log to assemblyai when no routing policy is wired', async () => {
    const { calls, recorder } = captureRecorder();
    const deps: AppDeps = { ...makeDeps(), apiCalls: recorder };
    const res = await createApp(deps).request(
      '/chat',
      json({ meetingId: 'm1', messages: [{ role: 'user', content: 'hi' }] }, 'tok-pro')
    );
    expect(res.status).toBe(200);
    const entry = calls.find((e) => e.operation === 'assemblyai.chat');
    expect(entry?.provider).toBe('assemblyai');
  });

  it('attributes the call log to the routed llm.chat vendor when a policy is wired', async () => {
    // Directly wire a policy routing llm.chat elsewhere (bypasses PUT validation on
    // purpose — this exercises attribution, not the registry gate). The operation id
    // stays on the closed enum; only provider attribution follows the route.
    const base = defaultRoutingPolicy(NOW);
    const { calls, recorder } = captureRecorder();
    const deps: AppDeps = {
      ...makeDeps(),
      apiCalls: recorder,
      routingPolicy: {
        ...base,
        routes: base.routes.map((r) =>
          r.capability === 'llm.chat' ? { ...r, primaryVendorId: 'phantom-llm' } : r
        ),
      },
    };
    await deps.store.updateRateCard({
      id: 'rc_aai_flash_in',
      provider: 'phantom-llm',
      sku: 'llm:gemini-2.5-flash-lite',
      unit: 'mtok_in',
      unitCostUsd: 0.1,
      effectiveFrom: 0,
      source: 'test',
      verifiedAt: NOW,
    });
    await deps.store.updateRateCard({
      id: 'rc_aai_flash_out',
      provider: 'phantom-llm',
      sku: 'llm:gemini-2.5-flash-lite',
      unit: 'mtok_out',
      unitCostUsd: 0.4,
      effectiveFrom: 0,
      source: 'test',
      verifiedAt: NOW,
    });
    const res = await createApp(deps).request(
      '/chat',
      json({ meetingId: 'm1', messages: [{ role: 'user', content: 'hi' }] }, 'tok-pro')
    );
    expect(res.status).toBe(503);
    const entry = calls.find((e) => e.operation === 'assemblyai.chat');
    expect(entry?.provider).toBe('routing-policy');
  });
});

describe('/admin/retention-status (LUM-0041)', () => {
  const DAY = 86_400_000;
  it('reports policy windows + counts usage events past retention (admin only)', async () => {
    const deps = makeDeps();
    await deps.store.recordUsageEvents('pro_user', [
      {
        clientEventId: '44444444-4444-4444-8444-444444444444',
        userId: 'pro_user',
        kind: 'stt.stream.tick',
        meetingId: null,
        billableSeconds: 60,
        estCostUsd: 0,
        createdAt: NOW - 800 * DAY, // past the 730-day usage window
      },
      {
        clientEventId: '55555555-5555-4555-8555-555555555555',
        userId: 'pro_user',
        kind: 'stt.stream.tick',
        meetingId: null,
        billableSeconds: 60,
        estCostUsd: 0,
        createdAt: NOW - DAY, // recent — within retention
      },
    ]);
    const res = await createApp(deps).request('/admin/retention-status', auth('tok-admin'));
    expect(res.status).toBe(200);
    const body = (await res.json()) as {
      asOf: number;
      categories: Array<{
        key: string;
        retentionDays: number;
        cutoff: number;
        expiredCount: number | null;
      }>;
    };
    expect(body.asOf).toBe(NOW);
    const usage = body.categories.find((c) => c.key === 'usage_event');
    expect(usage?.retentionDays).toBe(730);
    expect(usage?.cutoff).toBe(NOW - 730 * DAY);
    expect(usage?.expiredCount).toBe(1); // only the 800-day-old event
    // All documented categories are now counted (0 here — nothing seeded old).
    expect(body.categories.find((c) => c.key === 'audit_log')?.expiredCount).toBe(0);
    expect(body.categories.every((c) => typeof c.expiredCount === 'number')).toBe(true);
  });

  it('counts audit-log rows before a cutoff (LUM-0041)', async () => {
    const deps = makeDeps();
    await deps.store.appendAudit({
      actorUserId: 'admin_user',
      action: 'config.update_global',
      target: 'app_config',
      detail: null,
    });
    // The row exists now, so a far-future cutoff includes it and epoch-0 excludes it.
    expect(await deps.store.countAuditLogsBefore(Number.MAX_SAFE_INTEGER)).toBe(1);
    expect(await deps.store.countAuditLogsBefore(0)).toBe(0);
  });

  it('counts api-call logs past their (shorter) retention window', async () => {
    const deps = makeDeps();
    const apiLog = (id: string, createdAt: number) => ({
      id,
      requestId: `r-${id}`,
      userId: 'pro_user',
      userEmail: null,
      provider: 'speechmatics' as const,
      operation: 'stt.live_session' as const,
      channel: null,
      meetingId: null,
      sessionId: null,
      status: 'ok' as const,
      httpStatus: 200,
      durationMs: 10,
      billableSeconds: 0,
      inTokens: 0,
      outTokens: 0,
      estCostUsd: 0,
      errorCode: null,
      metadata: {},
      createdAt,
    });
    await deps.store.appendApiCallLog(apiLog('old', NOW - 200 * DAY)); // past the 90-day window
    await deps.store.appendApiCallLog(apiLog('new', NOW - DAY)); // recent
    const res = await createApp(deps).request('/admin/retention-status', auth('tok-admin'));
    const body = (await res.json()) as {
      categories: Array<{ key: string; expiredCount: number | null }>;
    };
    expect(body.categories.find((c) => c.key === 'api_call_log')?.expiredCount).toBe(1);
  });

  it('denies a non-admin', async () => {
    const res = await createApp(makeDeps()).request('/admin/retention-status', auth('tok-pro'));
    expect(res.status).not.toBe(200);
  });
});

describe('/usage/ingest', () => {
  it('defers unpriced Muse usage atomically and accepts one retry after rate configuration', async () => {
    const deps = makeDeps();
    const record = vi.spyOn(deps.store, 'recordUsageEvents');
    const events: UsageEvent[] = ['meta', 'speechmatics'].map((vendorId, index) => ({
      clientEventId: `22222222-2222-4222-8222-22222222222${index}`,
      userId: 'pro_user',
      kind: 'stt.stream.tick',
      meetingId: 'synthetic',
      billableSeconds: 120,
      estCostUsd: 0,
      createdAt: NOW,
      metadata: { vendorId: vendorId as 'meta' | 'speechmatics' },
    }));
    const app = createApp(deps);
    const deferred = await app.request('/usage/ingest', json({ events }, 'tok-pro'));
    expect(deferred.status).toBe(503);
    expect(deferred.headers.get('Retry-After')).toBe('60');
    expect(await deferred.json()).toEqual({
      error: 'usage_rate_card_missing',
      vendorId: 'meta',
      sku: 'rt_enhanced',
      retryable: true,
    });
    expect(record).not.toHaveBeenCalled();
    expect((await deps.store.getUsageRollup('pro_user')).minutesUsed).toBe(0);
    const cards = await deps.store.listRateCards();
    vi.spyOn(deps.store, 'listRateCards').mockResolvedValue([
      ...cards,
      {
        id: 'synthetic-meta-live',
        provider: 'meta',
        sku: 'rt_enhanced',
        unit: 'hour',
        unitCostUsd: 0.72,
        effectiveFrom: 0,
        source: 'synthetic-test',
        verifiedAt: NOW,
      },
    ]);
    const accepted = await app.request('/usage/ingest', json({ events }, 'tok-pro'));
    expect(accepted.status).toBe(200);
    expect(await accepted.json()).toMatchObject({ accepted: 2, duplicates: 0 });
    expect(record.mock.calls[0]?.[1][0]).toMatchObject({
      billableSeconds: 120,
      estCostUsd: 0.024,
      metadata: { vendorId: 'meta', channel: 'rt_enhanced' },
    });
    const repeated = await app.request('/usage/ingest', json({ events }, 'tok-pro'));
    expect(repeated.status).toBe(200);
    expect(await repeated.json()).toMatchObject({ accepted: 0, duplicates: 2 });
    expect((await deps.store.getUsageRollup('pro_user')).minutesUsed).toBe(4);
  });
  it('is idempotent on clientEventId', async () => {
    const deps = makeDeps();
    const event: UsageEvent = {
      clientEventId: '22222222-2222-4222-8222-222222222222',
      userId: 'pro_user',
      kind: 'stt.stream.tick',
      meetingId: 'm1',
      billableSeconds: 120,
      estCostUsd: 0.001,
      createdAt: NOW,
    };
    const app = createApp(deps);
    const first = await app.request('/usage/ingest', json({ events: [event] }, 'tok-pro'));
    const second = await app.request('/usage/ingest', json({ events: [event] }, 'tok-pro'));
    expect(((await first.json()) as { accepted: number }).accepted).toBe(1);
    expect(((await second.json()) as { duplicates: number }).duplicates).toBe(1);
    const rollup = await deps.store.getUsageRollup('pro_user');
    expect(rollup.minutesUsed).toBe(2);
  });

  it('accepts usage events when client userId differs (JWT is authoritative)', async () => {
    const deps = makeDeps();
    const event: UsageEvent = {
      clientEventId: '33333333-3333-4333-8333-333333333334',
      userId: 'wrong_user',
      kind: 'stt.stream.tick',
      meetingId: 'm2',
      billableSeconds: 300,
      estCostUsd: 0,
      createdAt: NOW,
    };
    const res = await createApp(deps).request(
      '/usage/ingest',
      json({ events: [event] }, 'tok-pro')
    );
    expect(res.status).toBe(200);
    expect(((await res.json()) as { accepted: number }).accepted).toBe(1);
    const rollup = await deps.store.getUsageRollup('pro_user');
    expect(rollup.minutesUsed).toBe(5);
  });
});

describe('/admin/rate-cards creation', () => {
  const request = {
    provider: 'meta',
    sku: 'rt_standard',
    unit: 'hour',
    unitCostUsd: 0.72,
    source: 'synthetic-price-reference',
    verified: true,
  };

  it.each(['meta', 'assemblyai'])(
    'creates and reads back a verified %s live card without changing existing rates',
    async (provider) => {
      const deps = makeDeps();
      const app = createApp(deps);
      const before = await deps.store.listRateCards();
      const result = await app.request(
        '/admin/rate-cards',
        json({ ...request, provider }, 'tok-admin')
      );
      expect(result.status).toBe(201);
      const { card } = (await result.json()) as {
        card: import('@lumen/shared-contracts').ProviderRateCard;
      };
      expect(card).toMatchObject({
        provider,
        sku: 'rt_standard',
        unit: 'hour',
        unitCostUsd: 0.72,
        source: request.source,
        effectiveFrom: NOW,
        verifiedAt: NOW,
      });
      const readback = await app.request('/admin/rate-cards', auth('tok-admin'));
      expect(await readback.json()).toEqual({ rateCards: [...before, card] });
      expect(await deps.store.listAuditLog()).toEqual(
        expect.arrayContaining([
          expect.objectContaining({
            action: 'rate_card.create',
            target: card.id,
            detail: expect.objectContaining({ provider, sku: 'rt_standard', unitCostUsd: 0.72 }),
          }),
        ])
      );
      const duplicate = await app.request(
        '/admin/rate-cards',
        json({ ...request, provider, unitCostUsd: 5 }, 'tok-admin')
      );
      expect(duplicate.status).toBe(409);
      expect(await deps.store.listRateCards()).toEqual([...before, card]);
    }
  );

  it('allows retry after the atomic store operation fails without publishing a rate', async () => {
    const deps = makeDeps();
    const before = await deps.store.listRateCards();
    const create = vi
      .spyOn(deps.store, 'createLiveRateCard')
      .mockRejectedValueOnce(new Error('synthetic transaction failure'));
    const app = createApp(deps);
    expect((await app.request('/admin/rate-cards', json(request, 'tok-admin'))).status).toBe(500);
    expect(await deps.store.listRateCards()).toEqual(before);
    expect(await deps.store.listAuditLog()).toEqual([]);
    expect((await app.request('/admin/rate-cards', json(request, 'tok-admin'))).status).toBe(201);
    expect(create).toHaveBeenLastCalledWith(
      expect.objectContaining({ provider: 'meta' }),
      expect.objectContaining({ action: 'rate_card.create', actorUserId: null })
    );
    expect(await deps.store.listAuditLog()).toHaveLength(1);
  });

  it.each(['tok-pro', 'not-a-token'])('does not provision prices for %s', async (token) => {
    const deps = makeDeps();
    const before = await deps.store.listRateCards();
    const result = await createApp(deps).request('/admin/rate-cards', json(request, token));
    expect([401, 403]).toContain(result.status);
    expect(await deps.store.listRateCards()).toEqual(before);
  });

  it.each([
    { verified: false },
    { unitCostUsd: -1 },
    { source: '  ' },
    { sku: 'batch_standard' },
    { unit: 'mtok_in' },
    { effectiveFrom: 0 },
    { verifiedAt: 0 },
  ])('rejects invalid or unverified creation %j', async (override) => {
    const deps = makeDeps();
    const result = await createApp(deps).request(
      '/admin/rate-cards',
      json({ ...request, ...override }, 'tok-admin')
    );
    expect(result.status).toBe(400);
    expect((await deps.store.listRateCards()).some((card) => card.provider === 'meta')).toBe(false);
  });

  it('rejects an unregistered provider through the capability guard', async () => {
    const deps = makeDeps();
    const result = await createApp(deps).request(
      '/admin/rate-cards',
      json({ ...request, provider: 'not-a-vendor' }, 'tok-admin')
    );
    expect(result.status).toBe(422);
    expect(await result.json()).toEqual({ error: 'live_provider_unsupported' });
    expect(
      (await deps.store.listRateCards()).some((card) => card.provider === 'not-a-vendor')
    ).toBe(false);
  });

  it('makes deferred Muse usage payable through an explicit administrator operation', async () => {
    const deps = makeDeps();
    const app = createApp(deps);
    const events: UsageEvent[] = [
      {
        clientEventId: '22222222-2222-4222-8222-222222222229',
        userId: 'pro_user',
        kind: 'stt.stream.tick',
        meetingId: 'synthetic',
        billableSeconds: 120,
        estCostUsd: 0,
        createdAt: NOW,
        metadata: { vendorId: 'meta' },
      },
    ];
    expect((await app.request('/usage/ingest', json({ events }, 'tok-pro'))).status).toBe(503);
    expect(
      (
        await app.request(
          '/admin/rate-cards',
          json({ ...request, sku: 'rt_enhanced' }, 'tok-admin')
        )
      ).status
    ).toBe(201);
    const retry = await app.request('/usage/ingest', json({ events }, 'tok-pro'));
    expect(retry.status).toBe(200);
    expect(await retry.json()).toMatchObject({ accepted: 1, duplicates: 0 });
    expect((await deps.store.getUsageRollup('pro_user')).minutesUsed).toBe(2);
  });
});

describe('/billing/webhook', () => {
  it('rejects a bad signature', async () => {
    const res = await createApp(makeDeps()).request('/billing/webhook', {
      method: 'POST',
      headers: { 'paddle-signature': 'ts=1;h1=bad' },
      body: '{}',
    });
    expect(res.status).toBe(400);
  });

  it('upserts a subscription on a valid signed event', async () => {
    const deps = makeDeps();
    const body = JSON.stringify({
      event_id: 'evt_x',
      event_type: 'subscription.activated',
      data: {
        id: 'pad_new',
        status: 'active',
        custom_data: { user_id: 'free_user', plan_revision_id: 'rev_starter_1' },
        current_billing_period: { ends_at: '2026-09-01T00:00:00Z' },
      },
    });
    const ts = Math.floor(NOW / 1000);
    const h1 = createHmac('sha256', PADDLE_SECRET).update(`${ts}:${body}`).digest('hex');
    const res = await createApp(deps).request('/billing/webhook', {
      method: 'POST',
      headers: { 'paddle-signature': `ts=${ts};h1=${h1}` },
      body,
    });
    expect(res.status).toBe(200);
    const sub = await deps.store.getSubscriptionByUser('free_user');
    expect(sub?.planRevisionId).toBe('rev_starter_1');
  });
});

describe('/admin', () => {
  it('filters API logs for every routed vendor and rejects malformed providers', async () => {
    const deps = makeDeps();
    const base = {
      userId: null,
      userEmail: null,
      operation: 'stt.live_session' as const,
      channel: 'rt_standard',
      meetingId: null,
      sessionId: null,
      status: 'ok' as const,
      httpStatus: 200,
      durationMs: 10,
      billableSeconds: null,
      inTokens: null,
      outTokens: null,
      estCostUsd: null,
      errorCode: null,
      metadata: {},
      createdAt: NOW,
    };
    await deps.store.appendApiCallLog({
      ...base,
      id: 'log-elevenlabs',
      requestId: 'req-elevenlabs',
      provider: 'elevenlabs',
    });
    await deps.store.appendApiCallLog({
      ...base,
      id: 'log-speechmatics',
      requestId: 'req-speechmatics',
      provider: 'speechmatics',
    });

    const app = createApp(deps);
    const filtered = await app.request('/admin/api-logs?provider=elevenlabs', auth('tok-admin'));
    expect(filtered.status).toBe(200);
    expect(await filtered.json()).toMatchObject({
      total: 1,
      entries: [{ id: 'log-elevenlabs', provider: 'elevenlabs' }],
    });

    const malformed = await app.request('/admin/api-logs?provider=Speechmatics', auth('tok-admin'));
    expect(malformed.status).toBe(400);
    expect(await malformed.json()).toEqual({ error: 'invalid_query' });
  });

  it('forbids non-admins', async () => {
    const res = await createApp(makeDeps()).request('/admin/plans', auth('tok-pro'));
    expect(res.status).toBe(403);
  });

  it('rejects missing auth with 401', async () => {
    const res = await createApp(makeDeps()).request('/admin/plans');
    expect(res.status).toBe(401);
  });

  it('returns admin overview', async () => {
    const res = await createApp(makeDeps()).request('/admin/overview', auth('tok-admin'));
    expect(res.status).toBe(200);
    const body = (await res.json()) as {
      plans: { total: number };
      subscribers: { active: number; total: number };
      planDistribution: Record<string, number>;
    };
    expect(body.plans.total).toBeGreaterThan(0);
    expect(body.subscribers.active).toBe(1);
    // Per-plan distribution is authoritative (over ALL subscriptions), so its
    // counts must sum to the subscriber total — the invariant PlansPage relies
    // on instead of tallying the 100-capped /admin/users page (LUM-0013).
    expect(Object.keys(body.planDistribution).length).toBeGreaterThan(0);
    const distTotal = Object.values(body.planDistribution).reduce((a, b) => a + b, 0);
    expect(distTotal).toBe(body.subscribers.total);
  });

  it('returns admin users with usage', async () => {
    const res = await createApp(makeDeps()).request('/admin/users', auth('tok-admin'));
    expect(res.status).toBe(200);
    const body = (await res.json()) as {
      users: Array<{ userId: string; usageAdjustments: unknown }>;
    };
    expect(body.users.some((u: { userId: string }) => u.userId === 'pro_user')).toBe(true);
    expect(body.users[0]?.usageAdjustments).toBeDefined();
  });

  it('does not 500 when searching and a user has a null email (LUM-0099)', async () => {
    const deps = makeDeps();
    // A Postgres row can violate the `email` contract (OAuth/phone users with no
    // email) — the admin/users search filter must not crash on it. Cast past the
    // typed store to model the real-world null the memory seed never produces.
    await deps.store.upsertAppUser({
      id: '33333333-3333-4333-8333-333333333333',
      email: null as unknown as string,
      status: 'active',
      createdAt: NOW,
      byokEnabled: false,
    });
    // A query that matches NO userId forces evaluation of the email branch (the
    // one that used to throw `null.toLowerCase()`).
    const res = await createApp(deps).request('/admin/users?q=zzz-no-such-user', auth('tok-admin'));
    expect(res.status).toBe(200);
    const body = (await res.json()) as { users: unknown[] };
    expect(Array.isArray(body.users)).toBe(true);
  });

  it('does not 500 when a top-level source query fails — degrades + logs (LUM-0099)', async () => {
    const errors: Array<Record<string, unknown>> = [];
    const deps = makeDeps();
    const badStore = Object.create(deps.store);
    // A migration-lagged column on ONE table (here app_user) must not 500 the list.
    badStore.listAppUsers = async () => {
      throw new Error('column "byok_enabled" does not exist');
    };
    const app = createApp({ ...deps, store: badStore, errorLogSink: (e) => errors.push({ ...e }) });
    const res = await app.request('/admin/users', auth('tok-admin'));

    expect(res.status).toBe(200); // degraded, not a total failure
    const body = (await res.json()) as { users: unknown[] };
    expect(Array.isArray(body.users)).toBe(true);
    // pro_user still shows (it comes from the subscription source, which loaded).
    expect(errors.some((e) => String(e.path).includes('listAppUsers'))).toBe(true);
    expect(errors.some((e) => String(e.message).includes('byok_enabled'))).toBe(true);
  });

  it('does not 500 the whole list when one user usage resolution throws (LUM-0099)', async () => {
    const errors: Array<Record<string, unknown>> = [];
    const deps = makeDeps(); // seeds pro_user via a subscription
    const badStore = Object.create(deps.store);
    // Model a per-user query hitting a migration-lagged column for ONE account
    // (e.g. usage_event.in_tokens missing) — the classic env-specific 500.
    badStore.getUsageRollup = async (uid: string) => {
      throw new Error(`column "in_tokens" does not exist (user ${uid})`);
    };
    const app = createApp({ ...deps, store: badStore, errorLogSink: (e) => errors.push({ ...e }) });
    const res = await app.request('/admin/users', auth('tok-admin'));

    // The list still loads (degraded), not a total 500.
    expect(res.status).toBe(200);
    const body = (await res.json()) as {
      users: Array<{ userId: string; usage: { minutesUsed: number } }>;
    };
    const pro = body.users.find((u) => u.userId === 'pro_user');
    expect(pro).toBeDefined();
    expect(pro?.usage.minutesUsed).toBe(0); // degraded to zero, not crashed
    // The cause is logged so the failing account is diagnosable.
    expect(errors.length).toBeGreaterThanOrEqual(1);
    expect(String(errors[0]?.message)).toContain('in_tokens');
  });

  it('returns app users even when they have no trial or subscription', async () => {
    const deps = makeDeps();
    await deps.store.upsertAppUser({
      id: '22222222-2222-4222-8222-222222222222',
      email: 'viewer@example.com',
      status: 'active',
      createdAt: NOW,
      byokEnabled: false,
    });
    const res = await createApp(deps).request('/admin/users', auth('tok-admin'));
    expect(res.status).toBe(200);
    const body = (await res.json()) as {
      users: Array<{ userId: string; email: string | null; status: string }>;
    };
    expect(body.users).toContainEqual(
      expect.objectContaining({
        userId: '22222222-2222-4222-8222-222222222222',
        email: 'viewer@example.com',
        status: 'active',
      })
    );
  });

  it('grants bonus usage and reflects it in entitlements', async () => {
    const deps = makeDeps();
    const app = createApp(deps);
    const grant = await app.request(
      '/admin/users/pro_user/usage-adjustment',
      json({ direction: 'bonus', minutes: 100, aiCredits: 25 }, 'tok-admin')
    );
    expect(grant.status).toBe(200);
    const grantBody = (await grant.json()) as {
      usageAdjustments: { bonusMinutes: number; bonusAiCredits: number };
    };
    expect(grantBody.usageAdjustments.bonusMinutes).toBe(100);
    expect(grantBody.usageAdjustments.bonusAiCredits).toBe(25);

    const ent = await app.request('/me/entitlements', auth('tok-pro'));
    const env = SignedEntitlement.parse(await ent.json());
    expect(env.payload.includedMinutes).toBe(1300);
    expect(env.payload.aiCredits).toBe(6025);
  });

  it('reduces recorded usage for the current period', async () => {
    const deps = makeDeps();
    await deps.store.recordUsageEvents('pro_user', [
      {
        clientEventId: '00000000-0000-4000-8000-000000000010',
        userId: 'pro_user',
        kind: 'stt.stream.tick',
        meetingId: 'm1',
        billableSeconds: 7200,
        estCostUsd: 0,
        createdAt: NOW,
      },
    ]);
    const app = createApp(deps);
    const reduce = await app.request(
      '/admin/users/pro_user/usage-adjustment',
      json({ direction: 'usage_reduction', minutes: 60 }, 'tok-admin')
    );
    expect(reduce.status).toBe(200);
    const body = (await reduce.json()) as { usage: { minutesUsed: number } };
    expect(body.usage.minutesUsed).toBe(60);

    const users = await app.request('/admin/users', auth('tok-admin'));
    const list = (await users.json()) as {
      users: { userId: string; usage: { minutesUsed: number } }[];
    };
    expect(list.users.find((u) => u.userId === 'pro_user')?.usage.minutesUsed).toBe(60);
  });

  it('rejects usage reductions beyond recorded usage', async () => {
    const deps = makeDeps();
    const app = createApp(deps);
    const res = await app.request(
      '/admin/users/pro_user/usage-adjustment',
      json({ direction: 'usage_reduction', minutes: 1 }, 'tok-admin')
    );
    expect(res.status).toBe(409);
    expect(((await res.json()) as { error: string }).error).toBe('reduction_exceeds_minutes_used');
  });

  it('returns global config defaults', async () => {
    const res = await createApp(makeDeps()).request('/admin/config', auth('tok-admin'));
    expect(res.status).toBe(200);
    const body = (await res.json()) as { defaults: unknown };
    expect(body.defaults).toBeDefined();
  });

  it('clears only the global speaker source and reads back plan inheritance', async () => {
    const deps = makeDeps();
    const otherDefaults = {
      maxSpeakers: 7,
      sonioxEndpointing: {
        enabled: true,
        latencyAdjustmentLevel: 2,
        sensitivity: 0.3,
        maxDelayMs: 1500,
      },
    };
    await deps.store.setGlobalConfigDefaults({ speakerIdentitySource: 'vendor', ...otherDefaults });
    const app = createApp(deps);
    const initial = await app.request('/admin/users/pro_user/effective-config', auth('tok-admin'));
    expect(await initial.json()).toMatchObject({
      config: { speakerIdentitySource: 'vendor', maxSpeakers: 7 },
    });
    const clear = await app.request(
      '/admin/config',
      json({ speakerIdentitySource: null }, 'tok-admin', 'PUT')
    );
    expect(clear.status).toBe(200);
    const persisted = await app.request('/admin/config', auth('tok-admin'));
    expect(await persisted.json()).toEqual({ defaults: otherDefaults });
    const effective = await app.request(
      '/admin/users/pro_user/effective-config',
      auth('tok-admin')
    );
    expect(await effective.json()).toMatchObject({
      config: { speakerIdentitySource: 'local', maxSpeakers: 7 },
    });
  });

  it('clears only the user speaker source and reads back the global default', async () => {
    const deps = makeDeps();
    await deps.store.setGlobalConfigDefaults({ speakerIdentitySource: 'local' });
    await deps.store.setUserConfigOverride('pro_user', {
      speakerIdentitySource: 'vendor',
      maxSpeakers: 8,
    });
    const app = createApp(deps);
    const initial = await app.request('/admin/users/pro_user/effective-config', auth('tok-admin'));
    expect(await initial.json()).toMatchObject({
      config: { speakerIdentitySource: 'vendor', maxSpeakers: 8 },
    });
    const clear = await app.request(
      '/admin/users/pro_user/config-override',
      json({ speakerIdentitySource: null }, 'tok-admin', 'PUT')
    );
    expect(clear.status).toBe(200);
    const persisted = await app.request('/admin/users/pro_user/config-override', auth('tok-admin'));
    expect(await persisted.json()).toEqual({ override: { maxSpeakers: 8 } });
    const effective = await app.request(
      '/admin/users/pro_user/effective-config',
      auth('tok-admin')
    );
    expect(await effective.json()).toMatchObject({
      config: { speakerIdentitySource: 'local', maxSpeakers: 8 },
    });
  });

  it('updates global config', async () => {
    const app = createApp(makeDeps());
    const res = await app.request(
      '/admin/config',
      json(
        {
          recapModel: 'gpt-5-nano',
          localContextAdvanceMs: 4_000,
          sonioxEndpointing: {
            enabled: true,
            latencyAdjustmentLevel: 2,
            sensitivity: 0.3,
            maxDelayMs: 1_500,
          },
        },
        'tok-admin',
        'PUT'
      )
    );
    expect(res.status).toBe(200);
    const body = (await res.json()) as {
      defaults: {
        recapModel?: string;
        localContextAdvanceMs?: number;
        sonioxEndpointing?: { maxDelayMs?: number };
      };
    };
    expect(body.defaults.recapModel).toBe('gpt-5-nano');
    expect(body.defaults.localContextAdvanceMs).toBe(4_000);
    expect(body.defaults.sonioxEndpointing?.maxDelayMs).toBe(1_500);
  });

  it('rejects a global model unless both routed-vendor token rate cards exist', async () => {
    const deps = makeDeps();
    await deps.store.updateRateCard({
      id: 'rc_aai_nano_in',
      provider: 'assemblyai',
      sku: 'llm:custom-priced-model',
      unit: 'mtok_in',
      unitCostUsd: 1,
      effectiveFrom: 0,
      source: 'test',
      verifiedAt: NOW,
    });
    const res = await createApp(deps).request(
      '/admin/config',
      json({ recapModel: 'custom-priced-model' }, 'tok-admin', 'PUT')
    );

    expect(res.status).toBe(409);
    expect(await res.json()).toEqual({
      error: 'llm_rate_card_missing',
      provider: 'assemblyai',
      model: 'custom-priced-model',
      sku: 'llm:custom-priced-model',
      missingUnits: ['mtok_out'],
    });
    expect(await deps.store.getGlobalConfigDefaults()).not.toHaveProperty(
      'recapModel',
      'custom-priced-model'
    );
  });

  it.each([
    {
      path: '/admin/plans/revisions',
      method: 'POST',
      body: { baseRevisionId: 'rev_starter_1', technical: { recapModel: 'unpriced-model' } },
    },
    {
      path: '/admin/plans/revisions/rev_starter_1',
      method: 'PATCH',
      body: { technical: { chatModel: 'unpriced-model' } },
    },
    {
      path: '/admin/users/pro_user/config-override',
      method: 'PUT',
      body: { chatModel: 'unpriced-model' },
    },
    {
      path: '/admin/users/config-override/bulk',
      method: 'POST',
      body: { userIds: ['pro_user'], override: { recapModel: 'unpriced-model' } },
    },
    {
      path: '/admin/config-rollouts',
      method: 'POST',
      body: {
        target: { userIds: ['pro_user'] },
        override: { recapModel: 'unpriced-model' },
      },
    },
  ])('rejects unpriced models through $method $path', async ({ path, method, body }) => {
    const res = await createApp(makeDeps()).request(path, json(body, 'tok-admin', method));
    expect(res.status).toBe(409);
    expect(await res.json()).toMatchObject({
      error: 'llm_rate_card_missing',
      provider: 'assemblyai',
      model: 'unpriced-model',
      missingUnits: ['mtok_in', 'mtok_out'],
    });
  });

  it('rejects an unsafe local speaker context cadence', async () => {
    const res = await createApp(makeDeps()).request(
      '/admin/config',
      json({ localContextAdvanceMs: 1_000 }, 'tok-admin', 'PUT')
    );
    expect(res.status).toBe(400);
  });

  it('rejects an unsafe Soniox endpoint maximum delay', async () => {
    const res = await createApp(makeDeps()).request(
      '/admin/config',
      json(
        {
          sonioxEndpointing: {
            enabled: true,
            latencyAdjustmentLevel: 2,
            sensitivity: 0.3,
            maxDelayMs: 100,
          },
        },
        'tok-admin',
        'PUT'
      )
    );
    expect(res.status).toBe(400);
  });

  it('lists public plans without auth', async () => {
    const res = await createApp(makeDeps()).request('/plans');
    expect(res.status).toBe(200);
    const body = (await res.json()) as { plans: Array<{ isPublic: boolean }> };
    expect(body.plans.every((p: { isPublic: boolean }) => p.isPublic)).toBe(true);
  });

  it('creates a plan revision fork', async () => {
    const app = createApp(makeDeps());
    const res = await app.request(
      '/admin/plans/revisions',
      json({ baseRevisionId: 'rev_pro_1', priceUsd: 31 }, 'tok-admin')
    );
    expect(res.status).toBe(201);
    const body = (await res.json()) as { revision: { version: number; priceUsd: number } };
    expect(body.revision.version).toBe(2);
    expect(body.revision.priceUsd).toBe(31);
  });

  it('updates plan revision paddle price id in place', async () => {
    const app = createApp(makeDeps());
    const patch = await app.request(
      '/admin/plans/revisions/rev_starter_1',
      json({ paddlePriceId: 'pri_test_starter' }, 'tok-admin', 'PATCH')
    );
    expect(patch.status).toBe(200);
    const body = (await patch.json()) as { revision: { paddlePriceId: string | null } };
    expect(body.revision.paddlePriceId).toBe('pri_test_starter');
  });

  it('rejects pricing edits when subscribers are pinned', async () => {
    const app = createApp(makeDeps());
    const patch = await app.request(
      '/admin/plans/revisions/rev_pro_1',
      json({ priceUsd: 99 }, 'tok-admin', 'PATCH')
    );
    expect(patch.status).toBe(409);
    expect(((await patch.json()) as { error: string }).error).toBe('pricing_locked');
  });

  it('deletes an unused plan revision', async () => {
    const app = createApp(makeDeps());
    const create = await app.request(
      '/admin/plans/revisions',
      json({ baseRevisionId: 'rev_pro_1', priceUsd: 99, isPublic: false }, 'tok-admin')
    );
    const { revision } = (await create.json()) as { revision: { id: string } };
    const del = await app.request(`/admin/plans/revisions/${revision.id}`, {
      method: 'DELETE',
      headers: { authorization: 'Bearer tok-admin' },
    });
    expect(del.status).toBe(200);
  });

  it('lets admins list plans and detect drift', async () => {
    const app = createApp(makeDeps());
    const plans = await app.request('/admin/plans', auth('tok-admin'));
    expect(plans.status).toBe(200);
    const drift = await app.request(
      '/admin/drift-check',
      json(
        {
          observations: [
            { provider: 'speechmatics', sku: 'rt_enhanced', unit: 'hour', unitCostUsd: 0.7 },
          ],
        },
        'tok-admin'
      )
    );
    expect(((await drift.json()) as { alerts: unknown[] }).alerts.length).toBe(1);
  });

  it('runs pricing monitor and opens inbox alerts on stale cards', async () => {
    const deps = makeDeps();
    const cards = await deps.store.listRateCards();
    const stale = cards.map((c) =>
      c.sku === 'rt_enhanced' && c.unit === 'hour' ? { ...c, unitCostUsd: 0.4 } : c
    );
    for (const c of stale) await deps.store.updateRateCard(c);

    const app = createApp(deps);
    const res = await app.request('/admin/pricing-monitor/run', json({}, 'tok-admin'));
    expect(res.status).toBe(200);
    const body = (await res.json()) as { newAlerts: { sku: string }[]; pendingTotal: number };
    expect(body.newAlerts.some((a) => a.sku === 'rt_enhanced')).toBe(true);
    expect(body.pendingTotal).toBeGreaterThanOrEqual(1);
  });
});

describe('/me/account + billing portal', () => {
  it('returns account summary for authenticated users', async () => {
    const res = await createApp(makeDeps()).request('/me/account', auth('tok-pro'));
    expect(res.status).toBe(200);
    const body = (await res.json()) as {
      entitlement: { planSlug: string };
      paymentMethods: unknown[];
    };
    expect(body.entitlement.planSlug).toBe('pro');
    expect(body.paymentMethods.length).toBe(1);
  });

  it('creates a billing portal session', async () => {
    const res = await createApp(makeDeps()).request(
      '/billing/portal-session',
      json({ intent: 'overview' }, 'tok-pro')
    );
    expect(res.status).toBe(200);
    expect(((await res.json()) as { url: string }).url).toContain('portal.test');
  });

  it('syncs checkout from a Paddle transaction id', async () => {
    const res = await createApp(makeDeps()).request(
      '/billing/sync-checkout',
      json({ transactionId: 'txn_test_1' }, 'tok-pro')
    );
    expect(res.status).toBe(200);
    const account = await createApp(makeDeps()).request('/me/billing-status', auth('tok-pro'));
    const body = (await account.json()) as { active: boolean; planSlug: string };
    expect(body.active).toBe(true);
    expect(body.planSlug).toBe('pro');
  });
});

describe('admin finance', () => {
  it('lists seeded transactions for dev pro user', async () => {
    const res = await createApp(makeDeps()).request('/admin/transactions', auth('tok-admin'));
    expect(res.status).toBe(200);
    const body = (await res.json()) as { transactions: { userId: string | null }[] };
    expect(body.transactions.some((t) => t.userId === 'pro_user')).toBe(true);
  });

  it('returns revenue report for a date range', async () => {
    const from = NOW - 90 * 86_400_000;
    const res = await createApp(makeDeps()).request(
      `/admin/revenue?from=${from}&to=${NOW + 60_000}`,
      auth('tok-admin')
    );
    expect(res.status).toBe(200);
    const body = (await res.json()) as { summary: { grossRevenueUsd: number } };
    expect(body.summary.grossRevenueUsd).toBeGreaterThan(0);
  });
});
