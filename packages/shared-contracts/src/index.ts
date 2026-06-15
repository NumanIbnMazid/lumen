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
  SPEECHMATICS_REGIONS,
  SpeechmaticsRegion,
  TRANSCRIPT_LATENCY_MODES,
  TranscriptLatencyMode,
  UsdAmount,
} from './primitives.js';

export {
  AccuracyFieldPolicy,
  EffectiveManagedConfig,
  LatencyFieldPolicy,
  RegionFieldPolicy,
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
  EntitlementSnapshot,
  SignedConfig,
  SignedEntitlement,
  signedEnvelope,
} from './entitlements.js';

export { AuditLogEntry } from './audit.js';
export { APP_USER_STATUSES, AppUser, AppUserStatus } from './app-user.js';
export {
  CheckoutConfigResponse,
  CreatePlanRevisionRequest,
  PublicPlansResponse,
  TrialClaimRequest,
  UpdatePlanRevisionRequest,
  UpdateGlobalConfigRequest,
  UpdateUserStatusRequest,
  UserConfigOverrideRequest,
} from './admin.js';
