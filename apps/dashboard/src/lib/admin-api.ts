import type {
  PlanStudioSuggestion,
  RateCardComparisonRow,
  UtilizationMarginRow,
  VendorPriceObservation,
} from '@lumen/billing-core';
import type {
  AdminRevenueReport,
  AdminUsageAdjustmentRequest,
  AdminUsageAdjustmentResponse,
  AdvanceConfigRolloutRequest,
  ApiCallLogEntry,
  ApiCallLogSummary,
  AuditLogEntry,
  BillingTransaction,
  BulkUserConfigOverrideRequest,
  Capability,
  ConfigRolloutJob,
  CreateConfigRolloutRequest,
  CreateLiveRateCardRequest,
  EffectiveManagedConfig,
  ManualSpeechmaticsPortalSnapshotRequest,
  ManualVendorSnapshotRequest,
  PlanRevision,
  PlanTechnicalProfileUpdate,
  PricingAlert,
  PricingMonitorStatus,
  ProviderRateCard,
  RoutingPolicyChange,
  Subscription,
  TrialGrant,
  UpdateGlobalConfigRequest,
  UsageAdjustmentTotals,
  UsageRollup,
  UserConfigOverrideRequest,
  Vendor,
  VendorChangeSideEffectPreview,
  VendorId,
  VendorRoutingPolicy,
  VendorUsageSummaryExtended,
} from '@lumen/shared-contracts';

export interface GlobalConfigDefaults {
  recapModel?: string;
  chatModel?: string;
  maxSpeakers?: number;
  speakerThreshold?: number;
  acousticMatchThreshold?: number;
  localContextAdvanceMs?: number;
  speakerIdentitySource?: 'vendor' | 'local';
  sonioxEndpointing?: {
    enabled: boolean;
    latencyAdjustmentLevel: number;
    sensitivity: number;
    maxDelayMs: number;
  };
  postMeetingBatchEnabled?: boolean;
}

const API_BASE = import.meta.env.VITE_LUMEN_API_URL ?? 'http://127.0.0.1:8787';
let accessToken = import.meta.env.VITE_LUMEN_ADMIN_TOKEN ?? 'tok-admin';

export function setAdminAccessToken(token: string) {
  accessToken = token;
}

function adminHeaders(): HeadersInit {
  return {
    authorization: `Bearer ${accessToken}`,
    'content-type': 'application/json',
  };
}

async function adminGet<T>(path: string, signal?: AbortSignal): Promise<T> {
  let res: Response;
  try {
    const init: RequestInit = { headers: adminHeaders() };
    if (signal) init.signal = signal;
    res = await fetch(`${API_BASE}${path}`, init);
  } catch {
    if (signal?.aborted) throw new DOMException('Request aborted', 'AbortError');
    throw new Error(
      `Cannot reach API at ${API_BASE}. Start pnpm dev:cloud and ensure the API is listening on port 8787.`
    );
  }
  if (!res.ok) throw new Error(`${path} HTTP ${res.status}`);
  return res.json() as Promise<T>;
}

/** API readiness (LUM-0022). Public `/health` — no auth; tolerant of the 503 the
 * endpoint returns when degraded (the body is still valid JSON to render). */
export interface ApiHealth {
  status: string;
  requestId?: string;
  components: Record<string, string>;
}

export async function fetchHealth(signal?: AbortSignal): Promise<ApiHealth> {
  let res: Response;
  try {
    const init: RequestInit = {};
    if (signal) init.signal = signal;
    res = await fetch(`${API_BASE}/health`, init);
  } catch {
    if (signal?.aborted) throw new DOMException('Request aborted', 'AbortError');
    throw new Error(`Cannot reach API at ${API_BASE}`);
  }
  return res.json() as Promise<ApiHealth>;
}

