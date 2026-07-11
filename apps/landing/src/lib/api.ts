import { type PricingCardVM, buildPricingCards } from '@lumen/pricing-presentation';
import type {
  AccountSummaryResponse,
  PlanRevision,
  PortalSessionRequest,
} from '@lumen/shared-contracts';

const API_BASE = import.meta.env.VITE_LUMEN_API_URL ?? 'http://127.0.0.1:8787';

export async function fetchPublicPlans(): Promise<PlanRevision[]> {
  try {
    const res = await fetch(`${API_BASE}/plans`);
    if (!res.ok) throw new Error(String(res.status));
    const body = (await res.json()) as { plans: PlanRevision[] };
    return body.plans;
  } catch {
    const { DEFAULT_PLAN_REVISIONS } = await import('@lumen/billing-core');
    return DEFAULT_PLAN_REVISIONS.filter((p) => p.isPublic);
  }
}

export function toPricingCards(plans: PlanRevision[]): PricingCardVM[] {
  return buildPricingCards(plans);
}

export interface CheckoutConfig {
  paddleClientToken: string | null;
  paddleEnvironment: 'sandbox' | 'production';
  defaultCheckoutUrl: string;
  prices: Array<{ planSlug: string; revisionId: string; paddlePriceId: string | null }>;
}

export async function fetchCheckoutConfig(): Promise<CheckoutConfig> {
  const res = await fetch(`${API_BASE}/billing/checkout-config`);
  if (!res.ok) throw new Error(`checkout-config HTTP ${res.status}`);
  return res.json() as Promise<CheckoutConfig>;
}

async function sha256Hex(input: string): Promise<string> {
  const bytes = new TextEncoder().encode(input);
  const digest = await crypto.subtle.digest('SHA-256', bytes);
  return [...new Uint8Array(digest)].map((b) => b.toString(16).padStart(2, '0')).join('');
}

async function deviceFingerprint(): Promise<string> {
  const key = 'lumen_device_fp';
  const traits = [
    navigator.userAgent,
    navigator.language,
    Intl.DateTimeFormat().resolvedOptions().timeZone,
    `${screen.width}x${screen.height}x${screen.colorDepth}`,
  ].join('|');
  try {
    let fp = localStorage.getItem(key);
    if (!fp) {
      fp = crypto.randomUUID();
      localStorage.setItem(key, fp);
    }
    return `web_${await sha256Hex(`${fp}|${traits}`)}`;
  } catch {
    return `web_${await sha256Hex(`anonymous|${traits}`)}`;
  }
}

export async function claimTrial(
  accessToken: string
): Promise<{ ok: true; minutes: number; aiCredits: number } | { ok: false; reason: string }> {
  const res = await fetch(`${API_BASE}/trial/claim`, {
    method: 'POST',
    headers: {
      authorization: `Bearer ${accessToken}`,
      'content-type': 'application/json',
    },
    body: JSON.stringify({ deviceFingerprint: await deviceFingerprint() }),
  });
  const body = (await res.json()) as {
    ok?: boolean;
    minutes?: number;
    aiCredits?: number;
    error?: string;
    reason?: string;
  };
  if (!res.ok) {
    return { ok: false, reason: body.error ?? body.reason ?? `HTTP ${res.status}` };
  }
  if (body.ok === true && typeof body.minutes === 'number' && typeof body.aiCredits === 'number') {
    return { ok: true, minutes: body.minutes, aiCredits: body.aiCredits };
  }
  return { ok: false, reason: body.reason ?? 'claim_failed' };
}

export async function fetchAccount(accessToken: string): Promise<AccountSummaryResponse> {
  const res = await fetch(`${API_BASE}/me/account`, {
    headers: { authorization: `Bearer ${accessToken}` },
  });
  if (!res.ok) throw new Error(`account HTTP ${res.status}`);
  return res.json() as Promise<AccountSummaryResponse>;
}

/** GDPR data-portability export of the caller's cloud-held data (LUM-0041). */
export async function fetchMyExport(accessToken: string): Promise<Record<string, unknown>> {
  const res = await fetch(`${API_BASE}/me/export`, {
    headers: { authorization: `Bearer ${accessToken}` },
  });
  if (!res.ok) throw new Error(`export HTTP ${res.status}`);
  return res.json() as Promise<Record<string, unknown>>;
}

export async function createPortalSession(
  accessToken: string,
  intent: PortalSessionRequest['intent']
): Promise<{ url: string; intent: PortalSessionRequest['intent'] }> {
  const res = await fetch(`${API_BASE}/billing/portal-session`, {
    method: 'POST',
    headers: {
      authorization: `Bearer ${accessToken}`,
      'content-type': 'application/json',
    },
    body: JSON.stringify({ intent }),
  });
  const body = (await res.json()) as { url?: string; error?: string };
  if (!res.ok) throw new Error(body.error ?? `portal HTTP ${res.status}`);
  if (!body.url) throw new Error('portal_missing_url');
  return { url: body.url, intent };
}

export async function syncCheckout(
  accessToken: string,
  transactionId: string
): Promise<{ ok: true } | { ok: false; reason: string }> {
  const res = await fetch(`${API_BASE}/billing/sync-checkout`, {
    method: 'POST',
    headers: {
      authorization: `Bearer ${accessToken}`,
      'content-type': 'application/json',
    },
    body: JSON.stringify({ transactionId }),
  });
  const body = (await res.json()) as { ok?: boolean; error?: string };
  if (!res.ok) return { ok: false, reason: body.error ?? `sync HTTP ${res.status}` };
  return { ok: true };
}

export async function fetchBillingStatus(
  accessToken: string
): Promise<{ active: boolean; planSlug: string; status: string; hasSubscription: boolean }> {
  const res = await fetch(`${API_BASE}/me/billing-status`, {
    headers: { authorization: `Bearer ${accessToken}` },
  });
  if (!res.ok) throw new Error(`billing-status HTTP ${res.status}`);
  return res.json() as Promise<{
    active: boolean;
    planSlug: string;
    status: string;
    hasSubscription: boolean;
  }>;
}

export { API_BASE };
