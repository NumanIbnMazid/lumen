/**
 * Checkout plan validation (LUM-0038). The plan comes from the `?plan=` query param,
 * so a stale/typo'd/hand-edited link can request a plan that doesn't exist. The valid
 * plans are server-driven (`fetchCheckoutConfig().prices`), not a hardcoded list, so we
 * validate against that config rather than guessing.
 */

export type CheckoutPlanStatus = 'trial' | 'known' | 'unknown' | 'pending';

/** Minimal shape of the checkout config this validation needs. */
export interface CheckoutPlanConfig {
  prices: ReadonlyArray<{ planSlug: string }>;
}

/**
 * Classifies the requested `planSlug`:
 * - `trial`   — the free trial (no Paddle price; handled separately).
 * - `pending` — config hasn't loaded yet, so we can't judge (don't show an error).
 * - `known`   — the slug is a real public plan (present in `config.prices`, even if its
 *   Paddle price isn't mapped yet — such plans still appear with a null price id).
 * - `unknown` — config loaded and the slug isn't a real plan → show "unknown plan",
 *   not a checkout for a nonexistent plan.
 */
export function checkoutPlanStatus(
  planSlug: string,
  config: CheckoutPlanConfig | null
): CheckoutPlanStatus {
  if (planSlug === 'trial') return 'trial';
  if (config == null) return 'pending';
  return config.prices.some((p) => p.planSlug === planSlug) ? 'known' : 'unknown';
}
