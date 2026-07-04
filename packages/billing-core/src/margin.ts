/**
 * Plan margin math used by the dashboard pricing tools and the drift-impact
 * analysis. "Net" everywhere means revenue after payment-processor fees.
 */

export interface PaymentFee {
  /** Fractional rate, e.g. 0.05 for Paddle's ~5% MoR fee. */
  rate: number;
  /** Fixed per-transaction fee in USD, e.g. 0.5. */
  fixedUsd: number;
}

/** Default Paddle Merchant-of-Record fee assumption (refine from statements). */
export const PADDLE_FEE: PaymentFee = { rate: 0.05, fixedUsd: 0.5 };

export function paymentFeeUsd(priceUsd: number, fee: PaymentFee): number {
  if (priceUsd < 0) throw new RangeError('priceUsd must be >= 0');
  return priceUsd * fee.rate + fee.fixedUsd;
}

export function netRevenueUsd(priceUsd: number, fee: PaymentFee): number {
  return Math.max(0, priceUsd - paymentFeeUsd(priceUsd, fee));
}

export interface MarginInput {
  priceUsd: number;
  /** Variable vendor COGS at the utilization level being analysed. */
  cogsUsd: number;
  fee?: PaymentFee;
}

export interface MarginResult {
  netRevenueUsd: number;
  cogsUsd: number;
  grossProfitUsd: number;
  /** Gross margin as a fraction of net revenue (0..1); 0 when net revenue is 0. */
  grossMarginFraction: number;
}

export function computeMargin(input: MarginInput): MarginResult {
  const fee = input.fee ?? PADDLE_FEE;
  const net = netRevenueUsd(input.priceUsd, fee);
  const grossProfit = net - input.cogsUsd;
  return {
    netRevenueUsd: net,
    cogsUsd: input.cogsUsd,
    grossProfitUsd: grossProfit,
    grossMarginFraction: net > 0 ? grossProfit / net : 0,
  };
}

/**
 * Hours of audio a plan can fund (on variable STT COGS only) before it stops
 * being profitable — the sanity check behind "included hours + overage".
 */
export function breakEvenHours(input: {
  priceUsd: number;
  blendedCostPerMinuteUsd: number;
  fee?: PaymentFee;
}): number {
  const fee = input.fee ?? PADDLE_FEE;
  if (input.blendedCostPerMinuteUsd <= 0) return Number.POSITIVE_INFINITY;
  const net = netRevenueUsd(input.priceUsd, fee);
  return net / (60 * input.blendedCostPerMinuteUsd);
}