export function describeAdminApiError(
  path: string,
  status: number,
  body: {
    error?: string;
    message?: string;
    provider?: string;
    sku?: string;
    missingUnits?: string[];
  } | null
): string {
  if (body?.error === 'llm_rate_card_missing') {
    const units = (body.missingUnits ?? [])
      .map((unit) =>
        unit === 'mtok_in' ? 'input-token' : unit === 'mtok_out' ? 'output-token' : unit
      )
      .join(' and ');
    const target = [body.provider, body.sku].filter(Boolean).join(' / ');
    return `Cannot activate this model: add the missing ${units || 'token'} rate card${units.includes(' and ') ? 's' : ''} for ${target || 'the routed provider'}.`;
  }
  return body?.message ?? body?.error ?? `${path} HTTP ${status}`;
}

async function adminPut<T>(path: string, body: unknown): Promise<T> {
  const res = await fetch(`${API_BASE}${path}`, {
    method: 'PUT',
    headers: adminHeaders(),
    body: JSON.stringify(body),
  });
  if (!res.ok) {
    let detail: Parameters<typeof describeAdminApiError>[2] = null;
    try {
      detail = (await res.json()) as NonNullable<typeof detail>;
    } catch {
      // Preserve the stable HTTP fallback for non-JSON upstreams.
    }
    throw new Error(describeAdminApiError(path, res.status, detail));
  }
  return res.json() as Promise<T>;
}

async function adminPatch<T>(path: string, body: unknown): Promise<T> {
  const res = await fetch(`${API_BASE}${path}`, {
    method: 'PATCH',
    headers: adminHeaders(),
    body: JSON.stringify(body),
  });
  if (!res.ok) {
    let message = `${path} HTTP ${res.status}`;
    try {
      const err = (await res.json()) as { message?: string; error?: string };
      if (err.message) message = err.message;
      else if (err.error) message = err.error;
    } catch {
      /* ignore non-json body */
    }
    throw new Error(message);
  }
  return res.json() as Promise<T>;
}

async function adminDelete(path: string): Promise<void> {
  const res = await fetch(`${API_BASE}${path}`, {
    method: 'DELETE',
    headers: adminHeaders(),
  });
  if (!res.ok) throw new Error(`${path} HTTP ${res.status}`);
}
async function adminPost<T>(path: string, body?: unknown): Promise<T> {
  const init: RequestInit = {
    method: 'POST',
    headers: adminHeaders(),
  };
  if (body !== undefined) init.body = JSON.stringify(body);
  let res: Response;
  try {
    res = await fetch(`${API_BASE}${path}`, init);
  } catch {
    throw new Error(
      `Cannot reach API at ${API_BASE}. Start pnpm dev:cloud and ensure the API is listening on port 8787.`
    );
  }
  if (!res.ok) {
    let message = `${path} HTTP ${res.status}`;
    try {
      const err = (await res.json()) as { message?: string; error?: string };
      if (err.message) message = err.message;
      else if (err.error) message = err.error;
    } catch {
      /* ignore non-json body */
    }
    throw new Error(message);
  }
  return res.json() as Promise<T>;
}

export interface AdminOverview {
  /** Admin-only storage identity. It deliberately carries no topology details. */
  storeBackend: 'postgres' | 'memory' | 'unknown';
  plans: { total: number; public: number };
  subscribers: { total: number; active: number; trialing: number };
  /**
   * Authoritative subscriber count per plan-revision id, computed server-side
   * over ALL subscriptions. Use this instead of counting the `/admin/users`
   * page (capped at 100) so plan distribution stays correct past 100 users.
   */
  planDistribution: Record<string, number>;
  pricing: {
    pendingAlerts: number;
    lastRunAt: number | null;
    intervalMs: number;
  };
  rateCards: number;
}

export interface AdminUserRow {
  userId: string;
  email: string | null;
  status: 'active' | 'suspended' | 'deleted';
  /** Admin-granted bring-your-own-key permission (own-key mode). Default false. */
  byokEnabled: boolean;
  subscription: Subscription | null;
  trial: TrialGrant | null;
  usage: UsageRollup;
  usageAdjustments: UsageAdjustmentTotals;
  activeSessions: number;
  plan: PlanRevision | null;
}

export interface AdminDashboardData {
  overview: AdminOverview;
  plans: PlanRevision[];
  rateCards: ProviderRateCard[];
  alerts: PricingAlert[];
  monitor: PricingMonitorStatus;
  users: AdminUserRow[];
  config: GlobalConfigDefaults;
  audit: AuditLogEntry[];
}

