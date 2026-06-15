import { randomUUID } from 'node:crypto';
import {
  canConsumeAiCredits,
  canStartLiveSession,
  checkFeature,
  creditsForLlmUsage,
  detectDrift,
  llmCostUsd,
} from '@lumen/billing-core';
import type { ProviderRateCard, UsageEvent } from '@lumen/shared-contracts';
import { UsageIngestRequest } from '@lumen/shared-contracts';
import { Hono } from 'hono';
import { z } from 'zod';
import { type AuthVerifier, bearerFromHeader } from './auth/verifier.js';
import { type PaddleEvent, mapPaddleEvent, verifyPaddleSignature } from './billing/paddle.js';
import { type SignerKeys, signPayload } from './crypto/signing.js';
import type { ControlPlaneStore } from './db/port.js';
import type { ApiEnv } from './env.js';
import type { BatchTranscriber } from './providers/batch.js';
import type { LlmGateway, LlmMessage } from './providers/llm.js';
import type { SpeechmaticsTokenMinter } from './providers/speechmatics.js';
import { buildEffectiveConfig } from './services/config.js';
import { buildEntitlement } from './services/entitlements.js';

export interface AppDeps {
  env: ApiEnv;
  store: ControlPlaneStore;
  verifier: AuthVerifier;
  signer: SignerKeys;
  speechmatics: SpeechmaticsTokenMinter;
  llm: LlmGateway;
  batch: BatchTranscriber;
  /** Injectable clock for deterministic tests. */
  now?: () => number;
}

const SESSION_TOKEN_TTL_SECONDS = 60;
const BATCH_TOKEN_TTL_SECONDS = 900;
const RECAP_MAX_TOKENS = 16_384;
const CHAT_MAX_TOKENS = 1_024;

const AiProxyRequest = z.object({
  meetingId: z.string().min(1),
  messages: z
    .array(
      z.object({
        role: z.enum(['system', 'user', 'assistant']),
        content: z.string(),
      })
    )
    .min(1),
});

const SessionTokenRequest = z.object({ sessionId: z.string().min(1) });
const SessionCloseRequest = z.object({ sessionId: z.string().min(1) });
const BatchRequest = z.object({
  meetingId: z.string().min(1),
  durationSeconds: z.number().int().nonnegative(),
  language: z.string().min(1),
});
const DriftCheckRequest = z.object({
  observations: z
    .array(
      z.object({
        provider: z.enum(['speechmatics', 'assemblyai']),
        sku: z.string(),
        unitCostUsd: z.number(),
      })
    )
    .min(1),
});

function llmRates(
  cards: readonly ProviderRateCard[],
  model: string
): { inRate: number; outRate: number } {
  const sku = `llm:${model}`;
  const inRate = cards.find(
    (c) => c.provider === 'assemblyai' && c.sku === sku && c.unit === 'mtok_in'
  );
  const outRate = cards.find(
    (c) => c.provider === 'assemblyai' && c.sku === sku && c.unit === 'mtok_out'
  );
  return { inRate: inRate?.unitCostUsd ?? 0, outRate: outRate?.unitCostUsd ?? 0 };
}

/**
 * Build the Hono app. All dependencies are injected so the same app can run
 * against the in-memory store + fakes (tests) or Postgres + real vendors (prod).
 */
