import { type PricingCardVM, buildPricingCards } from '@lumen/pricing-presentation';
import type { PlanRevision } from '@lumen/shared-contracts';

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
  prices: Array<{ planSlug: string; revisionId: string; paddlePriceId: string | null }>;
}

export async function fetchCheckoutConfig(): Promise<CheckoutConfig> {
  const res = await fetch(`${API_BASE}/billing/checkout-config`);
  if (!res.ok) throw new Error(`checkout-config HTTP ${res.status}`);
  return res.json() as Promise<CheckoutConfig>;
}

function deviceFingerprint(): string {
  const key = 'lumen_device_fp';
  try {
    let fp = localStorage.getItem(key);
    if (!fp) {
      fp = crypto.randomUUID();
      localStorage.setItem(key, fp);
    }
    return fp;
  } catch {
    return 'web-anonymous';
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
    body: JSON.stringify({ deviceFingerprint: deviceFingerprint() }),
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

export { API_BASE };
