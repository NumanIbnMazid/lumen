import { randomUUID } from 'node:crypto';
import {
  AI_CREDIT_USD,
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
  AdminRevenueReportQuery,
  AdminUsageAdjustmentRequest,
  CreatePlanRevisionRequest,
  PortalSessionRequest,
  SyncCheckoutRequest,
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
import { type PaddleBillingApi, createPaddleBillingApi } from './billing/paddle-api.js';
import { type PaddleEvent, mapPaddleEvent, verifyPaddleSignature } from './billing/paddle.js';
import { mapPaddleTransactionEvent } from './billing/transaction-map.js';
import { type SignerKeys, signPayload } from './crypto/signing.js';
import type { ControlPlaneStore } from './db/port.js';
import { isPersistableUserId } from './db/user-id.js';
import type { ApiEnv } from './env.js';
import type { BatchTranscriber } from './providers/batch.js';
import type { LlmChatRequest, LlmGateway, LlmMessage } from './providers/llm.js';
import type { SpeechmaticsTokenMinter } from './providers/speechmatics.js';
import { buildAccountSummary, createBillingPortalUrl } from './services/account.js';
import {
  PlanRevisionUpdateError,
  createPlanRevisionFromBase,
  updatePlanRevision,
} from './services/admin-plans.js';
import { ensureAppUser } from './services/app-user.js';
import { recordAudit } from './services/audit.js';
import { isBillableEntitlement, syncCheckoutTransaction } from './services/billing-sync.js';
import { buildEffectiveConfig } from './services/config.js';
import { buildEntitlement } from './services/entitlements.js';
import { buildAdminRevenueReport } from './services/finance-admin.js';
import { buildPricingMonitorReport, runPricingMonitor } from './services/pricing-monitor.js';
import { claimTrial } from './services/trial.js';
import { applyAdminUsageAdjustment, resolveEffectiveUsage } from './services/usage-adjustments.js';

export interface AppDeps {
  env: ApiEnv;
  store: ControlPlaneStore;
  verifier: AuthVerifier;
  signer: SignerKeys;
  speechmatics: SpeechmaticsTokenMinter;
  llm: LlmGateway;
  batch: BatchTranscriber;
  paddleBilling?: PaddleBillingApi;
  /** Injectable clock for deterministic tests. */
  now?: () => number;
}

const SESSION_TOKEN_TTL_SECONDS = 60;
const BATCH_TOKEN_TTL_SECONDS = 900;
const RECAP_MAX_TOKENS = 16_384;
const CHAT_MAX_TOKENS = 1_024;

const SPEECHMATICS_UNCONFIGURED_BODY = {
  error: 'speechmatics_unconfigured',
  message:
    'LUMEN_SPEECHMATICS_API_KEY is not set on this API host. Batch and live STT cannot run until the operator configures it.',
} as const;

const ASSEMBLYAI_UNCONFIGURED_BODY = {
  error: 'assemblyai_unconfigured',
  message:
    'LUMEN_ASSEMBLYAI_API_KEY is not set on this API host. Recap and chat cannot run until the operator configures it.',
} as const;

/** Block token mint when the operator has not configured Speechmatics (except Vitest). */
function speechmaticsUnconfiguredResponse(
  c: { json: (body: unknown, status: number) => Response },
  env: ApiEnv
): Response | null {
  if (env.speechmaticsApiKey) return null;
  if (process.env.VITEST === 'true') return null;
  return c.json(SPEECHMATICS_UNCONFIGURED_BODY, 503);
}

/** Block fake LLM completions when the operator has not configured AssemblyAI (except Vitest). */
function assemblyAiUnconfiguredResponse(
  c: { json: (body: unknown, status: number) => Response },
  env: ApiEnv
): Response | null {
  if (env.assemblyAiApiKey) return null;
  if (process.env.VITEST === 'true') return null;
  return c.json(ASSEMBLYAI_UNCONFIGURED_BODY, 503);
}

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
  /** Explicit high-accuracy re-transcribe (Pro+). First-time post-meeting batch omits this. */
  reprocess: z.boolean().optional().default(false),
});
const BatchMultipartFields = BatchRequest.extend({
  fallbackLanguage: z.string().min(1).optional(),
  audio: z.instanceof(Uint8Array).optional(),
});
const BatchTokenRequest = z.object({
  reprocess: z.boolean().optional().default(false),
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
  const paddleBilling =
    deps.paddleBilling ??
    createPaddleBillingApi({
      apiKey: deps.env.paddleApiKey,
      environment: deps.env.paddleEnvironment,
    });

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
    const user = await authed(c.req.header('authorization'), deps);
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
    const user = await authed(c.req.header('authorization'), deps);
    if (!user) return c.json({ error: 'unauthorized' }, 401);
    const payload = await buildEffectiveConfig(deps.store, user.userId);
    return c.json({
      payload,
      signature: signPayload(payload, deps.signer.privateKey),
      alg: 'ed25519',
      keyId: deps.env.signingKeyId,
    });
  });

  app.get('/me/account', async (c) => {
    const user = await authed(c.req.header('authorization'), deps);
    if (!user) return c.json({ error: 'unauthorized' }, 401);
    const summary = await buildAccountSummary({
      store: deps.store,
      userId: user.userId,
      nowMs: now(),
      env: deps.env,
      paddle: paddleBilling,
    });
    return c.json(summary);
  });

  app.get('/me/billing-status', async (c) => {
    const user = await authed(c.req.header('authorization'), deps);
    if (!user) return c.json({ error: 'unauthorized' }, 401);
    const entitlement = await buildEntitlement(
      deps.store,
      user.userId,
      now(),
      deps.env.snapshotTtlMs
    );
    const subscription = await deps.store.getSubscriptionByUser(user.userId);
    return c.json({
      active: isBillableEntitlement(entitlement.planSlug, entitlement.status),
      planSlug: entitlement.planSlug,
      status: entitlement.status,
      hasSubscription: subscription !== null,
    });
  });

  app.post('/billing/sync-checkout', async (c) => {
    const user = await authed(c.req.header('authorization'), deps);
    if (!user) return c.json({ error: 'unauthorized' }, 401);
    const body = SyncCheckoutRequest.safeParse(await safeJson(c));
    if (!body.success) return c.json({ error: 'bad_request' }, 400);
    const result = await syncCheckoutTransaction({
      store: deps.store,
      userId: user.userId,
      transactionId: body.data.transactionId,
      nowMs: now(),
      env: deps.env,
      paddle: paddleBilling,
    });
    if (!result.ok) {
      const code =
        result.reason === 'forbidden'
          ? 403
          : result.reason === 'paddle_api_not_configured'
            ? 503
            : 409;
      return c.json({ error: result.reason }, code);
    }
    return c.json({ ok: true, subscription: result.subscription });
  });

  app.post('/billing/portal-session', async (c) => {
    const user = await authed(c.req.header('authorization'), deps);
    if (!user) return c.json({ error: 'unauthorized' }, 401);
    const body = PortalSessionRequest.safeParse(await safeJson(c));
    if (!body.success) return c.json({ error: 'bad_request' }, 400);
    try {
      const url = await createBillingPortalUrl({
        store: deps.store,
        userId: user.userId,
        intent: body.data.intent,
        paddle: paddleBilling,
      });
      return c.json({ url, intent: body.data.intent });
    } catch (err) {
      const code = err instanceof Error ? err.message : 'portal_unavailable';
      if (code === 'no_subscription') return c.json({ error: code }, 404);
      if (code === 'no_paddle_customer') return c.json({ error: code }, 409);
      return c.json({ error: 'portal_unavailable' }, 503);
    }
  });

  // --- live session token mint -----------------------------------------
  app.post('/session/token', async (c) => {
    const user = await authed(c.req.header('authorization'), deps);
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

    const reserved = await deps.store.tryOpenSession(
      user.userId,
      body.data.sessionId,
      entitlement.concurrencyLimit
    );
    if (!reserved) {
      return c.json({ error: 'blocked', reason: 'concurrency_limit' }, 429);
    }

    const speechmaticsBlocked = speechmaticsUnconfiguredResponse(c, deps.env);
    if (speechmaticsBlocked) {
      await deps.store.closeSession(user.userId, body.data.sessionId);
      return speechmaticsBlocked;
    }

    const config = await buildEffectiveConfig(deps.store, user.userId);
    let token: Awaited<ReturnType<AppDeps['speechmatics']['mintRealtimeToken']>>;
    try {
      token = await deps.speechmatics.mintRealtimeToken({
        region: config.region.value,
        ttlSeconds: SESSION_TOKEN_TTL_SECONDS,
      });
    } catch (err) {
      await deps.store.closeSession(user.userId, body.data.sessionId);
      throw err;
    }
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
    const user = await authed(c.req.header('authorization'), deps);
    if (!user) return c.json({ error: 'unauthorized' }, 401);
    const body = SessionCloseRequest.safeParse(await safeJson(c));
    if (!body.success) return c.json({ error: 'bad_request' }, 400);
    await deps.store.closeSession(user.userId, body.data.sessionId);
    return c.json({ ok: true });
  });

  app.post('/session/batch-token', async (c) => {
    const user = await authed(c.req.header('authorization'), deps);
    if (!user) return c.json({ error: 'unauthorized' }, 401);
    const body = BatchTokenRequest.safeParse(await safeJson(c));
    if (!body.success) return c.json({ error: 'bad_request' }, 400);
    const entitlement = await buildEntitlement(
      deps.store,
      user.userId,
      now(),
      deps.env.snapshotTtlMs
    );
    if (body.data.reprocess) {
      const feature = checkFeature(entitlement, 'batchReprocess');
      if (!feature.allow) return c.json({ error: 'blocked', reason: feature.reason }, 402);
    } else if (!isBillableEntitlement(entitlement.planSlug, entitlement.status)) {
      return c.json({ error: 'blocked', reason: 'subscription_inactive' }, 402);
    }
    if (entitlement.minutesRemaining <= 0)
      return c.json({ error: 'blocked', reason: 'minutes_exhausted' }, 402);

    const speechmaticsBlocked = speechmaticsUnconfiguredResponse(c, deps.env);
    if (speechmaticsBlocked) return speechmaticsBlocked;

    const config = await buildEffectiveConfig(deps.store, user.userId);
    const token = await deps.speechmatics.mintBatchToken({
      region: config.region.value,
      ttlSeconds: BATCH_TOKEN_TTL_SECONDS,
    });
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
    const user = await authed(c.req.header('authorization'), deps);
    if (!user) return c.json({ error: 'unauthorized' }, 401);
    const contentType = c.req.header('content-type') ?? '';
    const isMultipart = contentType.toLowerCase().includes('multipart/form-data');
    const body = isMultipart
      ? await parseBatchMultipart(c)
      : BatchMultipartFields.safeParse(await safeJson(c));
    if (!body.success) return c.json({ error: 'bad_request' }, 400);

    const entitlement = await buildEntitlement(
      deps.store,
      user.userId,
      now(),
      deps.env.snapshotTtlMs
    );
    if (body.data.reprocess) {
      const feature = checkFeature(entitlement, 'batchReprocess');
      if (!feature.allow) return c.json({ error: 'blocked', reason: feature.reason }, 402);
    } else if (!isBillableEntitlement(entitlement.planSlug, entitlement.status)) {
      return c.json({ error: 'blocked', reason: 'subscription_inactive' }, 402);
    }
    if (entitlement.minutesRemaining <= 0)
      return c.json({ error: 'blocked', reason: 'minutes_exhausted' }, 402);

    const config = await buildEffectiveConfig(deps.store, user.userId);
    if (isMultipart) {
      const speechmaticsBlocked = speechmaticsUnconfiguredResponse(c, deps.env);
      if (speechmaticsBlocked) return speechmaticsBlocked;
      if (!body.data.audio) return c.json({ error: 'bad_request', message: 'audio required' }, 400);
      const result = await deps.batch.transcribe({
        meetingId: body.data.meetingId,
        durationSeconds: body.data.durationSeconds,
        accuracy: config.batchAccuracy.value,
        language: body.data.language,
        fallbackLanguage: body.data.fallbackLanguage ?? 'en',
        region: config.region.value,
        audio: body.data.audio,
      });
      return c.json({
        ok: true,
        meetingId: body.data.meetingId,
        durationSeconds: body.data.durationSeconds,
        accuracy: config.batchAccuracy.value,
        language: body.data.language,
        jobId: result.jobId,
        transcript: result.transcript,
        mode: 'proxy',
      });
    }
    return c.json({
      ok: true,
      meetingId: body.data.meetingId,
      durationSeconds: body.data.durationSeconds,
      accuracy: config.batchAccuracy.value,
      language: body.data.language,
      mode: 'token_gate',
    });
  });

  // --- usage ingest (idempotent) ----------------------------------------
  app.post('/usage/ingest', async (c) => {
    const user = await authed(c.req.header('authorization'), deps);
    if (!user) return c.json({ error: 'unauthorized' }, 401);
    const parsed = UsageIngestRequest.safeParse(await safeJson(c));
    if (!parsed.success) return c.json({ error: 'bad_request' }, 400);
    // Authoritative user id comes from the JWT — never trust (or drop) client-supplied userId.
    const events = parsed.data.events.map((e) => ({ ...e, userId: user.userId }));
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
    const claimed = await deps.store.claimWebhook(event.event_id);
    if (!claimed) return c.json({ ok: true, duplicate: true });
    try {
      const sub = mapPaddleEvent(event, now());
      if (sub) await deps.store.upsertSubscription(sub);

      const plans = await deps.store.listPlanRevisions();
      const planById = new Map(plans.map((p) => [p.id, p]));
      const txn = mapPaddleTransactionEvent(event, now(), planById);
      if (txn) await deps.store.upsertBillingTransaction(txn);

      await deps.store.markWebhookProcessed(event.event_id);
    } catch (err) {
      await deps.store.releaseWebhookClaim(event.event_id);
      throw err;
    }
    return c.json({ ok: true });
  });

  // --- admin (separate auth claim) --------------------------------------
  app.get('/admin/plans', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    return c.json({ plans: await deps.store.listPlanRevisions() });
  });

  app.get('/admin/rate-cards', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    return c.json({ rateCards: await deps.store.listRateCards() });
  });

  app.post('/admin/drift-check', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps);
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
    const auth = await adminUser(c.req.header('authorization'), deps);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    return c.json({
      alerts: await deps.store.listPricingAlerts(),
      monitor: await deps.store.getPricingMonitorStatus(),
    });
  });

  app.post('/admin/pricing-monitor/run', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const result = await runPricingMonitor(deps.store, now);
    return c.json(result);
  });

  app.get('/admin/pricing-monitor/report', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const report = await buildPricingMonitorReport(deps.store);
    return c.json(report);
  });

  app.get('/admin/plan-studio', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps);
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
    const auth = await adminUser(c.req.header('authorization'), deps);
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
    const auth = await adminUser(c.req.header('authorization'), deps);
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
    const auth = await adminUser(c.req.header('authorization'), deps);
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
    const auth = await adminUser(c.req.header('authorization'), deps);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const [appUsers, subs, trials, plans] = await Promise.all([
      deps.store.listAppUsers(),
      deps.store.listSubscriptions(),
      deps.store.listTrialGrants(),
      deps.store.listPlanRevisions(),
    ]);
    const planById = new Map(plans.map((p) => [p.id, p]));
    const q = (c.req.query('q') ?? '').trim().toLowerCase();
    const limitRaw = Number.parseInt(c.req.query('limit') ?? '100', 10);
    const offsetRaw = Number.parseInt(c.req.query('offset') ?? '0', 10);
    const limit = Number.isFinite(limitRaw) ? Math.min(Math.max(limitRaw, 1), 500) : 100;
    const offset = Number.isFinite(offsetRaw) ? Math.max(offsetRaw, 0) : 0;
    const userIds = new Set<string>();
    const appUserById = new Map(appUsers.map((u) => [u.id, u]));
    for (const u of appUsers) userIds.add(u.id);
    for (const s of subs) userIds.add(s.userId);
    for (const t of trials) userIds.add(t.userId);
    const filteredUserIds = [...userIds]
      .filter((userId) => {
        if (!q) return true;
        const appUser = appUserById.get(userId);
        return (
          userId.toLowerCase().includes(q) ||
          appUser?.email.toLowerCase().includes(q) ||
          subs
            .find((s) => s.userId === userId)
            ?.status.toLowerCase()
            .includes(q)
        );
      })
      .sort((a, b) => {
        const aCreated = appUserById.get(a)?.createdAt ?? 0;
        const bCreated = appUserById.get(b)?.createdAt ?? 0;
        return bCreated - aCreated || a.localeCompare(b);
      });
    const pageUserIds = filteredUserIds.slice(offset, offset + limit);
    const users = await Promise.all(
      pageUserIds.map(async (userId) => {
        const appUser = appUserById.get(userId) ?? null;
        const subscription = subs.find((s) => s.userId === userId) ?? null;
        const trial = trials.find((t) => t.userId === userId) ?? null;
        const { effective: usage, adjustments: usageAdjustments } = await resolveEffectiveUsage(
          deps.store,
          userId
        );
        const activeSessions = await deps.store.getActiveSessionCount(userId);
        const plan = subscription
          ? (planById.get(subscription.planRevisionId) ?? null)
          : trial
            ? ([...plans]
                .filter((p) => p.planSlug === 'trial')
                .sort((a, b) => b.version - a.version)[0] ?? null)
            : null;
        return {
          userId,
          email: appUser?.email ?? null,
          status: appUser?.status ?? 'active',
          subscription,
          trial,
          usage,
          usageAdjustments,
          activeSessions,
          plan,
        };
      })
    );
    return c.json({ users, total: filteredUserIds.length, limit, offset });
  });

  app.get('/admin/config', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const defaults = await deps.store.getGlobalConfigDefaults();
    return c.json({ defaults });
  });

  app.put('/admin/config', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const body = UpdateGlobalConfigRequest.safeParse(await safeJson(c));
    if (!body.success) return c.json({ error: 'bad_request' }, 400);
    const current = await deps.store.getGlobalConfigDefaults();
    const next = Object.fromEntries(
      Object.entries({ ...current, ...body.data }).filter(([, value]) => value !== undefined)
    ) as Awaited<ReturnType<ControlPlaneStore['getGlobalConfigDefaults']>>;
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
    const auth = await adminUser(c.req.header('authorization'), deps);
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
    const auth = await adminUser(c.req.header('authorization'), deps);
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
    const auth = await adminUser(c.req.header('authorization'), deps);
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
    const auth = await adminUser(c.req.header('authorization'), deps);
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
    const auth = await adminUser(c.req.header('authorization'), deps);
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
    const auth = await adminUser(c.req.header('authorization'), deps);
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
    const auth = await adminUser(c.req.header('authorization'), deps);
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
    const auth = await adminUser(c.req.header('authorization'), deps);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const userId = c.req.param('id');
    const body = UserConfigOverrideRequest.safeParse(await safeJson(c));
    if (!body.success) return c.json({ error: 'bad_request' }, 400);
    const override = Object.fromEntries(
      Object.entries(body.data).filter(([, value]) => value !== undefined)
    ) as Parameters<ControlPlaneStore['setUserConfigOverride']>[1];
    await deps.store.setUserConfigOverride(userId, override);
    await recordAudit(deps.store, {
      actorUserId: typeof auth === 'object' ? auth.userId : null,
      action: 'user.config_override',
      target: userId,
      detail: override as Record<string, unknown>,
    });
    return c.json({ ok: true, override });
  });

  app.post('/admin/users/:id/usage-adjustment', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const userId = c.req.param('id');
    const body = AdminUsageAdjustmentRequest.safeParse(await safeJson(c));
    if (!body.success) return c.json({ error: 'bad_request' }, 400);
    const result = await applyAdminUsageAdjustment(
      deps.store,
      userId,
      body.data,
      typeof auth === 'object' ? auth.userId : null,
      now()
    );
    if (!result.ok) {
      if (result.status === 409) return c.json({ error: result.error }, 409);
      return c.json({ error: result.error }, 400);
    }
    await recordAudit(deps.store, {
      actorUserId: typeof auth === 'object' ? auth.userId : null,
      action: 'user.usage_adjustment',
      target: userId,
      detail: {
        direction: body.data.direction,
        minutes: body.data.minutes ?? 0,
        aiCredits: body.data.aiCredits ?? 0,
        adjustmentId: result.response.adjustment.id,
      },
    });
    return c.json(result.response);
  });

  app.get('/admin/transactions', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const fromMs = parseQueryEpoch(c.req.query('from'));
    const toMs = parseQueryEpoch(c.req.query('to'));
    const userId = c.req.query('userId')?.trim() || undefined;
    const limit = Number.parseInt(c.req.query('limit') ?? '500', 10);
    const transactions = await deps.store.listBillingTransactions({
      ...(fromMs !== null ? { fromMs } : {}),
      ...(toMs !== null ? { toMs } : {}),
      ...(userId ? { userId } : {}),
      limit: Number.isFinite(limit) ? Math.min(limit, 500) : 500,
    });
    return c.json({ transactions, total: transactions.length });
  });

  app.get('/admin/users/:id/transactions', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const userId = c.req.param('id');
    const fromMs = parseQueryEpoch(c.req.query('from'));
    const toMs = parseQueryEpoch(c.req.query('to'));
    const transactions = await deps.store.listBillingTransactions({
      userId,
      ...(fromMs !== null ? { fromMs } : {}),
      ...(toMs !== null ? { toMs } : {}),
      limit: 500,
    });
    return c.json({ transactions, total: transactions.length });
  });

  app.get('/admin/revenue', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const fromMs = parseQueryEpoch(c.req.query('from'));
    const toMs = parseQueryEpoch(c.req.query('to'));
    if (fromMs === null || toMs === null || toMs <= fromMs) {
      return c.json(
        { error: 'bad_request', message: 'from and to query params required (epoch ms)' },
        400
      );
    }
    const parsed = AdminRevenueReportQuery.safeParse({ from: fromMs, to: toMs });
    if (!parsed.success) return c.json({ error: 'bad_request' }, 400);
    const report = await buildAdminRevenueReport(deps.store, parsed.data.from, parsed.data.to);
    return c.json(report);
  });

  app.get('/admin/audit', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps);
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
      defaultCheckoutUrl: deps.env.checkoutDefaultUrl,
      prices: plans.map((p) => ({
        planSlug: p.planSlug,
        revisionId: p.id,
        paddlePriceId: resolvePaddlePriceId(p, deps.env),
      })),
    });
  });

  app.post('/trial/claim', async (c) => {
    const user = await authed(c.req.header('authorization'), deps);
    if (!user) return c.json({ error: 'unauthorized' }, 401);
    const body = TrialClaimRequest.safeParse(await safeJson(c));
    if (!body.success) return c.json({ error: 'bad_request' }, 400);
    const result = await claimTrial(deps.store, user.userId, body.data, now());
    if (!result.ok) return c.json({ error: result.reason }, 409);
    return c.json(result);
  });

  return app;
}

