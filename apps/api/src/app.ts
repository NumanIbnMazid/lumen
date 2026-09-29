import { randomUUID } from 'node:crypto';
import {
  defaultVendorSeed,
  diffRoutingPolicies,
  diffVendorRoutingMoves,
  isAutoLanguage,
  resolveEffectiveLanguage,
  resolveVendorChain,
  summarizeRouting,
  validateRoutingPolicy,
} from '@lumen/ai-providers';
import type { LanguageDetector } from '@lumen/ai-providers';
import {
  AI_CREDIT_USD,
  MissingRateCardError,
  VENDOR_PRICING_REFERENCE,
  buildPlanStudioSuggestions,
  buildUtilizationMarginRows,
  canConsumeAiCredits,
  canStartLiveSession,
  checkFeature,
  creditsForLlmUsage,
  detectDrift,
  llmCostUsd,
  lookupVendorReference,
  paidPathCapabilities,
  previewVendorChangeSideEffects,
} from '@lumen/billing-core';
import { MetricsRegistry } from '@lumen/observability-core';
import { DEFAULT_OBSERVABILITY_CONFIG } from '@lumen/observability-core';
import type {
  ApiCallLogQuery,
  PaidPathStatus,
  PlanRevision,
  ProviderRateCard,
  UsageEvent,
  VendorUsagePeriodQuery,
} from '@lumen/shared-contracts';
import {
  AdminRevenueReportQuery,
  AdminUsageAdjustmentRequest,
  AdvanceConfigRolloutRequest,
  BulkUserConfigOverrideRequest,
  CreateConfigRolloutRequest,
  CreateLiveRateCardRequest,
  CreatePlanRevisionRequest,
  ManualSpeechmaticsPortalSnapshotRequest,
  ManualVendorSnapshotRequest,
  PortalSessionRequest,
  SyncCheckoutRequest,
  TrialClaimRequest,
  UpdateGlobalConfigRequest,
  UpdatePlanRevisionRequest,
  UpdateUserByokRequest,
  UpdateUserStatusRequest,
  UsageIngestRequest,
  UserConfigOverrideRequest,
} from '@lumen/shared-contracts';
import {
  AnnotationKind,
  AnnotationSyncRequest,
  type LiveGrant,
  NamedSpeakerSyncRequest,
  ProblemReport,
  SpeakerCorrectionSyncRequest,
  VendorRoutingPolicy,
  toSafeError,
} from '@lumen/shared-contracts';
import { Hono } from 'hono';

// Types the request-id correlation var on every Hono context (LUM-0022) without
// threading a generic through the app + every sub-router.
declare module 'hono' {
  interface ContextVariableMap {
    requestId: string;
  }
}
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
import { defaultAccessLogSink } from './observability/access-log.js';
import { defaultErrorLogSink, describeError } from './observability/error-log.js';
import { defaultEventLogSink } from './observability/event-log.js';
import {
  beginApiCall,
  finishApiCall,
  resolveUserEmail,
  speechmaticsChannel,
} from './observability/helpers.js';
import { ApiCallRecorder, safeRequestId } from './observability/recorder.js';
import { defaultReportSink } from './observability/report-log.js';
import type { BatchTranscriber } from './providers/batch.js';
import { provisionLive } from './providers/live-provisioning.js';
import {
  type LlmChatRequest,
  type LlmGateway,
  type LlmMessage,
  defaultReasoningEffort,
} from './providers/llm.js';
import { SpeechmaticsBatchAdapter } from './providers/registry.js';
import type { SpeechmaticsTokenMinter } from './providers/speechmatics.js';
import { createRateLimiter } from './rate-limit.js';
import { isAssemblyAiStreamingLanguage } from './relay/assemblyai-upstream.js';
import { isMetaStreamingLanguage } from './relay/meta-upstream.js';
import { RETENTION_POLICY, retentionCutoffMs } from './retention.js';
import { buildAccountSummary, createBillingPortalUrl } from './services/account.js';
import {
  PlanRevisionUpdateError,
  createPlanRevisionFromBase,
  updatePlanRevision,
} from './services/admin-plans.js';
import {
  applyBulkUserConfigOverride,
  mergeUserConfigOverridePatch,
} from './services/admin-user-config.js';
import {
  listApiCallLogs,
  parseApiCallLogQuery,
  summarizeApiCallLogs,
} from './services/api-call-logs.js';
import { ensureAppUser } from './services/app-user.js';
import { recordAudit } from './services/audit.js';
import { isBillableEntitlement, syncCheckoutTransaction } from './services/billing-sync.js';
import {
  advanceConfigRollout,
  cancelConfigRollout,
  createConfigRollout,
} from './services/config-rollout.js';
import { buildEffectiveConfig } from './services/config.js';
import { buildEntitlement } from './services/entitlements.js';
import { buildAdminRevenueReport } from './services/finance-admin.js';
import { buildPricingMonitorReport, runPricingMonitor } from './services/pricing-monitor.js';
import {
  readRoutingPolicyState,
  routingPolicyAdminResponse,
  validateOperationalRoutingPolicy,
} from './services/routing-policy.js';
import { claimTrial } from './services/trial.js';
import { applyAdminUsageAdjustment, resolveEffectiveUsage } from './services/usage-adjustments.js';
import { enrichUsageEventsForIngest } from './services/usage-enrich.js';
import { parseVendorUsagePeriodQuery } from './services/vendor-period.js';
import {
  createSpeechmaticsUsageClient,
  recordManualAssemblyAiSnapshot,
  recordManualSpeechmaticsPortalSnapshot,
  syncSpeechmaticsVendorSnapshot,
} from './services/vendor-sync.js';
import { buildVendorUsageSummary } from './services/vendor-usage.js';

export interface AppDeps {
  env: ApiEnv;
  store: ControlPlaneStore;
  /**
   * Resolved control-plane backend. Admin-only runtime metadata: never include
   * a connection string, host, driver error, or other topology detail.
   */
  backend?: import('./db/factory.js').StoreBackend;
  verifier: AuthVerifier;
  signer: SignerKeys;
  speechmatics: SpeechmaticsTokenMinter;
  llm: LlmGateway;
  batch: BatchTranscriber;
  /**
   * Optional dashboard-owned vendor routing policy (LUM-0043). When present, batch
   * transcription resolves its vendor by capability (`stt.batch`) via the routing
   * resolver and runs through the capability adapter, attributing usage to the
   * resolved vendor. Absent → the legacy direct `batch` path (backward compatible).
   */
  routingPolicy?: VendorRoutingPolicy;
  /**
   * Optional language detector (LUM-0051). When a batch request declares
   * `language: 'auto'`, this resolves the spoken language so routing selectors
   * (e.g. the `bn` quality route) and attribution use the detected language.
   * Absent → `auto` falls back to `fallbackLanguage`.
   */
  languageDetector?: LanguageDetector | undefined;
  paddleBilling?: PaddleBillingApi;
  /** Injectable clock for deterministic tests. */
  now?: () => number;
  metrics?: import('@lumen/observability-core').MetricsRegistry;
  apiCalls?: import('./observability/recorder.js').ApiCallRecorder;
  /** Sink for the structured per-request access log (LUM-0022). Default: stdout JSON. */
  accessLogSink?: import('./observability/access-log.js').AccessLogSink;
  /** Sink for user-submitted problem reports (LUM-0060). Default: stdout JSON. */
  reportSink?: import('./observability/report-log.js').ReportSink;
  /** Sink for uncaught handler errors behind a 500. Default: stderr JSON. */
  errorLogSink?: import('./observability/error-log.js').ErrorLogSink;
  /** Sink for structured domain events (LUM-0060). Default: stdout JSON. */
  eventLog?: import('./observability/event-log.js').EventLogSink;
}

const BATCH_TOKEN_TTL_SECONDS = 900;
const RECAP_MAX_TOKENS = 16_384;
/**
 * Completion ceiling for one assistant answer on the managed path. This is the
 * server-side mirror of `CHAT_MAX_TOKENS` in
 * `apps/desktop/src-tauri/src/session_chat_ai.rs`; the two must move together.
 * They had drifted — desktop/BYO was raised to 2_048 for LUM-0143 and this was
 * left at 1_024, so managed users (the default) kept the lower ceiling, and a
 * length cut-off there is indistinguishable from a grounding failure. Cost of
 * the raise is bounded by the extra 1_024 output tokens at $0.40/Mtok, i.e.
 * ≤ $0.00041 per answer, and only on answers that would have been truncated.
 */
const CHAT_MAX_TOKENS = 2_048;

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

function liveVendorConfigurationError(env: ApiEnv, vendor: string): string | null {
  if (process.env.VITEST === 'true') return null;
  if (vendor === 'assemblyai') return env.assemblyAiApiKey ? null : 'assemblyai_unconfigured';
  if (vendor === 'meta') return env.metaApiKey ? null : 'meta_unconfigured';
  if (vendor === 'soniox') {
    return env.sonioxApiKey ? null : 'soniox_unconfigured';
  }
  if (vendor === 'elevenlabs') {
    return env.elevenLabsApiKey ? null : 'elevenlabs_unconfigured';
  }
  if (vendor === 'speechmatics') {
    return env.speechmaticsApiKey ? null : 'speechmatics_unconfigured';
  }
  return `unsupported_live_vendor:${vendor}`;
}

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

const SessionTokenRequest = z.object({
  sessionId: z.string().min(1),
  language: z.string().min(1).optional(),
  /**
   * Reconnects pin the processor already streaming this meeting. The server
   * must never turn a credential refresh into a mid-meeting vendor switch.
   */
  expectedVendor: z.string().min(1).optional(),
  /**
   * New clients explicitly opt into trying the configured chain before audio
   * starts. Legacy clients omit this and retain primary-only behavior.
   */
  allowPrestreamFallback: z.boolean().optional(),
});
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
  language: z.string().min(1).optional(),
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

// Body for POST /admin/routing-policy/preview (LUM-0043). `policy` is the candidate
// the operator is about to PUT. `requiredSkusByCapability` optionally overrides the
// SKU set a changed route must be priced for (default: the SKUs the replaced vendor
// already prices — the coverage the new vendor must match).
const RoutingPolicyPreviewRequest = z.object({
  expectedVersion: z
    .number()
    .int()
    .nonnegative()
    .max(Number.MAX_SAFE_INTEGER - 1),
  mode: z.enum(['update', 'repair']),
  policy: VendorRoutingPolicy,
  // Keyed by capability id (plain string keys; unknown keys are simply never matched).
  requiredSkusByCapability: z.record(z.string(), z.array(z.string().min(1))).optional(),
  targetGrossMarginFraction: z.number().positive().max(1).optional(),
});

const RoutingPolicyUpdateRequest = RoutingPolicyPreviewRequest.pick({
  expectedVersion: true,
  mode: true,
  policy: true,
});

// biome-ignore lint/suspicious/noExplicitAny: Hono context type varies by route
function routingPolicyConflict(c: any, expectedVersion: number, currentVersion: number) {
  return c.body(
    JSON.stringify({
      type: 'https://lumen.app/problems/routing-policy-version-conflict',
      title: 'Routing policy changed',
      status: 409,
      detail: 'Reload the current policy, then explicitly reapply or discard your draft.',
      code: 'routing_policy_version_conflict',
      expectedVersion,
      currentVersion,
    }),
    409,
    {
      'content-type': 'application/problem+json',
      'cache-control': 'no-store',
    }
  );
}

function llmRateCoverage(
  cards: readonly ProviderRateCard[],
  model: string,
  // LUM-0043: rates follow the routed LLM vendor so COGS stays correct if the
  // routing policy ever moves llm.* off assemblyai (the only active vendor today).
  provider = 'assemblyai'
): { inRate: number; outRate: number; missingUnits: Array<'mtok_in' | 'mtok_out'> } {
  const sku = `llm:${model}`;
  const inCard = cards.find(
    (c) => c.provider === provider && c.sku === sku && c.unit === 'mtok_in'
  );
  const outCard = cards.find(
    (c) => c.provider === provider && c.sku === sku && c.unit === 'mtok_out'
  );
  const missingUnits: Array<'mtok_in' | 'mtok_out'> = [];
  if (!inCard) missingUnits.push('mtok_in');
  if (!outCard) missingUnits.push('mtok_out');
  return {
    inRate: inCard?.unitCostUsd ?? 0,
    outRate: outCard?.unitCostUsd ?? 0,
    missingUnits,
  };
}

