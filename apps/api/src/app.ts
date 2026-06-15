import { randomUUID } from 'node:crypto';
import {
  VENDOR_PRICING_REFERENCE,
  buildPlanStudioSuggestions,
  canConsumeAiCredits,
  canStartLiveSession,
  checkFeature,
  creditsForLlmUsage,
  detectDrift,
  llmCostUsd,
  lookupVendorReference,
} from '@lumen/billing-core';
import type { PlanRevision, ProviderRateCard, UsageEvent } from '@lumen/shared-contracts';
import {
  CreatePlanRevisionRequest,
  TrialClaimRequest,
  UpdateGlobalConfigRequest,
  UpdatePlanRevisionRequest,
  UpdateUserStatusRequest,
  UsageIngestRequest,
  UserConfigOverrideRequest,
} from '@lumen/shared-contracts';
import { Hono } from 'hono';
import { cors } from 'hono/cors';
import { z } from 'zod';
import { type AuthVerifier, type AuthedUser, bearerFromHeader } from './auth/verifier.js';
import { type PaddleEvent, mapPaddleEvent, verifyPaddleSignature } from './billing/paddle.js';
import { type SignerKeys, signPayload } from './crypto/signing.js';
import type { ControlPlaneStore } from './db/port.js';
import type { ApiEnv } from './env.js';
import type { BatchTranscriber } from './providers/batch.js';
import type { LlmGateway, LlmMessage } from './providers/llm.js';
import type { SpeechmaticsTokenMinter } from './providers/speechmatics.js';
import {
  PlanRevisionUpdateError,
  createPlanRevisionFromBase,
  updatePlanRevision,
} from './services/admin-plans.js';
import { recordAudit } from './services/audit.js';
import { buildEffectiveConfig } from './services/config.js';
import { buildEntitlement } from './services/entitlements.js';
import { buildPricingMonitorReport, runPricingMonitor } from './services/pricing-monitor.js';
import { claimTrial } from './services/trial.js';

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
        unit: z.enum(['hour', 'mtok_in', 'mtok_out']),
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

const DEFAULT_CORS_ORIGINS = [
  'http://127.0.0.1:1440',
  'http://localhost:1440',
  'http://127.0.0.1:1450',
  'http://localhost:1450',
  'http://127.0.0.1:5173',
  'http://localhost:5173',
];

function corsOrigins(env: ApiEnv): string[] {
  return env.corsOrigins.length > 0 ? env.corsOrigins : DEFAULT_CORS_ORIGINS;
}

/**
 * Build the Hono app. All dependencies are injected so the same app can run
 * against the in-memory store + fakes (tests) or Postgres + real vendors (prod).
 */
