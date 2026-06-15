import { createHmac } from 'node:crypto';
import type { Subscription, UsageEvent } from '@lumen/shared-contracts';
import { SignedConfig, SignedEntitlement } from '@lumen/shared-contracts';
import { describe, expect, it } from 'vitest';
import { type AppDeps, createApp } from './app.js';
import { StaticAuthVerifier } from './auth/verifier.js';
import { generateSignerKeys, verifyPayload } from './crypto/signing.js';
import { InMemoryStore } from './db/memory.js';
import type { ApiEnv } from './env.js';
import { FakeBatchTranscriber } from './providers/batch.js';
import { FakeLlmGateway } from './providers/llm.js';
import { FakeSpeechmaticsMinter } from './providers/speechmatics.js';

const NOW = 1_700_000_000_000;
const PADDLE_SECRET = 'whsec_test';

function env(): ApiEnv {
  return {
    port: 0,
    databaseUrl: null,
    signingPrivateKeyPem: null,
    signingKeyId: 'test',
    snapshotTtlMs: 7 * 86_400_000,
    speechmaticsApiKey: null,
    assemblyAiApiKey: null,
    paddleWebhookSecret: PADDLE_SECRET,
    paddleClientToken: null,
    paddleEnvironment: 'sandbox',
    paddlePriceByRevision: {},
    supabaseJwksUrl: null,
    supabaseJwtIssuer: null,
    corsOrigins: ['http://127.0.0.1:1440'],
  };
}

function proSubscription(userId: string): Subscription {
  return {
    id: `sub_${userId}`,
    userId,
    orgId: null,
    paddleSubscriptionId: 'pad_1',
    status: 'active',
    planRevisionId: 'rev_pro_1',
    currentPeriodEnd: NOW + 30 * 86_400_000,
    createdAt: NOW,
    canceledAt: null,
  };
}

function makeDeps(): AppDeps {
  const store = new InMemoryStore();
  const signer = generateSignerKeys();
  const verifier = new StaticAuthVerifier(
    new Map([
      ['tok-pro', { userId: 'pro_user', isAdmin: false }],
      ['tok-free', { userId: 'free_user', isAdmin: false }],
      ['tok-admin', { userId: 'admin_user', isAdmin: true }],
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
    now: () => NOW,
  };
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

  it('returns a locked zero-quota snapshot for a user with no plan', async () => {
    const res = await createApp(makeDeps()).request('/me/entitlements', auth('tok-free'));
    const env = SignedEntitlement.parse(await res.json());
    expect(env.payload.planSlug).toBe('none');
    expect(env.payload.minutesRemaining).toBe(0);
    expect(env.payload.features.aiAssistant).toBe(false);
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
});

describe('/session/batch-token', () => {
  it('mints a batch token for an entitled user', async () => {
    const res = await createApp(makeDeps()).request('/session/batch-token', json({}, 'tok-pro'));
    expect(res.status).toBe(200);
    const body = (await res.json()) as { token: string; region: string };
    expect(body.token).toContain('fake-batch-token');
    expect(body.region).toBeTruthy();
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
});

describe('/chat + /recap proxy', () => {
  it('gates chat behind the aiAssistant feature (free user -> 402)', async () => {
    const res = await createApp(makeDeps()).request(
      '/chat',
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
});

describe('/usage/ingest', () => {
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
    const body = await res.json();
    expect(body.plans.total).toBeGreaterThan(0);
    expect(body.subscribers.active).toBe(1);
  });

  it('returns admin users with usage', async () => {
    const res = await createApp(makeDeps()).request('/admin/users', auth('tok-admin'));
    expect(res.status).toBe(200);
    const body = await res.json();
    expect(body.users.some((u: { userId: string }) => u.userId === 'pro_user')).toBe(true);
  });

  it('returns global config defaults', async () => {
    const res = await createApp(makeDeps()).request('/admin/config', auth('tok-admin'));
    expect(res.status).toBe(200);
    const body = await res.json();
    expect(body.defaults).toBeDefined();
  });

  it('updates global config', async () => {
    const app = createApp(makeDeps());
    const res = await app.request(
      '/admin/config',
      json({ recapModel: 'gpt-5-nano' }, 'tok-admin', 'PUT')
    );
    expect(res.status).toBe(200);
    const body = await res.json();
    expect(body.defaults.recapModel).toBe('gpt-5-nano');
  });

  it('lists public plans without auth', async () => {
    const res = await createApp(makeDeps()).request('/plans');
    expect(res.status).toBe(200);
    const body = await res.json();
    expect(body.plans.every((p: { isPublic: boolean }) => p.isPublic)).toBe(true);
  });

  it('creates a plan revision fork', async () => {
    const app = createApp(makeDeps());
    const res = await app.request(
      '/admin/plans/revisions',
      json({ baseRevisionId: 'rev_pro_1', priceUsd: 31 }, 'tok-admin')
    );
    expect(res.status).toBe(201);
    const body = await res.json();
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