type LlmModelChange = { capability: 'llm.recap' | 'llm.chat'; model: string };

async function findLlmRateCardProblem(
  deps: AppDeps,
  changes: readonly LlmModelChange[]
): Promise<{
  error: 'llm_rate_card_missing';
  provider: string;
  model: string;
  sku: string;
  missingUnits: Array<'mtok_in' | 'mtok_out'>;
} | null> {
  if (changes.length === 0) return null;
  const [cards, policyState] = await Promise.all([
    deps.store.listRateCards(),
    readRoutingPolicyState(deps.store, deps.routingPolicy, deps.now?.() ?? Date.now()),
  ]);
  const policy = policyState.state === 'valid' ? policyState.policy : undefined;
  for (const change of changes) {
    const provider = policy
      ? (resolveVendorChain(policy, change.capability, {})[0] ?? 'assemblyai')
      : 'assemblyai';
    const coverage = llmRateCoverage(cards, change.model, provider);
    if (coverage.missingUnits.length > 0) {
      return {
        error: 'llm_rate_card_missing',
        provider,
        model: change.model,
        sku: `llm:${change.model}`,
        missingUnits: coverage.missingUnits,
      };
    }
  }
  return null;
}

function modelChanges(value: {
  recapModel?: string | undefined;
  chatModel?: string | undefined;
}): LlmModelChange[] {
  return [
    value.recapModel !== undefined
      ? { capability: 'llm.recap' as const, model: value.recapModel }
      : null,
    value.chatModel !== undefined
      ? { capability: 'llm.chat' as const, model: value.chatModel }
      : null,
  ].filter((change): change is LlmModelChange => change !== null);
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
  const metrics = deps.metrics ?? new MetricsRegistry();
  const apiCalls = deps.apiCalls ?? new ApiCallRecorder({ store: deps.store, metrics });
  const paddleBilling =
    deps.paddleBilling ??
    createPaddleBillingApi({
      apiKey: deps.env.paddleApiKey,
      environment: deps.env.paddleEnvironment,
    });

  // Request-id middleware (LUM-0022 observability): every request gets a
  // correlation id — a safe inbound `x-request-id` or a fresh uuid — stored on
  // the context for handlers/structured logs AND echoed in the response header so
  // clients + support can correlate a request with its server-side trail.
  app.use('*', async (c, next) => {
    const id = safeRequestId(c.req.header('x-request-id')) ?? randomUUID();
    c.set('requestId', id);
    c.header('x-request-id', id);
    await next();
  });

  // Structured access log (LUM-0022): one JSON line per request, keyed on the
  // request id, with routing metadata only (no bodies/PII). Runs after request-id
  // so the id is set, and wraps `next()` to time the whole request.
  const accessLogSink = deps.accessLogSink ?? defaultAccessLogSink;
  const errorLogSink = deps.errorLogSink ?? defaultErrorLogSink;
  app.use('*', async (c, next) => {
    const startedAt = now();
    let threw = false;
    try {
      await next();
    } catch (err) {
      // An uncaught throw is a 500 (see app.onError). Mark it so the access line
      // records 500 even though Hono's onError converts the throw to a Response
      // inside next(); the CAUSE is logged in onError, which actually gets the error.
      threw = true;
      throw err;
    } finally {
      accessLogSink({
        requestId: c.get('requestId'),
        method: c.req.method,
        path: c.req.path,
        status: threw ? 500 : c.res.status,
        durationMs: Math.max(0, now() - startedAt),
      });
    }
  });

  // Any error that escapes a handler becomes a safe, correlation-tagged 500
  // (LUM-0060). The client never sees a raw stack or message — it gets a stable
  // code (INTERNAL-001) + the request id, which is exactly what the "report a
  // problem" flow needs to join the user's report to the full server-side trail.
  app.onError((err, c) => {
    // Capture the CAUSE server-side (message + stack) so the 500 is diagnosable —
    // it was previously swallowed, making every 500 (e.g. /admin/users) opaque.
    // The client response below stays safe + stack-free.
    errorLogSink({
      requestId: c.get('requestId'),
      method: c.req.method,
      path: c.req.path,
      ...describeError(err),
    });
    const safe = toSafeError('INTERNAL-001', { correlationId: c.get('requestId') });
    return c.json({ error: 'internal', safe }, 500);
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

  // Readiness / component health (LUM-0022): unlike the always-ok `/healthz`
  // liveness probe, this exercises the control-plane store and reports which
  // components are configured, so the dashboard health surface + uptime monitors
  // can see a degraded API. Returns 503 when a hard dependency (store / signing
  // key) is down; missing vendor keys are reported but degrade gracefully. No secrets.
  app.get('/health', async (c) => {
    const components: Record<string, string> = {};
    try {
      await deps.store.getRoutingPolicySnapshot(); // cheap control-plane read
      components.store = 'ok';
    } catch {
      components.store = 'error';
    }
    components.signing = deps.env.signingKeyId ? 'configured' : 'missing';
    components.speechmatics = deps.env.speechmaticsApiKey ? 'configured' : 'missing';
    components.assemblyai = deps.env.assemblyAiApiKey ? 'configured' : 'missing';
    const degraded = components.store === 'error' || components.signing === 'missing';
    return c.json(
      { status: degraded ? 'degraded' : 'ok', requestId: c.get('requestId'), components },
      degraded ? 503 : 200
    );
  });

  // Problem-report ingest (LUM-0060). Deliberately unauthenticated: a report must
  // work even when auth is the thing that broke. The body must be a valid,
  // already-redacted ProblemReport (strict allowlist schema) — anything else is a
  // 400, so the endpoint can't be used to smuggle arbitrary data into the logs.
  // Forwarding to GlitchTip is a later slice; for now the sink is a structured log.
  const reportSink = deps.reportSink ?? defaultReportSink;
  const eventLog = deps.eventLog ?? defaultEventLogSink;
  // Best-effort per-client throttle so the unauthenticated ingest can't be used
  // to flood the logs: burst 20, then ~1 report / 5s sustained. Keyed on the
  // first X-Forwarded-For hop (spoofable, so this is abuse-dampening, not auth).
  const reportRateLimiter = createRateLimiter({ capacity: 20, refillPerSec: 0.2, now });
  app.post('/report', async (c) => {
    const clientKey = (c.req.header('x-forwarded-for') ?? '').split(',')[0]?.trim() || 'unknown';
    if (!reportRateLimiter.check(clientKey)) return c.json({ error: 'rate_limited' }, 429);
    const parsed = ProblemReport.safeParse(await safeJson(c));
    if (!parsed.success) return c.json({ error: 'bad_request' }, 400);
    reportSink(parsed.data);
    return c.json({ ok: true, correlationId: parsed.data.correlationId }, 202);
  });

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

  // GDPR data portability (LUM-0041): a machine-readable export of the caller's
  // cloud-held data — account, subscription/trial, usage, and the label graph.
  // Read-only and strictly scoped to the caller. Deliberately excludes meeting
  // transcripts, audio, and voiceprint embeddings: those are local-first and
  // exported from the desktop app, never held here.
  app.get('/me/export', async (c) => {
    const user = await authed(c.req.header('authorization'), deps);
    if (!user) return c.json({ error: 'unauthorized' }, 401);
    const uid = user.userId;
    const [account, subscription, trial, usage, speakerCorrections, namedSpeakers] =
      await Promise.all([
        deps.store.getAppUser(uid),
        deps.store.getSubscriptionByUser(uid),
        deps.store.getTrialGrant(uid),
        deps.store.getUsageRollup(uid),
        deps.store.listSpeakerCorrections(uid),
        deps.store.listNamedSpeakers(uid),
      ]);
    const usageAdjustments = await deps.store.getUsageAdjustmentTotals(
      uid,
      usage.periodStart,
      usage.periodEnd
    );
    return c.json({
      exportedAt: now(),
      userId: uid,
      account,
      subscription,
      trial,
      usage: { ...usage, adjustments: usageAdjustments },
      speakerCorrections,
      namedSpeakers,
      note: 'Transcripts, audio, and voiceprints stay on your device and export from the desktop app.',
    });
  });

  // Per-user paid-path readiness (LUM-0043 paid path). One authed read the
  // desktop first-run + support use to see which paid-path capabilities are
  // enabled and why any are blocked. Composes the real enforcement gates.
  app.get('/me/paid-path-status', async (c) => {
    const user = await authed(c.req.header('authorization'), deps);
    if (!user) return c.json({ error: 'unauthorized' }, 401);
    const at = now();
    const snapshot = await buildEntitlement(deps.store, user.userId, at, deps.env.snapshotTtlMs);
    const activeSessions = await deps.store.getActiveSessionCount(user.userId);
    const status: PaidPathStatus = {
      userId: user.userId,
      planSlug: snapshot.planSlug,
      status: snapshot.status,
      generatedAt: at,
      minutesRemaining: snapshot.minutesRemaining,
      aiCreditsRemaining: snapshot.aiCreditsRemaining,
      capabilities: paidPathCapabilities(snapshot, { activeSessions, nowMs: at }),
    };
    return c.json(status);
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
    const apiCtx = beginApiCall(c.get('requestId'));
    // Vendor routing (LUM-0043/LUM-0189): resolve the complete pre-stream
    // provisioning chain. Invalid persisted policy is never activated, and an
    // actual grant must identify the exact vendor we attempted.
    const livePolicyState = await readRoutingPolicyState(
      deps.store,
      deps.routingPolicy,
      deps.now?.() ?? Date.now()
    );
    const routeSeed = defaultVendorSeed(deps.now?.() ?? Date.now());
    let liveVendors: string[] = [];
    let liveVendor = 'routing-policy';
    const user = await authed(c.req.header('authorization'), deps);
    if (!user) {
      await finishApiCall(apiCalls, apiCtx, {
        provider: liveVendor,
        operation: 'stt.live_session',
        status: 'error',
        httpStatus: 401,
        errorCode: 'unauthorized',
      });
      return c.json({ error: 'unauthorized' }, 401);
    }
    const body = SessionTokenRequest.safeParse(await safeJson(c));
    if (!body.success) {
      await finishApiCall(apiCalls, apiCtx, {
        provider: liveVendor,
        operation: 'stt.live_session',
        userId: user.userId,
        userEmail: await resolveUserEmail(deps.store, user.userId),
        status: 'error',
        httpStatus: 400,
        errorCode: 'bad_request',
      });
      return c.json({ error: 'bad_request' }, 400);
    }

    if (livePolicyState.state === 'invalid') {
      await finishApiCall(apiCalls, apiCtx, {
        provider: 'routing-policy',
        operation: 'stt.live_session',
        userId: user.userId,
        sessionId: body.data.sessionId,
        status: 'error',
        httpStatus: 503,
        errorCode: 'invalid_routing_policy',
      });
      return c.json(
        {
          error: 'invalid_routing_policy',
          message:
            'Live transcription routing is invalid. Ask an administrator to repair the policy.',
        },
        503
      );
    }

    const entitlement = await buildEntitlement(
      deps.store,
      user.userId,
      now(),
      deps.env.snapshotTtlMs
    );
    let config: Awaited<ReturnType<typeof buildEffectiveConfig>>;
    try {
      config = await buildEffectiveConfig(deps.store, user.userId);
    } catch {
      await finishApiCall(apiCalls, apiCtx, {
        provider: 'routing-policy',
        operation: 'stt.live_session',
        userId: user.userId,
        sessionId: body.data.sessionId,
        status: 'error',
        httpStatus: 503,
        errorCode: 'live_configuration_failed',
      });
      return c.json(
        {
          error: 'live_configuration_failed',
          message: 'Live transcription configuration could not be prepared.',
        },
        503
      );
    }
    liveVendors = resolveVendorChain(livePolicyState.policy, 'stt.live', {
      ...(body.data.language ? { language: body.data.language } : {}),
      planSlug: entitlement.planSlug,
      region: config.region.value,
      bucketKey: user.userId,
    });
    liveVendor = liveVendors[0] ?? 'routing-policy';
    if (liveVendors.length === 0) {
      await finishApiCall(apiCalls, apiCtx, {
        provider: 'routing-policy',
        operation: 'stt.live_session',
        userId: user.userId,
        sessionId: body.data.sessionId,
        status: 'error',
        httpStatus: 503,
        errorCode: 'invalid_routing_policy',
      });
      return c.json(
        {
          error: 'invalid_routing_policy',
          message:
            'Live transcription has no enabled route. Ask an administrator to repair the policy.',
        },
        503
      );
    }
    const active = await deps.store.getActiveSessionCount(user.userId);
    const decision = canStartLiveSession(entitlement, active, now());
    // LUM-0138: a mid-meeting vendor drop makes the desktop re-mint a token for
    // the SAME session, and that session still holds its own slot — so this
    // count includes the caller. Pre-judging concurrency here deadlocks every
    // reconnect on a concurrency-1 plan and silently kills the rest of the
    // meeting. `tryOpenSession` below is the authoritative atomic reservation
    // and is documented idempotent for the same sessionId, so let it decide
    // concurrency; it returns the identical 429 for a genuinely-full account.
    if (!decision.allow && decision.reason !== 'concurrency_limit') {
      // Every remaining blocked reason is an entitlement problem, not a slot
      // problem, so they are all 402. Concurrency keeps its 429 below.
      const code = 402;
      await finishApiCall(apiCalls, apiCtx, {
        provider: liveVendor,
        operation: 'stt.live_session',
        userId: user.userId,
        userEmail: await resolveUserEmail(deps.store, user.userId),
        sessionId: body.data.sessionId,
        status: 'blocked',
        httpStatus: code,
        errorCode: decision.reason,
      });
      return c.json({ error: 'blocked', reason: decision.reason }, code);
    }

    const reservation = await deps.store.tryOpenSession(
      user.userId,
      body.data.sessionId,
      entitlement.concurrencyLimit
    );
    if (!reservation) {
      await finishApiCall(apiCalls, apiCtx, {
        provider: liveVendor,
        operation: 'stt.live_session',
        userId: user.userId,
        userEmail: await resolveUserEmail(deps.store, user.userId),
        sessionId: body.data.sessionId,
        status: 'blocked',
        httpStatus: 429,
        errorCode: 'concurrency_limit',
      });
      return c.json({ error: 'blocked', reason: 'concurrency_limit' }, 429);
    }

    const isNewSession = reservation.state === 'opened';
    const generation = reservation.generation;
    const recordLiveFailure = async (
      errorCode: string,
      httpStatus: number,
      provider = 'routing-policy'
    ) => {
      await finishApiCall(apiCalls, apiCtx, {
        provider,
        operation: 'stt.live_session',
        userId: user.userId,
        sessionId: body.data.sessionId,
        status: 'error',
        httpStatus,
        errorCode,
      });
    };
    const closeReservedLifecycle = async () => {
      if (generation) {
        await deps.store.closeSessionGeneration(user.userId, body.data.sessionId, generation);
      }
    };
    if (!generation) {
      await recordLiveFailure('live_session_lifecycle_invalid', 409);
      return c.json(
        {
          error: 'live_session_lifecycle_invalid',
          message: 'The live transcription session must be restarted.',
        },
        409
      );
    }
    if (isNewSession && body.data.expectedVendor) {
      await closeReservedLifecycle();
      await recordLiveFailure('live_regrant_requires_active_session', 409);
      return c.json(
        {
          error: 'live_regrant_requires_active_session',
          message: 'A vendor-specific re-grant requires an active live session.',
        },
        409
      );
    }
    if (reservation.state === 'refreshed' && !reservation.vendor) {
      await recordLiveFailure('live_session_initializing', 409);
      return c.json(
        {
          error: 'live_session_initializing',
          message: 'The first live transcription grant is still being prepared.',
        },
        409
      );
    }
    const boundVendor = reservation.state === 'refreshed' ? reservation.vendor : null;
    if (boundVendor && body.data.expectedVendor && body.data.expectedVendor !== boundVendor) {
      await recordLiveFailure('live_regrant_vendor_mismatch', 409, boundVendor);
      return c.json(
        {
          error: 'live_regrant_vendor_mismatch',
          message: 'The requested vendor does not match this live session.',
        },
        409
      );
    }
    if (boundVendor && !liveVendors.includes(boundVendor)) {
      await recordLiveFailure('live_regrant_vendor_unavailable', 409, boundVendor);
      return c.json(
        {
          error: 'live_regrant_vendor_unavailable',
          message: 'The current live transcription vendor is no longer available in policy.',
        },
        409
      );
    }

    const provisioningVendors = boundVendor
      ? [boundVendor]
      : isNewSession && body.data.allowPrestreamFallback === true
        ? liveVendors
        : liveVendors.slice(0, 1);
    let grant: LiveGrant | null = null;
    let selectedLiveVendor = provisioningVendors[0] ?? liveVendor;
    let channel =
      selectedLiveVendor === 'speechmatics'
        ? speechmaticsChannel('live', config.liveAccuracy.value)
        : `stt.live.${selectedLiveVendor}`;
    let attemptedVendorCount = 0;
    let unsupportedLanguageCount = 0;
    let unsupportedDiarizationCount = 0;
    const selectedLanguage = body.data.language?.trim().toLowerCase();
    for (const candidateVendor of provisioningVendors) {
      const candidate = routeSeed.find((vendor) => vendor.id === candidateVendor);
      if (!candidate) continue;
      if (
        selectedLanguage &&
        selectedLanguage !== 'auto' &&
        ((candidateVendor === 'assemblyai' && !isAssemblyAiStreamingLanguage(selectedLanguage)) ||
          (candidateVendor === 'meta' && !isMetaStreamingLanguage(selectedLanguage)))
      ) {
        unsupportedLanguageCount += 1;
        continue;
      }
      if (
        config.speakerIdentitySource === 'vendor' &&
        !candidate.capabilities.includes('diarization')
      ) {
        unsupportedDiarizationCount += 1;
        continue;
      }
      if (liveVendorConfigurationError(deps.env, candidateVendor)) continue;
      attemptedVendorCount += 1;
      try {
        const candidateGrant = await provisionLive(
          {
            speechmatics: deps.speechmatics,
            elevenLabsApiKey: deps.env.elevenLabsApiKey,
            sonioxApiKey: deps.env.sonioxApiKey,
            assemblyAiApiKey: deps.env.assemblyAiApiKey,
            metaApiKey: deps.env.metaApiKey ?? null,
            relayWssBaseUrl: deps.env.relayWssBaseUrl,
            signingPrivateKey: deps.signer.privateKey,
          },
          {
            vendor: candidateVendor,
            authMode: candidate.authMode,
            region: config.region.value,
            userId: user.userId,
            sessionId: body.data.sessionId,
            sonioxEndpointing: config.sonioxEndpointing,
            speakerIdentitySource: config.speakerIdentitySource,
            language: body.data.language,
          }
        );
        if (candidateGrant.vendor !== candidateVendor) {
          throw new Error('live_grant_vendor_mismatch');
        }
        grant = candidateGrant;
        selectedLiveVendor = candidateVendor;
        channel =
          candidateVendor === 'speechmatics'
            ? speechmaticsChannel('live', config.liveAccuracy.value)
            : `stt.live.${candidateVendor}`;
        break;
      } catch {
        // Pre-stream provisioning failure: try only the next explicitly
        // configured vendor. No session event or audio egress has occurred yet.
      }
    }
    if (!grant) {
      if (isNewSession) {
        await closeReservedLifecycle();
      }
      if (
        unsupportedLanguageCount === provisioningVendors.length ||
        unsupportedDiarizationCount === provisioningVendors.length
      ) {
        const languageUnsupported = unsupportedLanguageCount === provisioningVendors.length;
        const error = languageUnsupported
          ? 'unsupported_live_language'
          : 'unsupported_live_diarization';
        await recordLiveFailure(error, 422);
        return c.json(
          {
            error,
            message: languageUnsupported
              ? 'The selected speech provider does not support this language. Choose another language or ask an administrator to change the provider.'
              : 'The selected speech provider does not support live speaker diarization. Ask an administrator to choose local diarization or another provider.',
          },
          422
        );
      }
      await finishApiCall(apiCalls, apiCtx, {
        provider: 'routing-policy',
        operation: 'stt.live_session',
        userId: user.userId,
        userEmail: await resolveUserEmail(deps.store, user.userId),
        sessionId: body.data.sessionId,
        channel,
        status: 'error',
        httpStatus: 503,
        errorCode: 'live_provisioning_failed',
        metadata: {
          region: config.region.value,
          accuracy: config.liveAccuracy.value,
          routeVendorCount: liveVendors.length,
          candidateVendorCount: provisioningVendors.length,
          attemptedVendorCount,
          reconnect: !isNewSession,
        },
      });
      return c.json(
        {
          error: 'live_provisioning_failed',
          message: 'No configured live transcription vendor could be provisioned.',
        },
        503
      );
    }
    let durableVendor: string | null;
    try {
      durableVendor = await deps.store.finalizeSessionGrant(
        user.userId,
        body.data.sessionId,
        generation,
        selectedLiveVendor
      );
    } catch {
      if (isNewSession) {
        await closeReservedLifecycle().catch(() => {});
      }
      await recordLiveFailure('live_session_binding_failed', 503);
      return c.json(
        {
          error: 'live_session_binding_failed',
          message: 'The live transcription session could not be finalized.',
        },
        503
      );
    }
    if (!durableVendor) {
      if (isNewSession) {
        await closeReservedLifecycle();
      }
      await recordLiveFailure('live_session_stale', 409);
      return c.json(
        {
          error: 'live_session_stale',
          message: 'The live transcription session changed while the grant was prepared.',
        },
        409
      );
    }
    if (durableVendor !== selectedLiveVendor) {
      if (isNewSession) {
        await closeReservedLifecycle();
      }
      await recordLiveFailure('live_session_binding_failed', 409);
      return c.json(
        {
          error: 'live_session_binding_failed',
          message: 'The live transcription session could not be finalized.',
        },
        409
      );
    }
    await finishApiCall(apiCalls, apiCtx, {
      provider: selectedLiveVendor,
      operation: 'stt.live_session',
      userId: user.userId,
      userEmail: await resolveUserEmail(deps.store, user.userId),
      sessionId: body.data.sessionId,
      channel,
      status: 'ok',
      httpStatus: 200,
      metadata: { region: config.region.value, accuracy: config.liveAccuracy.value },
    });
    // Emitted only once the grant is issued, so every session.open reflects a live
    // session that actually started (error/rollback paths above close the slot and
    // never emit a dangling open).
    if (isNewSession) {
      eventLog({
        event: 'session.open',
        requestId: c.get('requestId'),
        userId: user.userId,
        fields: { sessionId: body.data.sessionId, vendor: selectedLiveVendor },
      });
    }
    // `grant` is the source of truth. Flat token/wssUrl are kept for older desktop
    // builds and only populated for the direct (temp-token) arm.
    return c.json({
      sessionId: body.data.sessionId,
      grant,
      token: grant.mode === 'direct' ? grant.token : '',
      wssUrl: grant.mode === 'direct' ? grant.wssUrl : '',
      expiresAtMs: grant.expiresAtMs,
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
    eventLog({
      event: 'session.close',
      requestId: c.get('requestId'),
      userId: user.userId,
      fields: { sessionId: body.data.sessionId },
    });
    return c.json({ ok: true });
  });

  // Liveness heartbeat: the desktop pings this every ~30 s while a live session
  // is active so a long meeting is never reaped as stale. An ungraceful exit
  // simply stops heartbeating and the slot frees itself within the TTL.
  app.post('/session/heartbeat', async (c) => {
    const user = await authed(c.req.header('authorization'), deps);
    if (!user) return c.json({ error: 'unauthorized' }, 401);
    const body = SessionCloseRequest.safeParse(await safeJson(c));
    if (!body.success) return c.json({ error: 'bad_request' }, 400);
    await deps.store.bumpSession(user.userId, body.data.sessionId);
    return c.json({ ok: true });
  });

  // Speaker-correction sync (LUM-0025 → paid-path correction leg). Corrections
  // survive reinstalls and flow across devices. OCC per row: non-conflicting
  // writes apply (partial success); conflicts return the server state with 409.
  app.get('/sync/speaker-corrections', async (c) => {
    const user = await authed(c.req.header('authorization'), deps);
    if (!user) return c.json({ error: 'unauthorized' }, 401);
    const meetingId = c.req.query('meetingId');
    const corrections = await deps.store.listSpeakerCorrections(
      user.userId,
      meetingId === undefined || meetingId === '' ? undefined : meetingId
    );
    return c.json({ corrections });
  });

  app.put('/sync/speaker-corrections', async (c) => {
    const user = await authed(c.req.header('authorization'), deps);
    if (!user) return c.json({ error: 'unauthorized' }, 401);
    const body = SpeakerCorrectionSyncRequest.safeParse(await safeJson(c));
    if (!body.success) return c.json({ error: 'bad_request' }, 400);
    const applied = [];
    const conflicts = [];
    for (const write of body.data.corrections) {
      const result = await deps.store.upsertSpeakerCorrection(user.userId, write);
      if (result.status === 'applied') applied.push(result.correction);
      else conflicts.push({ id: write.id, server: result.server });
    }
    if (conflicts.length > 0) {
      return c.json({ error: 'conflict', applied, conflicts }, 409);
    }
    return c.json({ applied, conflicts });
  });

  // Named-speaker profile sync (LUM-0025 → correction leg). The label graph
  // syncs across devices; voice embeddings stay local (only embeddingRef here).
  // Same per-row OCC semantics as speaker corrections.
  app.get('/sync/named-speakers', async (c) => {
    const user = await authed(c.req.header('authorization'), deps);
    if (!user) return c.json({ error: 'unauthorized' }, 401);
    const speakers = await deps.store.listNamedSpeakers(user.userId);
    return c.json({ speakers });
  });

  app.put('/sync/named-speakers', async (c) => {
    const user = await authed(c.req.header('authorization'), deps);
    if (!user) return c.json({ error: 'unauthorized' }, 401);
    const body = NamedSpeakerSyncRequest.safeParse(await safeJson(c));
    if (!body.success) return c.json({ error: 'bad_request' }, 400);
    const applied = [];
    const conflicts = [];
    for (const write of body.data.speakers) {
      const result = await deps.store.upsertNamedSpeaker(user.userId, write);
      if (result.status === 'applied') applied.push(result.speaker);
      else conflicts.push({ id: write.id, server: result.server });
    }
    if (conflicts.length > 0) {
      return c.json({ error: 'conflict', applied, conflicts }, 409);
    }
    return c.json({ applied, conflicts });
  });

  // Transcript-annotation sync (LUM-0053: comments, highlights, action items
  // anchored to transcript ranges). Same per-row OCC semantics as speaker
  // corrections; deletion is a soft tombstone carried through the same channel.
  // `?kind=action&openOnly=1` (no meetingId) is the cross-meeting action list.
  app.get('/sync/annotations', async (c) => {
    const user = await authed(c.req.header('authorization'), deps);
    if (!user) return c.json({ error: 'unauthorized' }, 401);
    const meetingId = c.req.query('meetingId');
    const kindRaw = c.req.query('kind');
    const kind = AnnotationKind.safeParse(kindRaw);
    if (kindRaw !== undefined && kindRaw !== '' && !kind.success) {
      return c.json({ error: 'bad_request' }, 400);
    }
    const openOnly = c.req.query('openOnly');
    const annotations = await deps.store.listTranscriptAnnotations(user.userId, {
      meetingId: meetingId === undefined || meetingId === '' ? undefined : meetingId,
      kind: kind.success ? kind.data : undefined,
      openOnly: openOnly === '1' || openOnly === 'true',
    });
    return c.json({ annotations });
  });

  app.put('/sync/annotations', async (c) => {
    const user = await authed(c.req.header('authorization'), deps);
    if (!user) return c.json({ error: 'unauthorized' }, 401);
    const body = AnnotationSyncRequest.safeParse(await safeJson(c));
    if (!body.success) return c.json({ error: 'bad_request' }, 400);
    const applied = [];
    const conflicts = [];
    for (const write of body.data.annotations) {
      const result = await deps.store.upsertTranscriptAnnotation(user.userId, write);
      if (result.status === 'applied') applied.push(result.annotation);
      else conflicts.push({ id: write.id, server: result.server });
    }
    if (conflicts.length > 0) {
      return c.json({ error: 'conflict', applied, conflicts }, 409);
    }
    return c.json({ applied, conflicts });
  });

  app.post('/session/batch-token', async (c) => {
    const apiCtx = beginApiCall(c.get('requestId'));
    const user = await authed(c.req.header('authorization'), deps);
    if (!user) {
      await finishApiCall(apiCalls, apiCtx, {
        provider: 'speechmatics',
        operation: 'speechmatics.batch_token',
        status: 'error',
        httpStatus: 401,
        errorCode: 'unauthorized',
      });
      return c.json({ error: 'unauthorized' }, 401);
    }
    const body = BatchTokenRequest.safeParse(await safeJson(c));
    if (!body.success) {
      await finishApiCall(apiCalls, apiCtx, {
        provider: 'speechmatics',
        operation: 'speechmatics.batch_token',
        userId: user.userId,
        userEmail: await resolveUserEmail(deps.store, user.userId),
        status: 'error',
        httpStatus: 400,
        errorCode: 'bad_request',
      });
      return c.json({ error: 'bad_request' }, 400);
    }
    const entitlement = await buildEntitlement(
      deps.store,
      user.userId,
      now(),
      deps.env.snapshotTtlMs
    );
    if (body.data.reprocess) {
      const feature = checkFeature(entitlement, 'batchReprocess');
      if (!feature.allow) {
        await finishApiCall(apiCalls, apiCtx, {
          provider: 'speechmatics',
          operation: 'speechmatics.batch_token',
          userId: user.userId,
          userEmail: await resolveUserEmail(deps.store, user.userId),
          status: 'blocked',
          httpStatus: 402,
          errorCode: feature.reason,
        });
        return c.json({ error: 'blocked', reason: feature.reason }, 402);
      }
    } else if (!isBillableEntitlement(entitlement.planSlug, entitlement.status)) {
      await finishApiCall(apiCalls, apiCtx, {
        provider: 'speechmatics',
        operation: 'speechmatics.batch_token',
        userId: user.userId,
        userEmail: await resolveUserEmail(deps.store, user.userId),
        status: 'blocked',
        httpStatus: 402,
        errorCode: 'subscription_inactive',
      });
      return c.json({ error: 'blocked', reason: 'subscription_inactive' }, 402);
    }
    if (entitlement.minutesRemaining <= 0) {
      await finishApiCall(apiCalls, apiCtx, {
        provider: 'speechmatics',
        operation: 'speechmatics.batch_token',
        userId: user.userId,
        userEmail: await resolveUserEmail(deps.store, user.userId),
        status: 'blocked',
        httpStatus: 402,
        errorCode: 'minutes_exhausted',
      });
      return c.json({ error: 'blocked', reason: 'minutes_exhausted' }, 402);
    }

    const config = await buildEffectiveConfig(deps.store, user.userId);
    const policyState = await readRoutingPolicyState(deps.store, deps.routingPolicy, now());
    const batchVendor =
      policyState.state === 'valid'
        ? (resolveVendorChain(policyState.policy, 'stt.batch', {
            ...(body.data.language ? { language: body.data.language } : {}),
            planSlug: entitlement.planSlug,
            region: config.region.value,
            bucketKey: user.userId,
          })[0] ?? null)
        : null;
    if (policyState.state === 'invalid' || batchVendor === null) {
      await finishApiCall(apiCalls, apiCtx, {
        provider: 'routing-policy',
        operation: 'speechmatics.batch_token',
        userId: user.userId,
        userEmail: await resolveUserEmail(deps.store, user.userId),
        status: 'error',
        httpStatus: 503,
        errorCode: 'invalid_routing_policy',
      });
      return c.json(
        {
          error: 'invalid_routing_policy',
          message:
            'Batch transcription has no valid enabled route. Ask an administrator to repair the policy.',
        },
        503
      );
    }
    if (batchVendor !== 'speechmatics') {
      await finishApiCall(apiCalls, apiCtx, {
        provider: batchVendor,
        operation: 'speechmatics.batch_token',
        userId: user.userId,
        userEmail: await resolveUserEmail(deps.store, user.userId),
        status: 'error',
        httpStatus: 503,
        errorCode: 'unsupported_routing_vendor',
      });
      return c.json(
        {
          error: 'unsupported_routing_vendor',
          message: `Batch transcription adapter for '${batchVendor}' is not available.`,
        },
        503
      );
    }

    const speechmaticsBlocked = speechmaticsUnconfiguredResponse(c, deps.env);
    if (speechmaticsBlocked) {
      await finishApiCall(apiCalls, apiCtx, {
        provider: 'speechmatics',
        operation: 'speechmatics.batch_token',
        userId: user.userId,
        userEmail: await resolveUserEmail(deps.store, user.userId),
        status: 'error',
        httpStatus: 503,
        errorCode: 'speechmatics_unconfigured',
      });
      return speechmaticsBlocked;
    }

    const channel = speechmaticsChannel('batch', config.batchAccuracy.value);
    const token = await deps.speechmatics.mintBatchToken({
      region: config.region.value,
      ttlSeconds: BATCH_TOKEN_TTL_SECONDS,
    });
    await finishApiCall(apiCalls, apiCtx, {
      provider: 'speechmatics',
      operation: 'speechmatics.batch_token',
      userId: user.userId,
      userEmail: await resolveUserEmail(deps.store, user.userId),
      channel,
      status: 'ok',
      httpStatus: 200,
      metadata: { region: config.region.value, accuracy: config.batchAccuracy.value },
    });
    return c.json({
      token: token.token,
      expiresAtMs: token.expiresAtMs,
      region: config.region.value,
    });
  });

  // --- recap + chat proxy (credit-metered) ------------------------------
  app.post('/recap', (c) => proxyAi(c, deps, apiCalls, now, 'recap'));
  app.post('/chat', (c) => proxyAi(c, deps, apiCalls, now, 'chat'));
  // Cross-meeting ask (LUM-0059): same chat pipeline, metered as its own kind so
  // margin can watch the retrieval-heavy context separately.
  app.post('/chat-cross', (c) => proxyAi(c, deps, apiCalls, now, 'chat_cross'));

  // --- batch re-transcription gate -------------------------------------
  app.post('/transcribe/batch', async (c) => {
    const apiCtx = beginApiCall(c.get('requestId'));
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
      const activePolicyState = await readRoutingPolicyState(deps.store, deps.routingPolicy, now());
      if (activePolicyState.state === 'invalid') {
        return c.json(
          {
            error: 'invalid_routing_policy',
            message:
              'Batch transcription routing is invalid. Ask an administrator to repair the policy.',
          },
          503
        );
      }
      if (!body.data.audio) return c.json({ error: 'bad_request', message: 'audio required' }, 400);
      const declaredLanguage = body.data.language;
      const preDetectionLanguage = isAutoLanguage(declaredLanguage) ? undefined : declaredLanguage;
      const unresolvedBatchVendors = resolveVendorChain(activePolicyState.policy, 'stt.batch', {
        ...(preDetectionLanguage ? { language: preDetectionLanguage } : {}),
        planSlug: entitlement.planSlug,
        region: config.region.value,
        bucketKey: user.userId,
      });
      if (unresolvedBatchVendors.length === 0) {
        return c.json(
          {
            error: 'invalid_routing_policy',
            message:
              'Batch transcription has no enabled route. Ask an administrator to repair the policy.',
          },
          503
        );
      }
      const unresolvedBatchVendor = unresolvedBatchVendors[0];
      const languageSelectorsAreSpeechmatics = activePolicyState.policy.routes
        .find((route) => route.capability === 'stt.batch')
        ?.selectors.filter((selector) => selector.kind === 'language')
        .every((selector) => selector.vendorId === 'speechmatics');
      if (
        unresolvedBatchVendor !== 'speechmatics' ||
        (isAutoLanguage(declaredLanguage) && languageSelectorsAreSpeechmatics === false)
      ) {
        return c.json(
          {
            error: 'unsupported_routing_vendor',
            message: `Batch transcription adapter for '${unresolvedBatchVendor}' is not available.`,
          },
          503
        );
      }
      // Vendor routing (LUM-0043): when a routing policy is wired, resolve the
      // stt.batch vendor by capability and run through the capability adapter so
      // production traffic exercises the resolver and usage is attributed to the
      // resolved vendor. Only `speechmatics` has a batch adapter today; every other
      // route fails closed until its exact adapter is wired.
      let result: { jobId: string; transcript: unknown };
      let routedVendor = 'speechmatics';
      // Language resolution (LUM-0051): `auto` triggers detection so the routing
      // selectors + attribution use the DETECTED language; a manual language is
      // honored as-is (detector not called). No detector wired → fall back.
      const fallbackLanguage = body.data.fallbackLanguage ?? 'en';
      // Run detection only for `auto` + a wired detector; record what it reported
      // (its primary language + confidence) even if we then decline to trust it.
      let detectedLanguage: string | null = null;
      let detected: { language: string; confidence: number } | null = null;
      if (isAutoLanguage(declaredLanguage) && deps.languageDetector) {
        const det = await deps.languageDetector.detectLanguage({
          audio: body.data.audio,
          context: { userId: user.userId, meetingId: body.data.meetingId },
        });
        detectedLanguage = det.primaryLanguage;
        const confidence =
          det.languages.find((l) => l.language === det.primaryLanguage)?.confidence ??
          det.languages[0]?.confidence ??
          1;
        detected = { language: det.primaryLanguage, confidence };
      }
      // Shared resolver (LUM-0051): manual selection wins; a CONFIDENT detection
      // wins under auto; else the fallback. Confidence-gating means a low-confidence
      // guess routes to the fallback instead of mis-attributing the whole transcript.
      const resolvedLanguage = resolveEffectiveLanguage({
        declared: declaredLanguage,
        detected,
        fallback: fallbackLanguage,
      });
      const effectiveLanguage = resolvedLanguage.language;
      // `effectiveLanguage` is for ROUTING and attribution — it must always be a
      // concrete tag. The VENDOR request is a different question. When the user asked
      // for `auto` and we never reached a confident language (`source === 'fallback'`,
      // which is every request unless `LUMEN_LANGUAGE_DETECT` is wired), collapsing to
      // the fallback silently transcribes the meeting in the *recap output language* —
      // a Bengali meeting comes back as confident, complete English. Send `auto` so
      // Speechmatics runs its own language identification with the fallback only as a
      // default, which is exactly what the desktop direct path does
      // (`speechmatics_batch.rs:112-140`). LUM-0158.
      const vendorLanguage = resolvedLanguage.source === 'fallback' ? 'auto' : effectiveLanguage;
      const resolvedBatchVendor =
        resolveVendorChain(activePolicyState.policy, 'stt.batch', {
          language: effectiveLanguage,
          planSlug: entitlement.planSlug,
          region: config.region.value,
          bucketKey: user.userId, // stable canary bucketing per user (LUM-0043)
        })[0] ?? null;
      if (!resolvedBatchVendor) {
        return c.json(
          {
            error: 'invalid_routing_policy',
            message:
              'Batch transcription has no enabled route. Ask an administrator to repair the policy.',
          },
          503
        );
      }
      if (resolvedBatchVendor === 'speechmatics') {
        const speechmaticsBlocked = speechmaticsUnconfiguredResponse(c, deps.env);
        if (speechmaticsBlocked) return speechmaticsBlocked;
        const adapter = new SpeechmaticsBatchAdapter(deps.batch, {
          region: config.region.value,
          accuracy: config.batchAccuracy.value,
        });
        const cap = await adapter.transcribeBatch({
          audio: body.data.audio,
          durationSeconds: body.data.durationSeconds,
          language: vendorLanguage,
          fallbackLanguage: fallbackLanguage,
          context: {
            userId: user.userId,
            meetingId: body.data.meetingId,
            region: config.region.value,
            language: effectiveLanguage,
          },
        });
        result = { jobId: cap.vendorJobId, transcript: cap.transcript };
        routedVendor = cap.usage.vendorId;
      } else {
        return c.json(
          {
            error: 'unsupported_routing_vendor',
            message: `Batch transcription adapter for '${resolvedBatchVendor}' is not available.`,
          },
          503
        );
      }
      const channel = speechmaticsChannel('batch', config.batchAccuracy.value);
      await finishApiCall(apiCalls, apiCtx, {
        // Attributed to the resolved vendor (open VendorId — recorder widened, LUM-0043).
        provider: routedVendor,
        operation: 'speechmatics.batch_transcribe',
        userId: user.userId,
        userEmail: await resolveUserEmail(deps.store, user.userId),
        meetingId: body.data.meetingId,
        channel,
        status: 'ok',
        httpStatus: 200,
        billableSeconds: body.data.durationSeconds,
        metadata: {
          region: config.region.value,
          accuracy: config.batchAccuracy.value,
          language: effectiveLanguage,
          declaredLanguage,
          ...(detectedLanguage ? { detectedLanguage } : {}),
          jobId: result.jobId,
          routedVendor,
        },
      });
      return c.json({
        ok: true,
        meetingId: body.data.meetingId,
        durationSeconds: body.data.durationSeconds,
        accuracy: config.batchAccuracy.value,
        // `language` = the effective language used; `declaredLanguage` is what the
        // client asked for ('auto' or a manual tag); `detectedLanguage` is set only
        // when auto-detection ran (LUM-0051).
        language: effectiveLanguage,
        declaredLanguage,
        detectedLanguage,
        jobId: result.jobId,
        transcript: result.transcript,
        mode: 'proxy',
      });
    }
    const channel = speechmaticsChannel('batch', config.batchAccuracy.value);
    await finishApiCall(apiCalls, apiCtx, {
      provider: 'speechmatics',
      operation: 'speechmatics.batch_transcribe',
      userId: user.userId,
      userEmail: await resolveUserEmail(deps.store, user.userId),
      meetingId: body.data.meetingId,
      channel,
      status: 'ok',
      httpStatus: 200,
      billableSeconds: body.data.durationSeconds,
      metadata: {
        region: config.region.value,
        accuracy: config.batchAccuracy.value,
        language: body.data.language,
        mode: 'token_gate',
      },
    });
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
    const apiCtx = beginApiCall(c.get('requestId'));
    const user = await authed(c.req.header('authorization'), deps);
    if (!user) {
      await finishApiCall(apiCalls, apiCtx, {
        provider: 'assemblyai',
        operation: 'usage.ingest',
        status: 'error',
        httpStatus: 401,
        errorCode: 'unauthorized',
      });
      return c.json({ error: 'unauthorized' }, 401);
    }
    const parsed = UsageIngestRequest.safeParse(await safeJson(c));
    if (!parsed.success) {
      await finishApiCall(apiCalls, apiCtx, {
        provider: 'assemblyai',
        operation: 'usage.ingest',
        userId: user.userId,
        userEmail: await resolveUserEmail(deps.store, user.userId),
        status: 'error',
        httpStatus: 400,
        errorCode: 'bad_request',
        metadata: { eventCount: 0 },
      });
      return c.json({ error: 'bad_request' }, 400);
    }
    const events = parsed.data.events.map((e) => ({ ...e, userId: user.userId }));
    let enriched: UsageEvent[];
    try {
      enriched = await enrichUsageEventsForIngest(deps.store, user.userId, events);
    } catch (error) {
      if (!(error instanceof MissingRateCardError)) throw error;
      // No acknowledgement or partial ledger write: the desktop retains the
      // complete batch and retries after an operator supplies verified pricing.
      await finishApiCall(apiCalls, apiCtx, {
        provider: 'speechmatics',
        operation: 'usage.ingest',
        userId: user.userId,
        userEmail: await resolveUserEmail(deps.store, user.userId),
        status: 'error',
        httpStatus: 503,
        errorCode: 'usage_rate_card_missing',
        metadata: { vendorId: error.vendorId, sku: error.sku, eventCount: events.length },
      });
      c.header('Retry-After', '60');
      return c.json(
        {
          error: 'usage_rate_card_missing',
          vendorId: error.vendorId,
          sku: error.sku,
          retryable: true,
        },
        503
      );
    }
    const result = await deps.store.recordUsageEvents(user.userId, enriched);
    const billableSeconds = enriched.reduce((s, e) => s + (e.billableSeconds ?? 0), 0);
    const inTokens = enriched.reduce((s, e) => s + (e.inTokens ?? 0), 0);
    const outTokens = enriched.reduce((s, e) => s + (e.outTokens ?? 0), 0);
    const estCostUsd = enriched.reduce((s, e) => s + e.estCostUsd, 0);
    await finishApiCall(apiCalls, apiCtx, {
      provider: enriched.some((e) => e.kind.startsWith('stt.')) ? 'speechmatics' : 'assemblyai',
      operation: 'usage.ingest',
      userId: user.userId,
      userEmail: await resolveUserEmail(deps.store, user.userId),
      status: 'ok',
      httpStatus: 200,
      billableSeconds,
      inTokens,
      outTokens,
      estCostUsd,
      metadata: {
        eventCount: events.length,
        accepted: result.accepted,
        duplicates: result.duplicates,
      },
    });
    eventLog({
      event: 'usage.ingested',
      requestId: c.get('requestId'),
      userId: user.userId,
      fields: { accepted: result.accepted, duplicates: result.duplicates },
    });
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

  // Retention visibility (LUM-0041): reports the documented retention windows +
  // computed cutoffs, and how many rows are already past retention. Read-only —
  // enforcement (deletion) is a separate, owner-gated job. `expiredCount` is null
  // for categories without a count query yet.
  app.get('/admin/retention-status', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const at = now();
    // Counters per category. Categories without one report `null` (policy only).
    const counters: Record<string, ((beforeMs: number) => Promise<number>) | undefined> = {
      usage_event: (ms) => deps.store.countUsageEventsBefore(ms),
      api_call_log: (ms) => deps.store.countApiCallLogsBefore(ms),
      audit_log: (ms) => deps.store.countAuditLogsBefore(ms),
    };
    const categories = await Promise.all(
      RETENTION_POLICY.map(async (p) => {
        const cutoff = retentionCutoffMs(p.retentionDays, at);
        const counter = counters[p.key];
        const expiredCount = counter ? await counter(cutoff) : null;
        return { key: p.key, label: p.label, retentionDays: p.retentionDays, cutoff, expiredCount };
      })
    );
    return c.json({ asOf: at, categories });
  });

  app.get('/admin/rate-cards', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    return c.json({ rateCards: await deps.store.listRateCards() });
  });

  app.post('/admin/rate-cards', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const body = CreateLiveRateCardRequest.safeParse(await safeJson(c));
    if (!body.success) return c.json({ error: 'bad_request' }, 400);
    const at = now();
    const vendor = defaultVendorSeed(at).find((entry) => entry.id === body.data.provider);
    if (!vendor?.capabilities.includes('stt.live')) {
      return c.json({ error: 'live_provider_unsupported' }, 422);
    }
    const { verified: _verified, ...pricing } = body.data;
    const card: ProviderRateCard = {
      ...pricing,
      id: randomUUID(),
      effectiveFrom: at,
      verifiedAt: at,
    };
    const created = await deps.store.createLiveRateCard(card, {
      actorUserId:
        typeof auth === 'object' && isPersistableUserId(auth.userId) ? auth.userId : null,
      action: 'rate_card.create',
      target: card.id,
      detail: {
        provider: card.provider,
        sku: card.sku,
        unit: card.unit,
        unitCostUsd: card.unitCostUsd,
        source: card.source,
        verifiedAt: card.verifiedAt,
      },
    });
    if (!created) {
      return c.json({ error: 'rate_card_exists', provider: card.provider, sku: card.sku }, 409);
    }
    return c.json({ card }, 201);
  });

  // Vendor registry + effective routing for the operator console (LUM-0037/LUM-0043).
  // Read-only: the dashboard renders the vendor table + per-capability routing (primary,
  // fallbacks, active state, Bengali selector) from this.
  app.get('/admin/vendors', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const at = deps.now?.() ?? Date.now();
    const vendors = defaultVendorSeed(at);
    const policyState = await readRoutingPolicyState(deps.store, deps.routingPolicy, at);
    return c.json({
      vendors,
      routing: policyState.state === 'valid' ? summarizeRouting(policyState.policy, vendors) : [],
      policyVersion: policyState.revision,
      policyState: policyState.state,
      policyProblems: policyState.state === 'invalid' ? policyState.problems : [],
    });
  });

  // Raw editable routing policy for the dashboard editor (the stored one, or the
  // default when never set). /admin/vendors returns the rendered summary; this
  // returns the full policy the operator PUTs back.
  app.get('/admin/routing-policy', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const at = deps.now?.() ?? Date.now();
    const state = await readRoutingPolicyState(deps.store, deps.routingPolicy, at);
    c.header('cache-control', 'no-store');
    return c.json(routingPolicyAdminResponse(state));
  });

  // Persist the dashboard-owned routing policy (LUM-0043). Validated against the
  // vendor registry (no routing to unknown/inactive/capability-mismatched vendors)
  // and the zod schema before it is stored. The batch handler + /admin/vendors read it.
  app.put('/admin/routing-policy', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const parsed = RoutingPolicyUpdateRequest.safeParse(await safeJson(c));
    if (!parsed.success) {
      return c.json({ error: 'bad_request', message: 'invalid routing policy' }, 400);
    }
    const at = deps.now?.() ?? Date.now();
    const state = await readRoutingPolicyState(deps.store, deps.routingPolicy, at);
    if (state.revision !== parsed.data.expectedVersion) {
      return routingPolicyConflict(c, parsed.data.expectedVersion, state.revision);
    }
    if (state.state === 'invalid' && parsed.data.mode !== 'repair') {
      return c.json(
        {
          error: 'routing_policy_repair_required',
          message: 'The stored policy is invalid and requires an explicit repair.',
          currentVersion: state.revision,
        },
        409
      );
    }
    if (state.state === 'valid' && parsed.data.mode !== 'update') {
      return c.json(
        {
          error: 'routing_policy_repair_not_required',
          message: 'The current policy is valid; use a normal update.',
          currentVersion: state.revision,
        },
        409
      );
    }
    const policy = {
      ...parsed.data.policy,
      version: parsed.data.expectedVersion + 1,
      updatedAt: at,
      updatedBy: typeof auth === 'object' ? auth.userId : 'admin',
    };
    const problems = [
      ...validateRoutingPolicy(policy, defaultVendorSeed(at)),
      ...validateOperationalRoutingPolicy(policy),
    ];
    if (problems.length > 0) {
      return c.json({ error: 'invalid_policy', problems }, 422);
    }
    const previous = state.state === 'valid' ? state.policy : null;
    const changes = diffRoutingPolicies(previous, policy);
    const actorUserId =
      typeof auth === 'object' && isPersistableUserId(auth.userId) ? auth.userId : null;
    const result = await deps.store.applyRoutingPolicy({
      expectedRevision: parsed.data.expectedVersion,
      policy,
      audit: {
        actorUserId,
        action: parsed.data.mode === 'repair' ? 'routing_policy.repair' : 'routing_policy.update',
        target: `v${policy.version}`,
        detail: {
          fromVersion: parsed.data.expectedVersion,
          toVersion: policy.version,
          mode: parsed.data.mode,
          changes,
          ...(state.state === 'invalid' ? { priorProblems: state.problems } : {}),
        },
      },
    });
    if (result.status === 'conflict') {
      return routingPolicyConflict(c, parsed.data.expectedVersion, result.currentRevision);
    }
    return c.json({ ok: true, policyVersion: result.revision, policy, changes });
  });

  // Preview the pricing/margin side effects of a candidate routing policy BEFORE it
  // is committed (LUM-0043). Read-only: never persists. For each capability whose
  // primary vendor moves vs the active policy, run the billing-core side-effect
  // preview so operators see missing rate cards + margin regressions up front.
  app.post('/admin/routing-policy/preview', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const parsed = RoutingPolicyPreviewRequest.safeParse(await safeJson(c));
    if (!parsed.success) {
      return c.json({ error: 'bad_request', message: 'invalid preview request' }, 400);
    }
    const at = deps.now?.() ?? Date.now();
    const state = await readRoutingPolicyState(deps.store, deps.routingPolicy, at);
    if (state.revision !== parsed.data.expectedVersion) {
      return routingPolicyConflict(c, parsed.data.expectedVersion, state.revision);
    }
    if (
      (state.state === 'invalid' && parsed.data.mode !== 'repair') ||
      (state.state === 'valid' && parsed.data.mode !== 'update')
    ) {
      return c.json(
        {
          error:
            state.state === 'invalid'
              ? 'routing_policy_repair_required'
              : 'routing_policy_repair_not_required',
          currentVersion: state.revision,
        },
        409
      );
    }
    const candidate = {
      ...parsed.data.policy,
      version: parsed.data.expectedVersion + 1,
      updatedAt: at,
      updatedBy: typeof auth === 'object' ? auth.userId : 'admin',
    };
    const problems = [
      ...validateRoutingPolicy(candidate, defaultVendorSeed(at)),
      ...validateOperationalRoutingPolicy(candidate),
    ];
    if (problems.length > 0) {
      return c.json({ error: 'invalid_policy', problems }, 422);
    }
    const current = state.state === 'valid' ? state.policy : null;
    const changes = diffRoutingPolicies(current, candidate);
    const vendorMoves = diffVendorRoutingMoves(current, candidate);
    const [rateCards, revisions] = await Promise.all([
      deps.store.listRateCards(),
      deps.store.listPlanRevisions(),
    ]);
    // The SKUs a vendor currently prices, keyed by vendor id — used as the default
    // "coverage the new vendor must match" when the caller supplies no override.
    const skusByVendor = new Map<string, string[]>();
    for (const card of rateCards) {
      const list = skusByVendor.get(card.provider) ?? [];
      if (!list.includes(card.sku)) list.push(card.sku);
      skusByVendor.set(card.provider, list);
    }
    const overrides: Record<string, string[]> = parsed.data.requiredSkusByCapability ?? {};
    const previews = vendorMoves.map((change) => {
      const requiredSkus =
        overrides[change.capability] ??
        (change.fromVendorId ? (skusByVendor.get(change.fromVendorId) ?? []) : []);
      return previewVendorChangeSideEffects({
        capability: change.capability,
        fromVendorId: change.fromVendorId,
        toVendorId: change.toVendorId,
        requiredSkus,
        rateCards,
        revisions,
        ...(parsed.data.targetGrossMarginFraction !== undefined
          ? { targetGrossMarginFraction: parsed.data.targetGrossMarginFraction }
          : {}),
      });
    });
    return c.json({ policy: candidate, changes, previews });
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
      utilizationMargins: buildUtilizationMarginRows(plans, rateCards),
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
    // Authoritative per-plan-revision subscriber count. PlansPage previously
    // derived this by filtering the /admin/users page — which is capped at the
    // first 100 users — so plan distribution silently under-reported past 100
    // subscribers (LUM-0013). Computed here from the same `subs` already loaded
    // for the totals (no extra query); Σ planDistribution == subscribers.total.
    const planDistribution: Record<string, number> = {};
    for (const s of subs) {
      planDistribution[s.planRevisionId] = (planDistribution[s.planRevisionId] ?? 0) + 1;
    }
    return c.json({
      storeBackend: deps.backend ?? 'unknown',
      plans: { total: plans.length, public: plans.filter((p) => p.isPublic).length },
      subscribers: { total: subs.length, active, trialing },
      planDistribution,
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
    // Each source query degrades to [] (logged) rather than 500-ing the whole
    // admin view when ONE table/column is migration-lagged on a given deployment
    // (the recurring /admin/users 500 — LUM-0099). The admin still sees whatever
    // loaded, and the api.error line names the failing query for a targeted patch.
    const safeList = async <T>(fn: () => Promise<T[]>, label: string): Promise<T[]> => {
      try {
        return await fn();
      } catch (err) {
        errorLogSink({
          requestId: c.get('requestId'),
          method: c.req.method,
          path: `${c.req.path} (${label})`,
          ...describeError(err),
        });
        return [];
      }
    };
    const [appUsers, subs, trials, plans] = await Promise.all([
      safeList(() => deps.store.listAppUsers(), 'listAppUsers'),
      safeList(() => deps.store.listSubscriptions(), 'listSubscriptions'),
      safeList(() => deps.store.listTrialGrants(), 'listTrialGrants'),
      safeList(() => deps.store.listPlanRevisions(), 'listPlanRevisions'),
    ]);
    const planById = new Map(plans.map((p) => [p.id, p]));
    const q = (c.req.query('q') ?? '').trim().toLowerCase();
    const limitRaw = Number.parseInt(c.req.query('limit') ?? '100', 10);
    const offsetRaw = Number.parseInt(c.req.query('offset') ?? '0', 10);
    const limit = Number.isFinite(limitRaw) ? Math.min(Math.max(limitRaw, 1), 500) : 100;
    const offset = Number.isFinite(offsetRaw) ? Math.max(offsetRaw, 0) : 0;
    const userIds = new Set<string>();
    const appUserById = new Map(appUsers.map((u) => [u.id, u]));
    // Lookup maps (first occurrence wins, matching the previous `.find`) so the
    // filter + per-row build are O(1), not O(N) each — the whole endpoint was
    // O(N²) in user count on every load (LUM-0013).
    const subByUserId = new Map<string, (typeof subs)[number]>();
    const trialByUserId = new Map<string, (typeof trials)[number]>();
    for (const u of appUsers) userIds.add(u.id);
    for (const s of subs) {
      userIds.add(s.userId);
      if (!subByUserId.has(s.userId)) subByUserId.set(s.userId, s);
    }
    for (const t of trials) {
      userIds.add(t.userId);
      if (!trialByUserId.has(t.userId)) trialByUserId.set(t.userId, t);
    }
    const filteredUserIds = [...userIds]
      .filter((userId) => {
        if (!q) return true;
        const appUser = appUserById.get(userId);
        return (
          userId.toLowerCase().includes(q) ||
          // email is nullable in practice (a Postgres row can violate the
          // `email` contract — OAuth/phone users) so guard it, not just appUser,
          // else `null.toLowerCase()` throws → 500 on any non-userId search.
          (appUser?.email?.toLowerCase().includes(q) ?? false) ||
          (subByUserId.get(userId)?.status.toLowerCase().includes(q) ?? false)
        );
      })
      .sort((a, b) => {
        const aCreated = appUserById.get(a)?.createdAt ?? 0;
        const bCreated = appUserById.get(b)?.createdAt ?? 0;
        return bCreated - aCreated || a.localeCompare(b);
      });
    const pageUserIds = filteredUserIds.slice(offset, offset + limit);
    // One session-count query for the whole page instead of one per user (LUM-0013).
    // Degrade to an empty map (logged) so a live_session schema issue can't 500 the list.
    let sessionCounts = new Map<string, number>();
    try {
      sessionCounts = await deps.store.getActiveSessionCounts(pageUserIds);
    } catch (err) {
      errorLogSink({
        requestId: c.get('requestId'),
        method: c.req.method,
        path: `${c.req.path} (getActiveSessionCounts)`,
        ...describeError(err),
      });
    }
    const users = await Promise.all(
      pageUserIds.map(async (userId) => {
        const appUser = appUserById.get(userId) ?? null;
        const subscription = subByUserId.get(userId) ?? null;
        const trial = trialByUserId.get(userId) ?? null;
        // A single user's usage resolution must NOT 500 the entire admin list —
        // e.g. a per-user query (aggregateUsageFromEvents) hitting a migration-lagged
        // column on one account would otherwise reject the whole Promise.all. Degrade
        // that one row to zeroed usage and log the cause (see errorLogSink → api.error);
        // the rest of the page still loads and the failing user is diagnosable.
        type Resolved = Awaited<ReturnType<typeof resolveEffectiveUsage>>;
        let usage: Resolved['effective'];
        let usageAdjustments: Resolved['adjustments'];
        try {
          const resolved = await resolveEffectiveUsage(deps.store, userId);
          usage = resolved.effective;
          usageAdjustments = resolved.adjustments;
        } catch (err) {
          errorLogSink({
            requestId: c.get('requestId'),
            method: c.req.method,
            path: `${c.req.path} (usage for ${userId})`,
            ...describeError(err),
          });
          usage = {
            userId,
            periodStart: 0,
            periodEnd: Number.MAX_SAFE_INTEGER,
            minutesUsed: 0,
            aiCreditsUsed: 0,
          };
          usageAdjustments = {
            bonusMinutes: 0,
            bonusAiCredits: 0,
            reducedMinutes: 0,
            reducedAiCredits: 0,
          };
        }
        const activeSessions = sessionCounts.get(userId) ?? 0;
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
          byokEnabled: appUser?.byokEnabled ?? false,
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
    const pricingProblem = await findLlmRateCardProblem(deps, modelChanges(body.data));
    if (pricingProblem) return c.json(pricingProblem, 409);
    const current = await deps.store.getGlobalConfigDefaults();
    const next = Object.fromEntries(
      Object.entries({ ...current, ...body.data }).filter(([, value]) => value != null)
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
    const pricingProblem = await findLlmRateCardProblem(
      deps,
      modelChanges(body.data.technical ?? {})
    );
    if (pricingProblem) return c.json(pricingProblem, 409);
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
    const pricingProblem = await findLlmRateCardProblem(
      deps,
      modelChanges(body.data.technical ?? {})
    );
    if (pricingProblem) return c.json(pricingProblem, 409);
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

  // Toggle a user's bring-your-own-key permission. Managed is the default; this
  // is the only thing that unlocks own-key mode on the desktop, delivered via
  // the signed entitlement (byokEnabled).
  app.patch('/admin/users/:id/byok', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const userId = c.req.param('id');
    const body = UpdateUserByokRequest.safeParse(await safeJson(c));
    if (!body.success) return c.json({ error: 'bad_request' }, 400);
    await deps.store.setAppUserByokEnabled(userId, body.data.enabled);
    await recordAudit(deps.store, {
      actorUserId: typeof auth === 'object' ? auth.userId : null,
      action: 'user.set_byok',
      target: userId,
      detail: { enabled: body.data.enabled },
    });
    return c.json({ ok: true });
  });

  app.get('/admin/users/:id/effective-config', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const userId = c.req.param('id');
    const config = await buildEffectiveConfig(deps.store, userId);
    return c.json({ config });
  });

  app.get('/admin/users/:id/config-override', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const userId = c.req.param('id');
    const override = await deps.store.getUserConfigOverride(userId);
    return c.json({ override });
  });

  app.put('/admin/users/:id/config-override', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const userId = c.req.param('id');
    const body = UserConfigOverrideRequest.safeParse(await safeJson(c));
    if (!body.success) return c.json({ error: 'bad_request' }, 400);
    const pricingProblem = await findLlmRateCardProblem(deps, modelChanges(body.data));
    if (pricingProblem) return c.json(pricingProblem, 409);
    const existing = await deps.store.getUserConfigOverride(userId);
    const override = mergeUserConfigOverridePatch(existing, body.data);
    await deps.store.setUserConfigOverride(userId, override);
    await recordAudit(deps.store, {
      actorUserId: typeof auth === 'object' ? auth.userId : null,
      action: 'user.config_override',
      target: userId,
      detail: override as Record<string, unknown>,
    });
    return c.json({ ok: true, override });
  });

  app.delete('/admin/users/:id/config-override', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const userId = c.req.param('id');
    await deps.store.clearUserConfigOverride(userId);
    await recordAudit(deps.store, {
      actorUserId: typeof auth === 'object' ? auth.userId : null,
      action: 'user.config_override_clear',
      target: userId,
      detail: null,
    });
    return c.json({ ok: true });
  });

  app.post('/admin/users/config-override/bulk', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const body = BulkUserConfigOverrideRequest.safeParse(await safeJson(c));
    if (!body.success) return c.json({ error: 'bad_request' }, 400);
    const pricingProblem = await findLlmRateCardProblem(deps, modelChanges(body.data.override));
    if (pricingProblem) return c.json(pricingProblem, 409);
    const result = await applyBulkUserConfigOverride(deps.store, body.data);
    await recordAudit(deps.store, {
      actorUserId: typeof auth === 'object' ? auth.userId : null,
      action: 'user.config_override_bulk',
      target: 'bulk',
      detail: {
        updatedCount: result.updatedCount,
        fields: Object.keys(body.data.override),
        planRevisionId: body.data.planRevisionId ?? null,
        planSlug: body.data.planSlug ?? null,
      },
    });
    return c.json({ ok: true as const, ...result });
  });

  app.get('/admin/vendor-usage', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    let periodQuery: VendorUsagePeriodQuery;
    try {
      periodQuery = parseVendorUsagePeriodQuery(vendorPeriodArgs(c));
    } catch {
      return c.json({ error: 'invalid_period' }, 400);
    }
    const summary = await buildVendorUsageSummary(deps.store, now(), periodQuery);
    return c.json(summary);
  });

  app.post('/admin/vendor-usage/sync', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const nowMs = now();
    let periodQuery: VendorUsagePeriodQuery;
    try {
      periodQuery = parseVendorUsagePeriodQuery(vendorPeriodArgs(c));
    } catch {
      return c.json({ error: 'invalid_period' }, 400);
    }
    const summaryBefore = await buildVendorUsageSummary(deps.store, nowMs, periodQuery);
    const client = createSpeechmaticsUsageClient(deps.env);
    const rateCards = await deps.store.listRateCards();
    try {
      const snapshot = await syncSpeechmaticsVendorSnapshot(
        deps.store,
        client,
        rateCards,
        summaryBefore.periodStart,
        summaryBefore.periodEnd,
        nowMs
      );
      await recordAudit(deps.store, {
        actorUserId: typeof auth === 'object' ? auth.userId : null,
        action: 'vendor.sync_speechmatics',
        target: snapshot.id,
        detail: {
          billableSeconds: snapshot.billableSeconds,
          reportedCostUsd: snapshot.reportedCostUsd,
          periodMode: summaryBefore.periodMode,
        },
      });
      const summary = await buildVendorUsageSummary(deps.store, nowMs, periodQuery);
      return c.json({ ok: true as const, snapshot, summary });
    } catch (e) {
      const message = e instanceof Error ? e.message : String(e);
      return c.json({ error: 'sync_failed', message }, 502);
    }
  });

  app.post('/admin/vendor-usage/assemblyai-snapshot', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const body = ManualVendorSnapshotRequest.safeParse(await safeJson(c));
    if (!body.success) return c.json({ error: 'bad_request' }, 400);
    const nowMs = now();
    let periodQuery: VendorUsagePeriodQuery;
    try {
      periodQuery = parseVendorUsagePeriodQuery(vendorPeriodArgs(c));
    } catch {
      return c.json({ error: 'invalid_period' }, 400);
    }
    const summaryBefore = await buildVendorUsageSummary(deps.store, nowMs, periodQuery);
    const periodStart = body.data.periodStart ?? summaryBefore.periodStart;
    const periodEnd = body.data.periodEnd ?? summaryBefore.periodEnd;
    const snapshot = await recordManualAssemblyAiSnapshot(deps.store, {
      periodStart,
      periodEnd,
      reportedCostUsd: body.data.reportedCostUsd,
      ...(body.data.billableSeconds !== undefined
        ? { billableSeconds: body.data.billableSeconds }
        : {}),
      ...(body.data.inTokens !== undefined ? { inTokens: body.data.inTokens } : {}),
      ...(body.data.outTokens !== undefined ? { outTokens: body.data.outTokens } : {}),
      nowMs,
    });
    await recordAudit(deps.store, {
      actorUserId: typeof auth === 'object' ? auth.userId : null,
      action: 'vendor.manual_assemblyai_snapshot',
      target: snapshot.id,
      detail: { reportedCostUsd: snapshot.reportedCostUsd },
    });
    const summary = await buildVendorUsageSummary(deps.store, nowMs, periodQuery);
    return c.json({ ok: true as const, snapshot, summary });
  });

  app.post('/admin/vendor-usage/speechmatics-portal-snapshot', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const body = ManualSpeechmaticsPortalSnapshotRequest.safeParse(await safeJson(c));
    if (!body.success) return c.json({ error: 'bad_request' }, 400);
    const nowMs = now();
    let periodQuery: VendorUsagePeriodQuery;
    try {
      periodQuery = parseVendorUsagePeriodQuery(vendorPeriodArgs(c));
    } catch {
      return c.json({ error: 'invalid_period' }, 400);
    }
    const summaryBefore = await buildVendorUsageSummary(deps.store, nowMs, periodQuery);
    const periodStart = body.data.periodStart ?? summaryBefore.periodStart;
    const periodEnd = body.data.periodEnd ?? summaryBefore.periodEnd;
    const snapshot = await recordManualSpeechmaticsPortalSnapshot(deps.store, {
      periodStart,
      periodEnd,
      reportedCostUsd: body.data.reportedCostUsd,
      billableSeconds: body.data.billableSeconds,
      ...(body.data.breakdown?.length ? { breakdown: body.data.breakdown } : {}),
      nowMs,
    });
    await recordAudit(deps.store, {
      actorUserId: typeof auth === 'object' ? auth.userId : null,
      action: 'vendor.manual_speechmatics_portal_snapshot',
      target: snapshot.id,
      detail: {
        reportedCostUsd: snapshot.reportedCostUsd,
        billableSeconds: snapshot.billableSeconds,
        periodMode: summaryBefore.periodMode,
      },
    });
    const summary = await buildVendorUsageSummary(deps.store, nowMs, periodQuery);
    return c.json({ ok: true as const, snapshot, summary });
  });

  app.get('/admin/config-rollouts', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const rollouts = await deps.store.listConfigRollouts();
    return c.json({ rollouts });
  });

  app.post('/admin/config-rollouts', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const body = CreateConfigRolloutRequest.safeParse(await safeJson(c));
    if (!body.success) return c.json({ error: 'bad_request' }, 400);
    const pricingProblem = await findLlmRateCardProblem(deps, modelChanges(body.data.override));
    if (pricingProblem) return c.json(pricingProblem, 409);
    try {
      const job = await createConfigRollout(
        deps.store,
        body.data,
        typeof auth === 'object' ? auth.userId : null,
        now()
      );
      await recordAudit(deps.store, {
        actorUserId: typeof auth === 'object' ? auth.userId : null,
        action: 'config_rollout.create',
        target: job.id,
        detail: {
          cohortSize: job.cohortUserIds.length,
          canaryFraction: job.canaryFraction,
          fields: Object.keys(body.data.override),
        },
      });
      return c.json({ ok: true as const, rollout: job });
    } catch (e) {
      const message = e instanceof Error ? e.message : String(e);
      if (message === 'override_empty') return c.json({ error: message }, 400);
      throw e;
    }
  });

  app.post('/admin/config-rollouts/:id/advance', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const id = c.req.param('id');
    const body = AdvanceConfigRolloutRequest.safeParse(await safeJson(c));
    if (!body.success) return c.json({ error: 'bad_request' }, 400);
    try {
      const rollout = await advanceConfigRollout(deps.store, id, body.data, now());
      await recordAudit(deps.store, {
        actorUserId: typeof auth === 'object' ? auth.userId : null,
        action: 'config_rollout.advance',
        target: id,
        detail: {
          status: rollout.status,
          appliedCount: rollout.appliedUserIds.length,
          canaryFraction: rollout.canaryFraction,
        },
      });
      return c.json({ ok: true as const, rollout });
    } catch (e) {
      const message = e instanceof Error ? e.message : String(e);
      if (message === 'not_found') return c.json({ error: message }, 404);
      if (message === 'rollout_closed') return c.json({ error: message }, 409);
      throw e;
    }
  });

  app.post('/admin/config-rollouts/:id/cancel', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    const id = c.req.param('id');
    try {
      const rollout = await cancelConfigRollout(deps.store, id, now());
      await recordAudit(deps.store, {
        actorUserId: typeof auth === 'object' ? auth.userId : null,
        action: 'config_rollout.cancel',
        target: id,
        detail: { status: rollout.status },
      });
      return c.json({ ok: true as const, rollout });
    } catch (e) {
      const message = e instanceof Error ? e.message : String(e);
      if (message === 'not_found') return c.json({ error: message }, 404);
      throw e;
    }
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

  app.get('/metrics', (c) => {
    if (!DEFAULT_OBSERVABILITY_CONFIG.metricsEnabled) {
      return c.text('metrics disabled', 503);
    }
    return c.text(metrics.renderPrometheus(), 200, {
      'Content-Type': 'text/plain; version=0.0.4; charset=utf-8',
    });
  });

  app.get('/admin/observability/config', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    return c.json({
      apiCallLogEnabled: DEFAULT_OBSERVABILITY_CONFIG.apiCallLogEnabled,
      metricsEnabled: DEFAULT_OBSERVABILITY_CONFIG.metricsEnabled,
      defaultListLimit: DEFAULT_OBSERVABILITY_CONFIG.defaultListLimit,
      maxListLimit: DEFAULT_OBSERVABILITY_CONFIG.maxListLimit,
      metricsPath: '/metrics',
    });
  });

  app.get('/admin/api-logs', async (c) => {
    const auth = await adminUser(c.req.header('authorization'), deps);
    const denied = adminDenied(c, auth);
    if (denied) return denied;
    let query: ApiCallLogQuery;
    try {
      const userId = c.req.query('userId');
      const userEmail = c.req.query('userEmail');
      const provider = c.req.query('provider');
      const operation = c.req.query('operation');
      const status = c.req.query('status');
      const meetingId = c.req.query('meetingId');
      query = parseApiCallLogQuery({
        ...(userId ? { userId } : {}),
        ...(userEmail ? { userEmail } : {}),
        ...(provider ? { provider } : {}),
        ...(operation ? { operation } : {}),
        ...(status ? { status } : {}),
        ...(meetingId ? { meetingId } : {}),
        fromMs: parseQueryEpoch(c.req.query('from')),
        toMs: parseQueryEpoch(c.req.query('to')),
        limit: parseQueryEpoch(c.req.query('limit')),
        offset: parseQueryEpoch(c.req.query('offset')),
      });
    } catch {
      return c.json({ error: 'invalid_query' }, 400);
    }
    const result = await listApiCallLogs(deps.store, query);
    const summary = summarizeApiCallLogs(result.entries);
    return c.json({ ...result, summary });
  });

  return app;
}

