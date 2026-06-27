import type {
  PlanStudioSuggestion,
  RateCardComparisonRow,
  VendorPriceObservation,
} from '@lumen/billing-core';
import type {
  AdminRevenueReport,
  AdminUsageAdjustmentRequest,
  AdminUsageAdjustmentResponse,
  AuditLogEntry,
  BillingTransaction,
  PlanRevision,
  PricingAlert,
  PricingMonitorStatus,
  ProviderRateCard,
  Subscription,
  TrialGrant,
  UsageAdjustmentTotals,
  UsageRollup,
} from '@lumen/shared-contracts';

export interface GlobalConfigDefaults {
  recapModel?: string;
  chatModel?: string;
  maxSpeakers?: number;
  speakerThreshold?: number;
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

async function adminPut<T>(path: string, body: unknown): Promise<T> {
  const res = await fetch(`${API_BASE}${path}`, {
    method: 'PUT',
    headers: adminHeaders(),
    body: JSON.stringify(body),
  });
  if (!res.ok) throw new Error(`${path} HTTP ${res.status}`);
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
  if (!res.ok) throw new Error(`${path} HTTP ${res.status}`);
  return res.json() as Promise<T>;
}

export interface AdminOverview {
  plans: { total: number; public: number };
  subscribers: { total: number; active: number; trialing: number };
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
};

export function approvePricingAlert(id: string) {
  return adminPost<{ ok: true }>(`/admin/pricing-alerts/${id}/approve`);
}

export function dismissPricingAlert(id: string) {
  return adminPost<{ ok: true }>(`/admin/pricing-alerts/${id}/dismiss`);
}

export function updateGlobalConfig(defaults: GlobalConfigDefaults) {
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

export function adjustUserUsage(userId: string, body: AdminUsageAdjustmentRequest) {
  return adminPost<AdminUsageAdjustmentResponse>(
    `/admin/users/${encodeURIComponent(userId)}/usage-adjustment`,
    body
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

export function deletePricingAlert(id: string) {
  return adminDelete(`/admin/pricing-alerts/${encodeURIComponent(id)}`);
}

export function resetGlobalConfig() {
  return adminDelete('/admin/config');
}

export { API_BASE };