export async function fetchAdminDashboard(signal?: AbortSignal): Promise<AdminDashboardData> {
  const [overview, plansRes, cardsRes, inboxRes, usersRes, configRes, auditRes] = await Promise.all(
    [
      adminGet<AdminOverview>('/admin/overview', signal),
      adminGet<{ plans: PlanRevision[] }>('/admin/plans', signal),
      adminGet<{ rateCards: ProviderRateCard[] }>('/admin/rate-cards', signal),
      adminGet<{ alerts: PricingAlert[]; monitor: PricingMonitorStatus }>(
        '/admin/pricing-alerts',
        signal
      ),
      adminGet<{ users: AdminUserRow[] }>('/admin/users', signal),
      adminGet<{ defaults: GlobalConfigDefaults }>('/admin/config', signal),
      adminGet<{ entries: AuditLogEntry[] }>('/admin/audit', signal),
    ]
  );
  return {
    overview,
    plans: plansRes.plans,
    rateCards: cardsRes.rateCards,
    alerts: inboxRes.alerts,
    monitor: inboxRes.monitor,
    users: usersRes.users,
    config: configRes.defaults,
    audit: auditRes.entries,
  };
}

export function runPricingMonitorNow() {
  return adminPost<{
    checkedAt: number;
    referenceSource: string;
    cardsChecked: number;
    newAlerts: PricingAlert[];
    pendingTotal: number;
    report: RateCardComparisonRow[];
  }>('/admin/pricing-monitor/run');
}

export function fetchPricingMonitorReport() {
  return adminGet<{ referenceSource: string; report: RateCardComparisonRow[] }>(
    '/admin/pricing-monitor/report'
  );
}

export function fetchPlanStudio(targetMargin = 0.55) {
  return adminGet<PlanStudioData>(
    `/admin/plan-studio?targetMargin=${encodeURIComponent(String(targetMargin))}`
  );
}

export type PlanStudioData = {
  targetMarginFraction: number;
  suggestions: PlanStudioSuggestion[];
  vendorCatalogue: VendorPriceObservation[];
  utilizationMargins: UtilizationMarginRow[];
};

export function approvePricingAlert(id: string) {
  return adminPost<{ ok: true }>(`/admin/pricing-alerts/${id}/approve`);
}

export function dismissPricingAlert(id: string) {
  return adminPost<{ ok: true }>(`/admin/pricing-alerts/${id}/dismiss`);
}

export function updateGlobalConfig(defaults: UpdateGlobalConfigRequest) {
  return adminPut<{ defaults: GlobalConfigDefaults }>('/admin/config', defaults);
}

export function createPlanRevision(body: {
  baseRevisionId: string;
  planSlug?: string;
  displayName?: string;
  priceUsd?: number;
  includedMinutes?: number;
  aiCredits?: number;
  overageUsdPerHour?: number;
  isPublic?: boolean;
  paddlePriceId?: string | null;
  technical?: PlanTechnicalProfileUpdate;
}) {
  return adminPost<{ revision: PlanRevision }>('/admin/plans/revisions', body);
}

export function updatePlanRevision(
  id: string,
  body: {
    displayName?: string;
    priceUsd?: number;
    includedMinutes?: number;
    aiCredits?: number;
    overageUsdPerHour?: number;
    isPublic?: boolean;
    paddlePriceId?: string | null;
    technical?: PlanTechnicalProfileUpdate;
  }
) {
  return adminPatch<{ revision: PlanRevision; subscriberCount: number }>(
    `/admin/plans/revisions/${encodeURIComponent(id)}`,
    body
  );
}

export function setUserStatus(userId: string, status: 'active' | 'suspended' | 'deleted') {
  return adminPatch<{ ok: true }>(`/admin/users/${encodeURIComponent(userId)}/status`, { status });
}

export function setUserByokEnabled(userId: string, enabled: boolean) {
  return adminPatch<{ ok: true }>(`/admin/users/${encodeURIComponent(userId)}/byok`, { enabled });
}

