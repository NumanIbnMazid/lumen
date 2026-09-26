// @lumen/billing-core — pure pricing, COGS, margin, quota, grandfathering, and
// provider-drift logic. No USD constants live in the authorization path; vendor
// rates are always passed in from ProviderRateCard data.
//
// Rule: keep pure. No HTTP, SQL, or framework imports. Only @lumen/shared-contracts.

export {
  estimateMeetingCogs,
  llmCostUsd,
  sttCostUsd,
  type MeetingCogsBreakdown,
  type MeetingCogsInput,
} from './cogs.js';

export {
  AI_CREDIT_USD,
  creditsForLlmUsage,
  secondsToMinutes,
  usdToCredits,
} from './credits.js';

export {
  breakEvenHours,
  computeMargin,
  netRevenueUsd,
  PADDLE_FEE,
  paymentFeeUsd,
  type MarginInput,
  type MarginResult,
  type PaymentFee,
} from './margin.js';

export {
  canContinueLiveSession,
  canConsumeAiCredits,
  canStartLiveSession,
  checkFeature,
  isSnapshotUsable,
  paidPathCapabilities,
  WARN_FRACTION,
  type EnforcementDecision,
  type EnforcementLevel,
  type PaidPathCapabilityStatus,
  type PaidPathStatusOptions,
} from './quota.js';

export {
  migrationAdvice,
  resolveSubscriptionRevision,
  selectDefaultRevision,
  type MigrationAdvice,
} from './grandfather.js';

export {
  detectDrift,
  estimateRevisionCogsUsd,
  batchSkuForAccuracy,
  liveSkuForAccuracy,
  revisionMarginImpact,
  revisionTechnicalMarginDelta,
  type DetectedDrift,
  type DriftInput,
  type RateLookup,
  type RevisionMarginImpact,
  type VendorForCapability,
} from './drift.js';

export {
  previewMidSubscriptionImpact,
  type BillingInterval,
  type GrandfatheredSub,
  type MidSubscriptionImpactInput,
  type MidSubscriptionImpactPreview,
} from './mid-subscription.js';

export { mergeTechnicalProfile } from './technical-profile.js';

export {
  mergeEffectiveConfig,
  type GlobalConfigDefaults,
  type UserConfigOverride,
} from './config-merge.js';

export {
  DEFAULT_PLAN_REVISIONS,
  MissingRateCardError,
  makeRateLookup,
  SEED_RATE_CARDS,
} from './catalog.js';

export {
  scanRateCardsForDrift,
  vendorPriceLabel,
  VENDOR_PRICING_REFERENCE,
  type VendorPriceObservation,
} from './vendor-pricing.js';

export {
  buildPlanStudioSuggestions,
  buildRateCardComparisons,
  lookupVendorReference,
  suggestMinPriceForMargin,
  type PlanStudioSuggestion,
  type RateCardComparisonRow,
} from './plan-studio.js';

export {
  EMPTY_USAGE_ADJUSTMENT_TOTALS,
  MAX_USAGE_BONUS_CREDITS,
  MAX_USAGE_BONUS_MINUTES,
  effectiveAiCreditsUsed,
  effectiveIncludedCredits,
  effectiveIncludedMinutes,
  effectiveMinutesUsed,
  validateUsageAdjustment,
  type UsageAdjustmentValidationError,
} from './usage-adjustments.js';

export {
  buildRevenueReport,
  computeMrrUsd,
  estimatePaddleFeeNet,
  type BuildRevenueReportInput,
  type PlanPriceMeta,
  type RevenueReportComputed,
} from './finance-report.js';

export {
  DEFAULT_UTILIZATION_FRACTIONS,
  buildUtilizationMarginRows,
  estimateRevisionCogsAtUtilization,
  utilizationMarginBandsForRevision,
  type UtilizationFraction,
  type UtilizationMarginRow,
} from './utilization-margin.js';

export {
  previewVendorChangeSideEffects,
  type VendorChangePreviewInput,
} from './vendor-change.js';