export function createApp(deps: AppDeps): Hono {
  const app = new Hono();
  const now = deps.now ?? Date.now;

  // Browser apps (admin dashboard, landing) call the API from a different origin in dev.
  app.use(
    '*',
    cors({
      origin: corsOrigins(deps.env),
      allowHeaders: ['Authorization', 'Content-Type'],
      allowMethods: ['GET', 'POST', 'PUT', 'PATCH', 'DELETE', 'OPTIONS'],
    })
  );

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
    const auth = await adminUser(c.req.header('authorization'), deps.verifier);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    return c.json({ plans: await deps.store.listPlanRevisions() });
  });

  app.get('/admin/rate-cards', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps.verifier);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    return c.json({ rateCards: await deps.store.listRateCards() });
  });

  app.post('/admin/drift-check', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps.verifier);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const body = DriftCheckRequest.safeParse(await safeJson(c));
    if (!body.success) return c.json({ error: 'bad_request' }, 400);
    const cards = await deps.store.listRateCards();
    const alerts = [];
    for (const obs of body.data.observations) {
      const card = cards.find(
        (x) => x.provider === obs.provider && x.sku === obs.sku && x.unit === obs.unit
      );
      if (!card) continue;
      const drift = detectDrift({ card, observedUnitCostUsd: obs.unitCostUsd });
      if (drift) alerts.push(drift);
    }
    return c.json({ alerts });
  });

  app.get('/admin/pricing-alerts', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps.verifier);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    return c.json({
      alerts: await deps.store.listPricingAlerts(),
      monitor: await deps.store.getPricingMonitorStatus(),
    });
  });

  app.post('/admin/pricing-monitor/run', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps.verifier);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const result = await runPricingMonitor(deps.store, now);
    return c.json(result);
  });

  app.get('/admin/pricing-monitor/report', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps.verifier);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const report = await buildPricingMonitorReport(deps.store);
    return c.json(report);
  });

  app.get('/admin/plan-studio', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps.verifier);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const targetRaw = c.req.query('targetMargin');
    const targetMargin = targetRaw ? Number.parseFloat(targetRaw) : 0.55;
    const [plans, rateCards] = await Promise.all([
      deps.store.listPlanRevisions(),
      deps.store.listRateCards(),
    ]);
    const marginTarget = Number.isFinite(targetMargin) ? targetMargin : 0.55;
    return c.json({
      targetMarginFraction: marginTarget,
      suggestions: buildPlanStudioSuggestions(plans, rateCards, marginTarget),
      vendorCatalogue: VENDOR_PRICING_REFERENCE,
    });
  });

  app.post('/admin/pricing-alerts/:id/approve', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps.verifier);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const id = c.req.param('id');
    const alert = await deps.store.getPricingAlert(id);
    if (!alert) return c.json({ error: 'not_found' }, 404);
    if (alert.status !== 'pending') return c.json({ error: 'already_resolved' }, 409);

    const cards = await deps.store.listRateCards();
    const card = cards.find(
      (x) => x.provider === alert.provider && x.sku === alert.sku && x.unit === alert.unit
    );
    if (card) {
      const vendorRef = lookupVendorReference(
        alert.provider,
        alert.sku,
        alert.unit,
        VENDOR_PRICING_REFERENCE
      );
      await deps.store.updateRateCard({
        ...card,
        unitCostUsd: alert.observedUnitCostUsd,
        source: vendorRef?.sourceUrl ?? vendorRef?.source ?? 'pricing-monitor',
        verifiedAt: now(),
      });
    }
    await deps.store.upsertPricingAlert({ ...alert, status: 'approved' });
    await recordAudit(deps.store, {
      actorUserId: typeof auth === 'object' ? auth.userId : null,
      action: 'pricing_alert.approve',
      target: id,
      detail: { observedUnitCostUsd: alert.observedUnitCostUsd },
    });
    return c.json({ ok: true });
  });

  app.post('/admin/pricing-alerts/:id/dismiss', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps.verifier);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const id = c.req.param('id');
    const alert = await deps.store.getPricingAlert(id);
    if (!alert) return c.json({ error: 'not_found' }, 404);
    if (alert.status !== 'pending') return c.json({ error: 'already_resolved' }, 409);
    await deps.store.upsertPricingAlert({ ...alert, status: 'dismissed' });
    await recordAudit(deps.store, {
      actorUserId: typeof auth === 'object' ? auth.userId : null,
      action: 'pricing_alert.dismiss',
      target: id,
    });
    return c.json({ ok: true });
  });

  app.get('/admin/overview', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps.verifier);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const [plans, subs, monitor, rateCards] = await Promise.all([
      deps.store.listPlanRevisions(),
      deps.store.listSubscriptions(),
      deps.store.getPricingMonitorStatus(),
      deps.store.listRateCards(),
    ]);
    const active = subs.filter((s) => s.status === 'active').length;
    const trialing = subs.filter((s) => s.status === 'trialing').length;
    return c.json({
      plans: { total: plans.length, public: plans.filter((p) => p.isPublic).length },
      subscribers: { total: subs.length, active, trialing },
      pricing: {
        pendingAlerts: monitor.pendingAlertCount,
        lastRunAt: monitor.lastRunAt,
        intervalMs: monitor.intervalMs,
      },
      rateCards: rateCards.length,
    });
  });

  app.get('/admin/users', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps.verifier);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const [subs, trials, plans] = await Promise.all([
      deps.store.listSubscriptions(),
      deps.store.listTrialGrants(),
      deps.store.listPlanRevisions(),
    ]);
    const planById = new Map(plans.map((p) => [p.id, p]));
    const userIds = new Set<string>();
    for (const s of subs) userIds.add(s.userId);
    for (const t of trials) userIds.add(t.userId);
    const users = await Promise.all(
      [...userIds].map(async (userId) => {
        const subscription = subs.find((s) => s.userId === userId) ?? null;
        const trial = trials.find((t) => t.userId === userId) ?? null;
        const usage = await deps.store.getUsageRollup(userId);
        const activeSessions = await deps.store.getActiveSessionCount(userId);
        const plan = subscription
          ? (planById.get(subscription.planRevisionId) ?? null)
          : trial
            ? ([...plans]
                .filter((p) => p.planSlug === 'trial')
                .sort((a, b) => b.version - a.version)[0] ?? null)
            : null;
        return { userId, subscription, trial, usage, activeSessions, plan };
      })
    );
    return c.json({ users });
  });

  app.get('/admin/config', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps.verifier);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const defaults = await deps.store.getGlobalConfigDefaults();
    return c.json({ defaults });
  });

  app.put('/admin/config', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps.verifier);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const body = UpdateGlobalConfigRequest.safeParse(await safeJson(c));
    if (!body.success) return c.json({ error: 'bad_request' }, 400);
    const current = await deps.store.getGlobalConfigDefaults();
    const next = { ...current, ...body.data };
    await deps.store.setGlobalConfigDefaults(next);
    await recordAudit(deps.store, {
      actorUserId: typeof auth === 'object' ? auth.userId : null,
      action: 'config.update_global',
      target: 'app_config',
      detail: next as Record<string, unknown>,
    });
    return c.json({ defaults: next });
  });

  app.delete('/admin/config', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps.verifier);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    await deps.store.setGlobalConfigDefaults({});
    await recordAudit(deps.store, {
      actorUserId: typeof auth === 'object' ? auth.userId : null,
      action: 'config.reset_global',
      target: 'app_config',
      detail: null,
    });
    return c.json({ defaults: {} });
  });

  app.post('/admin/plans/revisions', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps.verifier);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const body = CreatePlanRevisionRequest.safeParse(await safeJson(c));
    if (!body.success) return c.json({ error: 'bad_request' }, 400);
    try {
      const revision = await createPlanRevisionFromBase(deps.store, body.data);
      await recordAudit(deps.store, {
        actorUserId: typeof auth === 'object' ? auth.userId : null,
        action: 'plan.create_revision',
        target: revision.id,
        detail: { planSlug: revision.planSlug, version: revision.version },
      });
      return c.json({ revision }, 201);
    } catch {
      return c.json({ error: 'base_revision_not_found' }, 404);
    }
  });

  app.patch('/admin/plans/revisions/:id', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps.verifier);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const body = UpdatePlanRevisionRequest.safeParse(await safeJson(c));
    if (!body.success) return c.json({ error: 'bad_request' }, 400);
    try {
      const result = await updatePlanRevision(deps.store, c.req.param('id'), body.data);
      await recordAudit(deps.store, {
        actorUserId: typeof auth === 'object' ? auth.userId : null,
        action: 'plan.update_revision',
        target: result.revision.id,
        detail: {
          subscriberCount: result.subscriberCount,
          fields: Object.keys(body.data),
        },
      });
      return c.json(result);
    } catch (err) {
      if (err instanceof PlanRevisionUpdateError) {
        const status = err.code === 'not_found' ? 404 : 409;
        return c.json({ error: err.code, message: err.message }, status);
      }
      throw err;
    }
  });

  app.delete('/admin/plans/revisions/:id', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps.verifier);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const id = c.req.param('id');
    const result = await deps.store.deletePlanRevision(id);
    if (!result.deleted) {
      const status = result.reason === 'not_found' ? 404 : 409;
      return c.json({ error: result.reason ?? 'delete_failed' }, status);
    }
    await recordAudit(deps.store, {
      actorUserId: typeof auth === 'object' ? auth.userId : null,
      action: 'plan.delete_revision',
      target: id,
      detail: null,
    });
    return c.json({ ok: true });
  });

  app.delete('/admin/rate-cards/:id', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps.verifier);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const id = c.req.param('id');
    const deleted = await deps.store.deleteRateCard(id);
    if (!deleted) return c.json({ error: 'not_found' }, 404);
    await recordAudit(deps.store, {
      actorUserId: typeof auth === 'object' ? auth.userId : null,
      action: 'rate_card.delete',
      target: id,
      detail: null,
    });
    return c.json({ ok: true });
  });

  app.delete('/admin/pricing-alerts/:id', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps.verifier);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const id = c.req.param('id');
    const deleted = await deps.store.deletePricingAlert(id);
    if (!deleted) return c.json({ error: 'not_found' }, 404);
    await recordAudit(deps.store, {
      actorUserId: typeof auth === 'object' ? auth.userId : null,
      action: 'pricing_alert.delete',
      target: id,
      detail: null,
    });
    return c.json({ ok: true });
  });

  app.patch('/admin/users/:id/status', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps.verifier);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const userId = c.req.param('id');
    const body = UpdateUserStatusRequest.safeParse(await safeJson(c));
    if (!body.success) return c.json({ error: 'bad_request' }, 400);
    await deps.store.setAppUserStatus(userId, body.data.status);
    await recordAudit(deps.store, {
      actorUserId: typeof auth === 'object' ? auth.userId : null,
      action: 'user.set_status',
      target: userId,
      detail: { status: body.data.status },
    });
    return c.json({ ok: true });
  });

  app.put('/admin/users/:id/config-override', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps.verifier);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const userId = c.req.param('id');
    const body = UserConfigOverrideRequest.safeParse(await safeJson(c));
    if (!body.success) return c.json({ error: 'bad_request' }, 400);
    await deps.store.setUserConfigOverride(userId, body.data);
    await recordAudit(deps.store, {
      actorUserId: typeof auth === 'object' ? auth.userId : null,
      action: 'user.config_override',
      target: userId,
      detail: body.data as Record<string, unknown>,
    });
    return c.json({ ok: true, override: body.data });
  });

  app.get('/admin/audit', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps.verifier);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const limit = Number.parseInt(c.req.query('limit') ?? '100', 10);
    return c.json({ entries: await deps.store.listAuditLog(Number.isFinite(limit) ? limit : 100) });
  });

  app.get('/plans', async (c) => {
    const plans = await deps.store.listPlanRevisions();
    return c.json({ plans: plans.filter((p) => p.isPublic) });
  });

  app.get('/billing/checkout-config', async (c) => {
    const plans = latestPublicRevisionPerSlug(
      (await deps.store.listPlanRevisions()).filter((p) => p.planSlug !== 'trial')
    );
    return c.json({
      paddleClientToken: deps.env.paddleClientToken,
      paddleEnvironment: deps.env.paddleEnvironment,
      prices: plans.map((p) => ({
        planSlug: p.planSlug,
        revisionId: p.id,
        paddlePriceId: resolvePaddlePriceId(p, deps.env),
      })),
    });
  });

  app.post('/trial/claim', async (c) => {
    const user = await authed(c.req.header('authorization'), deps.verifier);
    if (!user) return c.json({ error: 'unauthorized' }, 401);
    const body = TrialClaimRequest.safeParse(await safeJson(c));
    if (!body.success) return c.json({ error: 'bad_request' }, 400);
    const result = await claimTrial(deps.store, user.userId, body.data, now());
    if (!result.ok) return c.json({ error: result.reason }, 409);
    return c.json(result);
  });

  return app;
}