export function adjustUserUsage(userId: string, body: AdminUsageAdjustmentRequest) {
  return adminPost<AdminUsageAdjustmentResponse>(
    `/admin/users/${encodeURIComponent(userId)}/usage-adjustment`,
    body
  );
}

export function fetchUserConfigOverride(userId: string) {
  return adminGet<{ override: UserConfigOverrideRequest | null }>(
    `/admin/users/${encodeURIComponent(userId)}/config-override`
  );
}

export function fetchUserEffectiveConfig(userId: string) {
  return adminGet<{ config: EffectiveManagedConfig }>(
    `/admin/users/${encodeURIComponent(userId)}/effective-config`
  );
}

export function setUserConfigOverride(userId: string, body: UserConfigOverrideRequest) {
  return adminPut<{ ok: true; override: UserConfigOverrideRequest }>(
    `/admin/users/${encodeURIComponent(userId)}/config-override`,
    body
  );
}

export function clearUserConfigOverride(userId: string) {
  return adminDelete(`/admin/users/${encodeURIComponent(userId)}/config-override`);
}

export function bulkSetUserConfigOverride(body: BulkUserConfigOverrideRequest) {
  return adminPost<{ ok: true; updatedCount: number; userIds: string[] }>(
    '/admin/users/config-override/bulk',
    body
  );
}

import { type VendorUsageQueryParams, vendorUsageQueryString } from './vendor-period.js';

export function fetchVendorUsage(params: VendorUsageQueryParams = {}) {
  return adminGet<VendorUsageSummaryExtended>(
    `/admin/vendor-usage${vendorUsageQueryString(params)}`
  );
}

// Vendor routing (LUM-0043). RoutingSummaryRow lives in @lumen/ai-providers (a
// backend package); we mirror its display shape here so the dashboard bundle does
// not pull the provider package in.
export interface RoutingSummaryRow {
  capability: Capability;
  enabled: boolean;
  primaryVendorId: VendorId;
  primaryActive: boolean;
  fallbackVendorIds: VendorId[];
  selectorCount: number;
  hasBengaliSelector: boolean;
  /** Active gradual rollout for this capability, if any (LUM-0043). */
  canary?: { vendorId: VendorId; percent: number } | null;
}

export interface AdminVendorsResponse {
  vendors: Vendor[];
  routing: RoutingSummaryRow[];
  policyVersion: number;
  policyState: 'valid' | 'invalid';
  policyProblems: string[];
}

export function fetchVendors(signal?: AbortSignal) {
  return adminGet<AdminVendorsResponse>('/admin/vendors', signal);
}

export function fetchRoutingPolicy(signal?: AbortSignal) {
  return adminGet<RoutingPolicyReadResponse>('/admin/routing-policy', signal);
}

export type RoutingPolicyReadResponse =
  | {
      state: 'valid';
      revision: number;
      policy: VendorRoutingPolicy;
      problems: [];
      suggestedReplacement: null;
    }
  | {
      state: 'invalid';
      revision: number;
      policy: null;
      problems: string[];
      suggestedReplacement: VendorRoutingPolicy;
    };

export interface RetentionCategoryStatus {
  key: string;
  label: string;
  retentionDays: number;
  cutoff: number;
  expiredCount: number | null;
}
export interface RetentionStatusResponse {
  asOf: number;
  categories: RetentionCategoryStatus[];
}

/** Data-retention visibility (LUM-0041): windows + how many rows are past them. */
export function fetchRetentionStatus(signal?: AbortSignal) {
  return adminGet<RetentionStatusResponse>('/admin/retention-status', signal);
}

export type RoutingPolicyConflict = {
  ok: false;
  kind: 'conflict';
  expectedVersion: number;
  currentVersion: number;
  message: string;
};

export type RoutingPolicyValidationFailure = {
  ok: false;
  kind: 'validation';
  problems: string[];
};