export function createApp(deps: AppDeps): Hono {
  const app = new Hono();
  const now = deps.now ?? Date.now;

  app.get('/healthz', (c) => c.json({ ok: true }));

  // --- authenticated user routes ---------------------------------------
  app.get('/me/entitlements', async (c) => {
    const user = await authed(c.req.header('authorization'), deps.verifier);
    if (!user) return c.json({ error: 'unauthorized' }, 401);
    const payload = await buildEntitlement(deps.store, user.userId, now(), deps.env.snapshotTtlMs);
    return c.json({
      payload,
      signature: signPayload(payload, deps.signer.privateKey),
      alg: 'ed25519',
      keyId: deps.env.signingKeyId,
    });
  });

  app.get('/me/config', async (c) => {
    const user = await authed(c.req.header('authorization'), deps.verifier);
    if (!user) return c.json({ error: 'unauthorized' }, 401);
    const payload = await buildEffectiveConfig(deps.store, user.userId);
    return c.json({
      payload,
      signature: signPayload(payload, deps.signer.privateKey),
      alg: 'ed25519',
      keyId: deps.env.signingKeyId,
    });
  });

  // --- live session token mint -----------------------------------------
  app.post('/session/token', async (c) => {
    const user = await authed(c.req.header('authorization'), deps.verifier);
    if (!user) return c.json({ error: 'unauthorized' }, 401);
    const body = SessionTokenRequest.safeParse(await safeJson(c));
    if (!body.success) return c.json({ error: 'bad_request' }, 400);

    const entitlement = await buildEntitlement(
      deps.store,
      user.userId,
      now(),
      deps.env.snapshotTtlMs
    );
    const active = await deps.store.getActiveSessionCount(user.userId);
    const decision = canStartLiveSession(entitlement, active, now());
    if (!decision.allow) {
      const code = decision.reason === 'concurrency_limit' ? 429 : 402;
      return c.json({ error: 'blocked', reason: decision.reason }, code);
    }

    const config = await buildEffectiveConfig(deps.store, user.userId);
    const token = await deps.speechmatics.mintRealtimeToken({
      region: config.region.value,
      ttlSeconds: SESSION_TOKEN_TTL_SECONDS,
    });
    await deps.store.openSession(user.userId, body.data.sessionId);
    return c.json({
      sessionId: body.data.sessionId,
      token: token.token,
      wssUrl: token.wssUrl,
      expiresAtMs: token.expiresAtMs,
      region: config.region.value,
      minutesRemaining: entitlement.minutesRemaining,
      warn: decision.level === 'warn',
    });
  });

  app.post('/session/close', async (c) => {
    const user = await authed(c.req.header('authorization'), deps.verifier);
    if (!user) return c.json({ error: 'unauthorized' }, 401);
    const body = SessionCloseRequest.safeParse(await safeJson(c));
    if (!body.success) return c.json({ error: 'bad_request' }, 400);
    await deps.store.closeSession(user.userId, body.data.sessionId);
    return c.json({ ok: true });
  });

  app.post('/session/batch-token', async (c) => {
    const user = await authed(c.req.header('authorization'), deps.verifier);
    if (!user) return c.json({ error: 'unauthorized' }, 401);
    const entitlement = await buildEntitlement(
      deps.store,
      user.userId,
      now(),
      deps.env.snapshotTtlMs
    );
    const feature = checkFeature(entitlement, 'batchReprocess');
    if (!feature.allow) return c.json({ error: 'blocked', reason: feature.reason }, 402);
    if (entitlement.minutesRemaining <= 0)
      return c.json({ error: 'blocked', reason: 'minutes_exhausted' }, 402);
    const token = await deps.speechmatics.mintBatchToken({ ttlSeconds: BATCH_TOKEN_TTL_SECONDS });
    const config = await buildEffectiveConfig(deps.store, user.userId);
    return c.json({
      token: token.token,
      expiresAtMs: token.expiresAtMs,
      region: config.region.value,
    });
  });

  // --- recap + chat proxy (credit-metered) ------------------------------
  app.post('/recap', (c) => proxyAi(c, deps, now, 'recap'));
  app.post('/chat', (c) => proxyAi(c, deps, now, 'chat'));

  // --- batch re-transcription gate -------------------------------------
  app.post('/transcribe/batch', async (c) => {
    const user = await authed(c.req.header('authorization'), deps.verifier);
    if (!user) return c.json({ error: 'unauthorized' }, 401);
    const body = BatchRequest.safeParse(await safeJson(c));
    if (!body.success) return c.json({ error: 'bad_request' }, 400);

    const entitlement = await buildEntitlement(
      deps.store,
      user.userId,
      now(),
      deps.env.snapshotTtlMs
    );
    const feature = checkFeature(entitlement, 'batchReprocess');
    if (!feature.allow) return c.json({ error: 'blocked', reason: feature.reason }, 402);
    if (entitlement.minutesRemaining <= 0)
      return c.json({ error: 'blocked', reason: 'minutes_exhausted' }, 402);

    const config = await buildEffectiveConfig(deps.store, user.userId);
    const job = await deps.batch.submit({
      meetingId: body.data.meetingId,
      durationSeconds: body.data.durationSeconds,
      accuracy: config.batchAccuracy.value,
      language: body.data.language,
    });
    return c.json(job);
  });

  // --- usage ingest (idempotent) ----------------------------------------
  app.post('/usage/ingest', async (c) => {
    const user = await authed(c.req.header('authorization'), deps.verifier);
    if (!user) return c.json({ error: 'unauthorized' }, 401);
    const parsed = UsageIngestRequest.safeParse(await safeJson(c));
    if (!parsed.success) return c.json({ error: 'bad_request' }, 400);
    // Reject events that claim to belong to another user.
    const events = parsed.data.events.filter((e) => e.userId === user.userId);
    const result = await deps.store.recordUsageEvents(user.userId, events);
    return c.json(result);
  });

  // --- Paddle webhook (signature-verified, idempotent) ------------------
  app.post('/billing/webhook', async (c) => {
    const secret = deps.env.paddleWebhookSecret;
    if (!secret) return c.json({ error: 'not_configured' }, 503);
    const raw = await c.req.text();
    const ok = verifyPaddleSignature({
      rawBody: raw,
      signatureHeader: c.req.header('paddle-signature'),
      secret,
      nowMs: now(),
    });
    if (!ok) return c.json({ error: 'bad_signature' }, 400);

    let event: PaddleEvent;
    try {
      event = JSON.parse(raw) as PaddleEvent;
    } catch {
      return c.json({ error: 'bad_json' }, 400);
    }
    if (await deps.store.hasProcessedWebhook(event.event_id))
      return c.json({ ok: true, duplicate: true });

    const sub = mapPaddleEvent(event, now());
    if (sub) await deps.store.upsertSubscription(sub);
    await deps.store.markWebhookProcessed(event.event_id);
    return c.json({ ok: true });
  });

  // --- admin (separate auth claim) --------------------------------------
  app.get('/admin/plans', async (c) => {
    const user = await authed(c.req.header('authorization'), deps.verifier);
    if (!user?.isAdmin) return c.json({ error: 'forbidden' }, 403);
    return c.json({ plans: await deps.store.listPlanRevisions() });
  });

  app.get('/admin/rate-cards', async (c) => {
    const user = await authed(c.req.header('authorization'), deps.verifier);
    if (!user?.isAdmin) return c.json({ error: 'forbidden' }, 403);
    return c.json({ rateCards: await deps.store.listRateCards() });
  });

  app.post('/admin/drift-check', async (c) => {
    const user = await authed(c.req.header('authorization'), deps.verifier);
    if (!user?.isAdmin) return c.json({ error: 'forbidden' }, 403);
    const body = DriftCheckRequest.safeParse(await safeJson(c));
    if (!body.success) return c.json({ error: 'bad_request' }, 400);
    const cards = await deps.store.listRateCards();
    const alerts = [];
    for (const obs of body.data.observations) {
      const card = cards.find((x) => x.provider === obs.provider && x.sku === obs.sku);
      if (!card) continue;
      const drift = detectDrift({ card, observedUnitCostUsd: obs.unitCostUsd });
      if (drift) alerts.push(drift);
    }
    return c.json({ alerts });
  });

  return app;
}