function resolvePaddlePriceId(
  revision: { id: string; paddlePriceId?: string | null },
  env: ApiEnv
): string | null {
  return revision.paddlePriceId ?? env.paddlePriceByRevision[revision.id] ?? null;
}

function latestPublicRevisionPerSlug(revisions: readonly PlanRevision[]): PlanRevision[] {
  const bySlug = new Map<string, PlanRevision>();
  for (const r of revisions) {
    if (!r.isPublic) continue;
    const current = bySlug.get(r.planSlug);
    if (!current || r.version > current.version) bySlug.set(r.planSlug, r);
  }
  return [...bySlug.values()];
}

async function authed(header: string | null | undefined, verifier: AuthVerifier) {
  const token = bearerFromHeader(header);
  if (!token) return null;
  return verifier.verify(token);
}

type AdminAuthResult = AuthedUser | 'unauthorized' | 'forbidden';

async function adminUser(
  header: string | null | undefined,
  verifier: AuthVerifier
): Promise<AdminAuthResult> {
  const user = await authed(header, verifier);
  if (!user) return 'unauthorized';
  if (!user.isAdmin) return 'forbidden';
  return user;
}

function adminDenied(
  c: { json: (body: unknown, status: number) => Response },
  auth: AdminAuthResult
) {
  if (auth === 'unauthorized') return c.json({ error: 'unauthorized' }, 401);
  if (auth === 'forbidden') return c.json({ error: 'forbidden' }, 403);
  return null;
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