export async function previewRoutingPolicy(
  expectedVersion: number,
  mode: 'update' | 'repair',
  policy: VendorRoutingPolicy
) {
  return fetch(`${API_BASE}/admin/routing-policy/preview`, {
    method: 'POST',
    headers: adminHeaders(),
    body: JSON.stringify({ expectedVersion, mode, policy }),
  }).then(
    async (
      res
    ): Promise<
      | {
          ok: true;
          policy: VendorRoutingPolicy;
          changes: RoutingPolicyChange[];
          previews: VendorChangeSideEffectPreview[];
        }
      | RoutingPolicyConflict
      | RoutingPolicyValidationFailure
    > => {
      if (res.status === 409) {
        const body = (await res.json()) as {
          currentVersion?: number;
          message?: string;
          detail?: string;
        };
        return {
          ok: false,
          kind: 'conflict',
          expectedVersion,
          currentVersion: body.currentVersion ?? expectedVersion,
          message: body.detail ?? body.message ?? 'The routing policy changed.',
        };
      }
      if (res.status === 422) {
        const body = (await res.json()) as { problems?: string[] };
        return {
          ok: false,
          kind: 'validation',
          problems: body.problems ?? ['invalid routing policy'],
        };
      }
      if (!res.ok) throw new Error(`/admin/routing-policy/preview HTTP ${res.status}`);
      const body = (await res.json()) as {
        policy: VendorRoutingPolicy;
        changes: RoutingPolicyChange[];
        previews: VendorChangeSideEffectPreview[];
      };
      return { ok: true, ...body };
    }
  );
}

export type PutRoutingPolicyResult =
  | {
      ok: true;
      policyVersion: number;
      policy: VendorRoutingPolicy;
      changes: RoutingPolicyChange[];
    }
  | RoutingPolicyConflict
  | RoutingPolicyValidationFailure;

/**
 * PUT the routing policy. Returns a discriminated result so the editor can show
 * the 422 validation problems inline instead of a generic thrown error.
 */
export async function putRoutingPolicy(
  expectedVersion: number,
  mode: 'update' | 'repair',
  policy: VendorRoutingPolicy
): Promise<PutRoutingPolicyResult> {
  const res = await fetch(`${API_BASE}/admin/routing-policy`, {
    method: 'PUT',
    headers: adminHeaders(),
    body: JSON.stringify({ expectedVersion, mode, policy }),
  });
  if (res.status === 409) {
    const body = (await res.json()) as {
      currentVersion?: number;
      message?: string;
      detail?: string;
    };
    return {
      ok: false,
      kind: 'conflict',
      expectedVersion,
      currentVersion: body.currentVersion ?? expectedVersion,
      message: body.detail ?? body.message ?? 'The routing policy changed.',
    };
  }
  if (res.status === 422) {
    const body = (await res.json()) as { problems?: string[] };
    return {
      ok: false,
      kind: 'validation',
      problems: body.problems ?? ['invalid routing policy'],
    };
  }
  if (!res.ok) throw new Error(`/admin/routing-policy HTTP ${res.status}`);
  return res.json() as Promise<Extract<PutRoutingPolicyResult, { ok: true }>>;
}

export function syncSpeechmaticsVendorUsage(params: VendorUsageQueryParams = {}) {
  return adminPost<{
    ok: true;
    snapshot: { id: string; billableSeconds: number | null; reportedCostUsd: number | null };
    summary: VendorUsageSummaryExtended;
  }>(`/admin/vendor-usage/sync${vendorUsageQueryString(params)}`);
}

export function recordAssemblyAiVendorSnapshot(
  body: ManualVendorSnapshotRequest,
  params: VendorUsageQueryParams = {}
) {
  return adminPost<{ ok: true; summary: VendorUsageSummaryExtended }>(
    `/admin/vendor-usage/assemblyai-snapshot${vendorUsageQueryString(params)}`,
    body
  );
}

export function recordSpeechmaticsPortalSnapshot(
  body: ManualSpeechmaticsPortalSnapshotRequest,
  params: VendorUsageQueryParams = {}
) {
  return adminPost<{ ok: true; summary: VendorUsageSummaryExtended }>(
    `/admin/vendor-usage/speechmatics-portal-snapshot${vendorUsageQueryString(params)}`,
    body
  );
}

export interface ApiLogsQueryParams {
  userId?: string;
  userEmail?: string;
  provider?: VendorId;
  operation?: string;
  status?: 'ok' | 'error' | 'blocked';
  meetingId?: string;
  fromMs?: number;
  toMs?: number;
  limit?: number;
  offset?: number;
}