async function authed(header: string | null | undefined, verifier: AuthVerifier) {
  const token = bearerFromHeader(header);
  if (!token) return null;
  return verifier.verify(token);
}

// biome-ignore lint/suspicious/noExplicitAny: Hono context type varies by route
async function safeJson(c: any): Promise<unknown> {
  try {
    return await c.req.json();
  } catch {
    return null;
  }
}

// biome-ignore lint/suspicious/noExplicitAny: Hono context type varies by route
async function proxyAi(c: any, deps: AppDeps, now: () => number, kind: 'recap' | 'chat') {
  const user = await authed(c.req.header('authorization'), deps.verifier);
  if (!user) return c.json({ error: 'unauthorized' }, 401);
  const body = AiProxyRequest.safeParse(await safeJson(c));
  if (!body.success) return c.json({ error: 'bad_request' }, 400);

  const entitlement = await buildEntitlement(
    deps.store,
    user.userId,
    now(),
    deps.env.snapshotTtlMs
  );
  if (kind === 'chat') {
    const gate = checkFeature(entitlement, 'aiAssistant');
    if (!gate.allow) return c.json({ error: 'blocked', reason: gate.reason }, 402);
  }

  const config = await buildEffectiveConfig(deps.store, user.userId);
  const cards = await deps.store.listRateCards();
  const model = kind === 'recap' ? config.recapModel : config.chatModel;
  const { inRate, outRate } = llmRates(cards, model);

  // Pre-check on an estimate so a tenant at zero credits is blocked up front.
  const inChars = (body.data.messages as LlmMessage[]).reduce((n, m) => n + m.content.length, 0);
  const estCredits = creditsForLlmUsage(Math.ceil(inChars / 4), 256, inRate, outRate);
  const pre = canConsumeAiCredits(entitlement, Math.max(1, estCredits), now());
  if (!pre.allow) return c.json({ error: 'blocked', reason: pre.reason }, 402);

  const result = await deps.llm.chat({
    model,
    messages: body.data.messages as LlmMessage[],
    maxTokens: kind === 'recap' ? RECAP_MAX_TOKENS : CHAT_MAX_TOKENS,
    temperature: kind === 'recap' ? 0.25 : 0.3,
    responseFormat: kind === 'recap' ? { type: 'json_object' } : undefined,
  });

  const costUsd = llmCostUsd(result.inTokens, result.outTokens, inRate, outRate);
  const event: UsageEvent = {
    clientEventId: randomUUID(),
    userId: user.userId,
    kind: kind === 'recap' ? 'recap.complete' : 'chat.complete',
    meetingId: body.data.meetingId,
    inTokens: result.inTokens,
    outTokens: result.outTokens,
    estCostUsd: costUsd,
    createdAt: now(),
  };
  await deps.store.recordUsageEvents(user.userId, [event]);

  return c.json({
    content: result.content,
    usage: { inTokens: result.inTokens, outTokens: result.outTokens },
  });
}