function parseQueryEpoch(raw: string | undefined): number | null {
  if (!raw?.trim()) return null;
  const n = Number.parseInt(raw, 10);
  return Number.isFinite(n) ? n : null;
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

async function authed(
  header: string | null | undefined,
  deps: Pick<AppDeps, 'verifier' | 'store'>
): Promise<AuthedUser | null> {
  const token = bearerFromHeader(header);
  if (!token) return null;
  const user = await deps.verifier.verify(token);
  if (!user) return null;
  await ensureAppUser(deps.store, user);
  if (isPersistableUserId(user.userId)) {
    const appUser = await deps.store.getAppUser(user.userId);
    if (appUser && appUser.status !== 'active') return null;
  }
  return user;
}

type AdminAuthResult = AuthedUser | 'unauthorized' | 'forbidden';

async function adminUser(
  header: string | null | undefined,
  deps: Pick<AppDeps, 'verifier' | 'store'>
): Promise<AdminAuthResult> {
  const user = await authed(header, deps);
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
async function parseBatchMultipart(c: any) {
  try {
    const form = await c.req.parseBody();
    const file = form.audio;
    const arrayBuffer =
      file && typeof file === 'object' && 'arrayBuffer' in file
        ? await (file as { arrayBuffer: () => Promise<ArrayBuffer> }).arrayBuffer()
        : null;
    const payload: Record<string, unknown> = {
      meetingId: String(form.meetingId ?? ''),
      durationSeconds: Number.parseInt(String(form.durationSeconds ?? '0'), 10),
      language: String(form.language ?? 'auto'),
      reprocess: String(form.reprocess ?? 'false') === 'true',
      ...(form.fallbackLanguage ? { fallbackLanguage: String(form.fallbackLanguage) } : {}),
      ...(arrayBuffer ? { audio: new Uint8Array(arrayBuffer) } : {}),
    };
    return BatchMultipartFields.safeParse(payload);
  } catch {
    return BatchMultipartFields.safeParse(null);
  }
}

// biome-ignore lint/suspicious/noExplicitAny: Hono context type varies by route
async function proxyAi(c: any, deps: AppDeps, now: () => number, kind: 'recap' | 'chat') {
  const user = await authed(c.req.header('authorization'), deps);
  if (!user) return c.json({ error: 'unauthorized' }, 401);
  const body = AiProxyRequest.safeParse(await safeJson(c));
  if (!body.success) return c.json({ error: 'bad_request' }, 400);

  const assemblyAiBlocked = assemblyAiUnconfiguredResponse(c, deps.env);
  if (assemblyAiBlocked) return assemblyAiBlocked;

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
  if (inRate === 0 && outRate === 0) {
    console.warn(
      `[lumen-api] no rate card for model ${model}; LLM usage will bill the minimum credit unit`
    );
  }

  // Pre-check on an estimate so a tenant at zero credits is blocked up front.
  const inChars = (body.data.messages as LlmMessage[]).reduce((n, m) => n + m.content.length, 0);
  const estCredits = creditsForLlmUsage(Math.ceil(inChars / 4), 256, inRate, outRate);
  const pre = canConsumeAiCredits(entitlement, Math.max(1, estCredits), now());
  if (!pre.allow) return c.json({ error: 'blocked', reason: pre.reason }, 402);

  const llmRequest: LlmChatRequest = {
    model,
    messages: body.data.messages as LlmMessage[],
    maxTokens: kind === 'recap' ? RECAP_MAX_TOKENS : CHAT_MAX_TOKENS,
    temperature: kind === 'recap' ? 0.25 : 0.3,
  };
  if (kind === 'recap') llmRequest.responseFormat = { type: 'json_object' };
  const result = await deps.llm.chat(llmRequest);

  let costUsd = llmCostUsd(result.inTokens, result.outTokens, inRate, outRate);
  if (costUsd === 0 && (result.inTokens > 0 || result.outTokens > 0)) {
    costUsd = AI_CREDIT_USD;
  }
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