export function apiLogsQueryString(params: ApiLogsQueryParams = {}): string {
  const q = new URLSearchParams();
  if (params.userId) q.set('userId', params.userId);
  if (params.userEmail) q.set('userEmail', params.userEmail);
  if (params.provider) q.set('provider', params.provider);
  if (params.operation) q.set('operation', params.operation);
  if (params.status) q.set('status', params.status);
  if (params.meetingId) q.set('meetingId', params.meetingId);
  if (params.fromMs !== undefined) q.set('from', String(params.fromMs));
  if (params.toMs !== undefined) q.set('to', String(params.toMs));
  if (params.limit !== undefined) q.set('limit', String(params.limit));
  if (params.offset !== undefined) q.set('offset', String(params.offset));
  return q.toString();
}

export function fetchApiLogs(params: ApiLogsQueryParams = {}) {
  const qs = apiLogsQueryString(params);
  return adminGet<{
    entries: ApiCallLogEntry[];
    total: number;
    limit: number;
    offset: number;
    summary: ApiCallLogSummary;
  }>(`/admin/api-logs${qs ? `?${qs}` : ''}`);
}

export function fetchConfigRollouts() {
  return adminGet<{ rollouts: ConfigRolloutJob[] }>('/admin/config-rollouts');
}

export function createConfigRollout(body: CreateConfigRolloutRequest) {
  return adminPost<{ ok: true; rollout: ConfigRolloutJob }>('/admin/config-rollouts', body);
}

export function advanceConfigRollout(id: string, body: AdvanceConfigRolloutRequest = {}) {
  return adminPost<{ ok: true; rollout: ConfigRolloutJob }>(
    `/admin/config-rollouts/${encodeURIComponent(id)}/advance`,
    body
  );
}

export function cancelConfigRollout(id: string) {
  return adminPost<{ ok: true; rollout: ConfigRolloutJob }>(
    `/admin/config-rollouts/${encodeURIComponent(id)}/cancel`
  );
}

export function fetchTransactions(params?: {
  fromMs?: number;
  toMs?: number;
  userId?: string;
  limit?: number;
}) {
  const q = new URLSearchParams();
  if (params?.fromMs !== undefined) q.set('from', String(params.fromMs));
  if (params?.toMs !== undefined) q.set('to', String(params.toMs));
  if (params?.userId) q.set('userId', params.userId);
  if (params?.limit !== undefined) q.set('limit', String(params.limit));
  const suffix = q.toString() ? `?${q.toString()}` : '';
  return adminGet<{ transactions: BillingTransaction[]; total: number }>(
    `/admin/transactions${suffix}`
  );
}

export function fetchUserTransactions(userId: string, params?: { fromMs?: number; toMs?: number }) {
  const q = new URLSearchParams();
  if (params?.fromMs !== undefined) q.set('from', String(params.fromMs));
  if (params?.toMs !== undefined) q.set('to', String(params.toMs));
  const suffix = q.toString() ? `?${q.toString()}` : '';
  return adminGet<{ transactions: BillingTransaction[]; total: number }>(
    `/admin/users/${encodeURIComponent(userId)}/transactions${suffix}`
  );
}

export function fetchRevenueReport(fromMs: number, toMs: number) {
  const q = new URLSearchParams({ from: String(fromMs), to: String(toMs) });
  return adminGet<AdminRevenueReport>(`/admin/revenue?${q.toString()}`);
}

export function deletePlanRevision(id: string) {
  return adminDelete(`/admin/plans/revisions/${encodeURIComponent(id)}`);
}

export function deleteRateCard(id: string) {
  return adminDelete(`/admin/rate-cards/${encodeURIComponent(id)}`);
}

export function createLiveRateCard(body: CreateLiveRateCardRequest) {
  return adminPost<{ card: ProviderRateCard }>('/admin/rate-cards', body);
}

export function deletePricingAlert(id: string) {
  return adminDelete(`/admin/pricing-alerts/${encodeURIComponent(id)}`);
}

export function resetGlobalConfig() {
  return adminDelete('/admin/config');
}

export { API_BASE };