function parseQueryEpoch(raw: string | undefined): number | null {
  if (!raw?.trim()) return null;
  const n = Number.parseInt(raw, 10);
  return Number.isFinite(n) ? n : null;
}

function vendorPeriodArgs(c: { req: { query: (k: string) => string | undefined } }) {
  const period = c.req.query('period')?.trim();
  return {
    ...(period ? { period } : {}),
    fromMs: parseQueryEpoch(c.req.query('from')),
    toMs: parseQueryEpoch(c.req.query('to')),
  };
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

async function proxyAi(
  // biome-ignore lint/suspicious/noExplicitAny: Hono context type varies by route
  c: any,
  deps: AppDeps,
  apiCalls: ApiCallRecorder,
  now: () => number,
  kind: 'recap' | 'chat' | 'chat_cross'
) {
  const apiCtx = beginApiCall(c.get('requestId'));
  // Operation ids stay on the closed ApiCallOperation enum; only the provider
  // attribution below follows the routed vendor (LUM-0043).
  const operation = kind === 'recap' ? 'assemblyai.recap' : 'assemblyai.chat';
  const chatLike = kind !== 'recap';
  // Vendor routing (LUM-0043): resolve the llm.recap/llm.chat vendor from the
  // active policy so usage/observability attribute to the routed vendor. Only
  // assemblyai has an LLM gateway today, so the resolved vendor is assemblyai
  // unless an operator points the route elsewhere; no policy → assemblyai.
  const llmCapability = kind === 'recap' ? ('llm.recap' as const) : ('llm.chat' as const);
  const llmPolicyState = await readRoutingPolicyState(deps.store, deps.routingPolicy, now());
  let llmVendor = 'routing-policy';
  const user = await authed(c.req.header('authorization'), deps);
  if (!user) {
    await finishApiCall(apiCalls, apiCtx, {
      provider: llmVendor,
      operation,
      status: 'error',
      httpStatus: 401,
      errorCode: 'unauthorized',
    });
    return c.json({ error: 'unauthorized' }, 401);
  }
  const body = AiProxyRequest.safeParse(await safeJson(c));
  if (!body.success) {
    await finishApiCall(apiCalls, apiCtx, {
      provider: llmVendor,
      operation,
      userId: user.userId,
      userEmail: await resolveUserEmail(deps.store, user.userId),
      status: 'error',
      httpStatus: 400,
      errorCode: 'bad_request',
    });
    return c.json({ error: 'bad_request' }, 400);
  }
  if (llmPolicyState.state === 'invalid') {
    await finishApiCall(apiCalls, apiCtx, {
      provider: 'routing-policy',
      operation,
      userId: user.userId,
      userEmail: await resolveUserEmail(deps.store, user.userId),
      meetingId: body.data.meetingId,
      status: 'error',
      httpStatus: 503,
      errorCode: 'invalid_routing_policy',
    });
    return c.json(
      {
        error: 'invalid_routing_policy',
        message: 'AI routing is invalid. Ask an administrator to repair the policy.',
      },
      503
    );
  }

  const entitlement = await buildEntitlement(
    deps.store,
    user.userId,
    now(),
    deps.env.snapshotTtlMs
  );
  if (chatLike) {
    const gate = checkFeature(entitlement, 'aiAssistant');
    if (!gate.allow) {
      await finishApiCall(apiCalls, apiCtx, {
        provider: llmVendor,
        operation,
        userId: user.userId,
        userEmail: await resolveUserEmail(deps.store, user.userId),
        meetingId: body.data.meetingId,
        status: 'blocked',
        httpStatus: 402,
        errorCode: gate.reason,
      });
      return c.json({ error: 'blocked', reason: gate.reason }, 402);
    }
  }

  const config = await buildEffectiveConfig(deps.store, user.userId);
  llmVendor =
    resolveVendorChain(llmPolicyState.policy, llmCapability, {
      planSlug: entitlement.planSlug,
      region: config.region.value,
      bucketKey: user.userId,
    })[0] ?? 'routing-policy';
  if (llmVendor === 'routing-policy') {
    await finishApiCall(apiCalls, apiCtx, {
      provider: 'routing-policy',
      operation,
      userId: user.userId,
      userEmail: await resolveUserEmail(deps.store, user.userId),
      meetingId: body.data.meetingId,
      status: 'error',
      httpStatus: 503,
      errorCode: 'invalid_routing_policy',
    });
    return c.json(
      {
        error: 'invalid_routing_policy',
        message: 'AI routing is invalid. Ask an administrator to repair the policy.',
      },
      503
    );
  }
  if (llmVendor !== 'assemblyai') {
    await finishApiCall(apiCalls, apiCtx, {
      provider: llmVendor,
      operation,
      userId: user.userId,
      userEmail: await resolveUserEmail(deps.store, user.userId),
      meetingId: body.data.meetingId,
      status: 'error',
      httpStatus: 503,
      errorCode: 'unsupported_routing_vendor',
    });
    return c.json(
      {
        error: 'unsupported_routing_vendor',
        message: `AI adapter for '${llmVendor}' is not available.`,
      },
      503
    );
  }

  const assemblyAiBlocked = assemblyAiUnconfiguredResponse(c, deps.env);
  if (assemblyAiBlocked) {
    await finishApiCall(apiCalls, apiCtx, {
      provider: llmVendor,
      operation,
      userId: user.userId,
      userEmail: await resolveUserEmail(deps.store, user.userId),
      meetingId: body.data.meetingId,
      status: 'error',
      httpStatus: 503,
      errorCode: 'assemblyai_unconfigured',
    });
    return assemblyAiBlocked;
  }

  const cards = await deps.store.listRateCards();
  const model = kind === 'recap' ? config.recapModel : config.chatModel;
  const channel = `llm:${model}`;
  const rateCoverage = llmRateCoverage(cards, model, llmVendor);
  if (rateCoverage.missingUnits.length > 0) {
    await finishApiCall(apiCalls, apiCtx, {
      provider: llmVendor,
      operation,
      userId: user.userId,
      userEmail: await resolveUserEmail(deps.store, user.userId),
      meetingId: body.data.meetingId,
      channel,
      status: 'blocked',
      httpStatus: 503,
      errorCode: 'llm_rate_card_missing',
      metadata: { model, missingUnits: rateCoverage.missingUnits },
    });
    return c.json(
      {
        error: 'llm_rate_card_missing',
        reason: 'The configured managed AI model is temporarily unavailable.',
      },
      503
    );
  }
  const { inRate, outRate } = rateCoverage;

  const inChars = (body.data.messages as LlmMessage[]).reduce((n, m) => n + m.content.length, 0);
  const estCredits = creditsForLlmUsage(Math.ceil(inChars / 4), 256, inRate, outRate);
  const pre = canConsumeAiCredits(entitlement, Math.max(1, estCredits), now());
  if (!pre.allow) {
    await finishApiCall(apiCalls, apiCtx, {
      provider: llmVendor,
      operation,
      userId: user.userId,
      userEmail: await resolveUserEmail(deps.store, user.userId),
      meetingId: body.data.meetingId,
      channel,
      status: 'blocked',
      httpStatus: 402,
      errorCode: pre.reason,
      metadata: { model },
    });
    return c.json({ error: 'blocked', reason: pre.reason }, 402);
  }

  const llmRequest: LlmChatRequest = {
    model,
    messages: body.data.messages as LlmMessage[],
    maxTokens: kind === 'recap' ? RECAP_MAX_TOKENS : CHAT_MAX_TOKENS,
    temperature: kind === 'recap' ? 0.25 : 0.3,
  };
  if (kind === 'recap') llmRequest.responseFormat = { type: 'json_object' };
  // A model that reasons by default otherwise spends the budget and the
  // gateway deadline thinking before it writes (LUM-0298).
  const reasoningEffort = defaultReasoningEffort(model);
  if (reasoningEffort) llmRequest.reasoningEffort = reasoningEffort;
  let result: Awaited<ReturnType<AppDeps['llm']['chat']>>;
  try {
    result = await deps.llm.chat(llmRequest);
  } catch (err) {
    const message = err instanceof Error ? err.message : 'llm_failed';
    await finishApiCall(apiCalls, apiCtx, {
      provider: llmVendor,
      operation,
      userId: user.userId,
      userEmail: await resolveUserEmail(deps.store, user.userId),
      meetingId: body.data.meetingId,
      channel,
      status: 'error',
      httpStatus: 502,
      errorCode: message,
      metadata: { model },
    });
    // Return a clean upstream-error response instead of letting the request
    // crash with an unhandled TypeError (the AI upstream stalling must not take
    // down the API request handler). The desktop maps this to a retry prompt.
    return c.json({ error: 'llm_upstream_failed', reason: message }, 502);
  }

  let costUsd = llmCostUsd(result.inTokens, result.outTokens, inRate, outRate);
  if (costUsd === 0 && (result.inTokens > 0 || result.outTokens > 0)) {
    costUsd = AI_CREDIT_USD;
  }
  const event: UsageEvent = {
    clientEventId: randomUUID(),
    userId: user.userId,
    kind:
      kind === 'recap'
        ? 'recap.complete'
        : kind === 'chat_cross'
          ? 'chat.cross_meeting.complete'
          : 'chat.complete',
    meetingId: body.data.meetingId,
    inTokens: result.inTokens,
    outTokens: result.outTokens,
    estCostUsd: costUsd,
    createdAt: now(),
    // Legacy `provider` stays on the closed enum for existing consumers; the open
    // vendorId + capability fields carry the routed attribution (LUM-0043).
    metadata: {
      provider: 'assemblyai',
      vendorId: llmVendor,
      capability: llmCapability,
      channel,
      model,
    },
  };
  const [enriched] = await enrichUsageEventsForIngest(deps.store, user.userId, [event]);
  await deps.store.recordUsageEvents(user.userId, [enriched ?? event]);

  await finishApiCall(apiCalls, apiCtx, {
    provider: llmVendor,
    operation,
    userId: user.userId,
    userEmail: await resolveUserEmail(deps.store, user.userId),
    meetingId: body.data.meetingId,
    channel,
    status: 'ok',
    httpStatus: 200,
    inTokens: result.inTokens,
    outTokens: result.outTokens,
    estCostUsd: costUsd,
    metadata: { model },
  });

  return c.json({
    content: result.content,
    usage: { inTokens: result.inTokens, outTokens: result.outTokens },
    // Pass the provider's stop reason through so the desktop guard can tell a
    // length cut-off from a grounding failure. Omitted when the gateway did not
    // report one — the desktop treats a missing value as "unknown", never as
    // "stop" (LUM-0143 fix-order item 1).
    ...(result.finishReason ? { finishReason: result.finishReason } : {}),
  });
}
