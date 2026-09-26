// @lumen/shared-contracts — the single source of truth for the cloud control
// plane data shapes (plans, entitlements, managed config, usage, providers).
// Consumed directly by apps/api, apps/dashboard, apps/landing, and mirrored
// into the desktop Rust host so the client and server never drift.
//
// Rule: keep this package pure (zod only). No HTTP, SQL, or framework imports.

export {
  ACCURACY_MODES,
  AccuracyMode,
  BILLING_INTERVALS,
  BillingInterval,
  Count,
  EpochMs,
  SPEECHMATICS_BATCH_REGIONS,
  SPEECHMATICS_REALTIME_HOSTS,
  SPEECHMATICS_REALTIME_REGIONS,
  SPEECHMATICS_REGIONS,
  SpeechmaticsRegion,
  TRANSCRIPT_LATENCY_MODES,
  TranscriptLatencyMode,
  UsdAmount,
} from './primitives.js';

export {
  AccuracyFieldPolicy,
  DEFAULT_SONIOX_ENDPOINTING,
  EffectiveManagedConfig,
  LatencyFieldPolicy,
  RegionFieldPolicy,
  SonioxEndpointing,
} from './config.js';

export {
  PlanFeatureFlags,
  PlanRevision,
  PlanTechnicalProfile,
} from './plans.js';

export {
  SUBSCRIPTION_STATUSES,
  Subscription,
  SubscriptionStatus,
  TrialGrant,
} from './subscription.js';

export {
  USAGE_EVENT_KINDS,
  UsageEvent,
  UsageEventKind,
  UsageEventMetadata,
  UsageIngestRequest,
  UsageRollup,
} from './usage.js';

export {
  PRICING_ALERT_STATUSES,
  PricingAlert,
  PricingAlertStatus,
  PricingMonitorStatus,
  Provider,
  PROVIDERS,
  ProviderRateCard,
  RateUnit,
} from './providers.js';

export {
  CAPABILITIES,
  Capability,
  CapabilityRoute,
  KNOWN_VENDOR_IDS,
  VENDOR_AUTH_MODES,
  VENDOR_ROUTE_SELECTOR_KINDS,
  VENDOR_STATUSES,
  Vendor,
  VendorAuthMode,
  VendorChangeSideEffectPreview,
  VendorId,
  VendorRouteSelector,
  VendorRouteSelectorKind,
  VendorRoutingPolicy,
  VendorStatus,
} from './vendor-routing.js';
export type { RoutingPolicyChange } from './vendor-routing.js';

export {
  EntitlementSnapshot,
  SignedConfig,
  SignedEntitlement,
  signedEnvelope,
} from './entitlements.js';

export { AuditLogEntry } from './audit.js';
export {
  ERROR_ACTIONS,
  ERROR_CATEGORIES,
  ERROR_CODES,
  ERROR_CODE_PREFIX_BY_CATEGORY,
  ErrorAction,
  ErrorCategory,
  LumenErrorCode,
  SafeError,
  describeError,
  isKnownErrorCode,
  toSafeError,
  type ErrorDescriptor,
  type KnownErrorCode,
} from './errors.js';
export {
  REPORT_SURFACES,
  ProblemReport,
  ReportSurface,
  buildProblemReport,
} from './problem-report.js';
export {
  PAID_PATH_CAPABILITIES,
  PaidPathCapabilityKey,
  PaidPathCapabilityStatus,
  PaidPathLevel,
  PaidPathStatus,
} from './paid-path-status.js';
export {
  SpeakerCorrection,
  SpeakerCorrectionConflict,
  SpeakerCorrectionListResponse,
  SpeakerCorrectionSyncRequest,
  SpeakerCorrectionSyncResponse,
  SpeakerCorrectionWrite,
} from './speaker-correction.js';
export {
  NamedSpeaker,
  NamedSpeakerConflict,
  NamedSpeakerListResponse,
  NamedSpeakerSyncRequest,
  NamedSpeakerSyncResponse,
  NamedSpeakerWrite,
} from './named-speaker.js';
export {
  ANNOTATION_KINDS,
  AnnotationAnchor,
  AnnotationConflict,
  AnnotationKind,
  AnnotationListResponse,
  AnnotationSyncRequest,
  AnnotationSyncResponse,
  TranscriptAnnotation,
  TranscriptAnnotationWrite,
} from './transcript-annotation.js';
export {
  API_CALL_OPERATIONS,
  API_CALL_STATUSES,
  ApiCallLogEntry,
  ApiCallLogListResponse,
  ApiCallLogMetadata,
  ApiCallLogQuery,
  ApiCallLogSummary,
  ApiCallOperation,
  ApiCallStatus,
  ObservabilityRuntimeConfig,
} from './api-call-log.js';
export {
  BILLING_TRANSACTION_KINDS,
  BILLING_TRANSACTION_STATUSES,
  AdminTransactionsQuery,
  AdminTransactionsResponse,
  BillingTransaction,
  BillingTransactionKind,
  BillingTransactionStatus,
} from './billing-transaction.js';
export {
  AdminRevenueReport,
  AdminRevenueReportQuery,
  RevenueMonthBreakdownRow,
  RevenuePlanBreakdownRow,
  RevenueUsageSupportSummary,
} from './finance-report.js';
export { APP_USER_STATUSES, AppUser, AppUserStatus } from './app-user.js';
export { LiveGrant } from './live-provisioning.js';
export {
  CheckoutConfigResponse,
  CreateLiveRateCardRequest,
  CreatePlanRevisionRequest,
  PlanTechnicalProfileUpdate,
  PublicPlansResponse,
  TrialClaimRequest,
  UpdatePlanRevisionRequest,
  UpdateGlobalConfigRequest,
  UpdateUserStatusRequest,
  UpdateUserByokRequest,
  UserConfigOverrideRequest,
  BulkUserConfigOverrideRequest,
  BulkUserConfigOverrideResponse,
  VendorUsageSummary,
  VendorUsageKindBreakdown,
  VendorUsageProviderSummary,
  VendorBillingCycleRow,
  USAGE_ADJUSTMENT_DIRECTIONS,
  UsageAdjustmentDirection,
  UsageAdjustmentTotals,
  UsageAdminAdjustment,
  AdminUsageAdjustmentRequest,
  AdminUsageAdjustmentResponse,
} from './admin.js';

export {
  VendorReconciliationRow,
  VendorBillingSnapshot,
  ManualVendorSnapshotRequest,
  ManualSpeechmaticsPortalSnapshotRequest,
  VendorUsageSummaryExtended,
  VendorUsageBreakdownRow,
  VendorCostSummary,
  SpeechmaticsUsageChannel,
  SPEECHMATICS_USAGE_CHANNELS,
  SpeechmaticsPortalBreakdownEntry,
} from './vendor-ops.js';

export {
  VENDOR_USAGE_PERIOD_MODES,
  VendorUsagePeriodMode,
  VendorUsagePeriodQuery,
  type ResolvedVendorUsagePeriod,
} from './vendor-period.js';

export {
  CONFIG_ROLLOUT_STATUSES,
  ConfigRolloutStatus,
  ConfigRolloutTarget,
  ConfigRolloutJob,
  CreateConfigRolloutRequest,
  AdvanceConfigRolloutRequest,
} from './config-rollout.js';

export {
  AccountPaymentMethod,
  AccountPlanOption,
  AccountSubscriptionView,
  AccountSummaryResponse,
  PortalSessionRequest,
  PortalSessionResponse,
  SyncCheckoutRequest,
  BillingStatusResponse,
} from './account.js';
