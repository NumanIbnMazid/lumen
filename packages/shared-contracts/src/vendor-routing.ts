import { z } from 'zod';
import { EpochMs } from './primitives.js';

/**
 * Vendor routing contracts — the single source of truth for a dashboard-driven,
 * hot-swappable, multi-vendor speech/LLM platform.
 *
 * Design invariants (see docs/project/redesign/vendor-routing-architecture.md):
 *  - Vendor identity is an OPEN registry (slug), not a closed enum. Adding a
 *    vendor is data, not a breaking schema change.
 *  - User flows bind to CAPABILITIES (purposes), never to a concrete vendor.
 *  - A dashboard-owned VendorRoutingPolicy picks primary/fallback vendors per
 *    capability with language/plan/region/experiment selectors, so switching a
 *    vendor is a policy write, not a deploy — and never breaks a user flow.
 *
 * Pure zod only. No resolution logic here (that lives in @lumen/ai-providers).
 */

/**
 * Open vendor id. Lowercase slug so new vendors are additive data. The legacy
 * `Provider` enum (speechmatics, assemblyai) remains valid under this format,
 * preserving backward compatibility with existing rate cards and usage rows.
 */
export const VendorId = z
  .string()
  .regex(/^[a-z][a-z0-9-]{1,31}$/, 'vendorId must be a lowercase slug');
export type VendorId = z.infer<typeof VendorId>;

/**
 * Vendors we already have adapters for or have planned to benchmark. This list
 * is advisory (for seeds/UI hints) — it does NOT constrain `VendorId`.
 */
export const KNOWN_VENDOR_IDS = [
  'speechmatics',
  'assemblyai',
  'deepgram',
  'soniox',
  'elevenlabs',
  'gladia',
  'google',
  'azure',
  'aws',
  'local',
  'moonshine',
] as const;

/** Capability keys — the purposes user flows depend on. */
export const CAPABILITIES = [
  'stt.live',
  'stt.batch',
  'diarization',
  'speaker.identity',
  'language.detect',
  'llm.recap',
  'llm.chat',
  'translation',
  'noise.suppression',
] as const;
export const Capability = z.enum(CAPABILITIES);
export type Capability = z.infer<typeof Capability>;

export const VENDOR_STATUSES = ['active', 'disabled', 'benchmark-only'] as const;
export const VendorStatus = z.enum(VENDOR_STATUSES);
export type VendorStatus = z.infer<typeof VendorStatus>;

/**
 * How the client obtains capability access. Never exposes secrets to clients:
 *  - `server-proxy`: request is proxied through apps/api (vendor key stays server-side).
 *  - `temp-token`: apps/api mints a short-lived per-session token (e.g. Speechmatics RT).
 *  - `local`: on-device engine — no credential, no network, no provisioning (LUM-0210/0211).
 */
export const VENDOR_AUTH_MODES = ['server-proxy', 'temp-token', 'local'] as const;
export const VendorAuthMode = z.enum(VENDOR_AUTH_MODES);
export type VendorAuthMode = z.infer<typeof VendorAuthMode>;

/** Operator-facing vendor registry record. No credentials are stored here. */
export const Vendor = z.object({
  id: VendorId,
  displayName: z.string().min(1),
  status: VendorStatus,
  /** Capabilities this vendor can serve. */
  capabilities: z.array(Capability).min(1),
  /** Deployment regions the vendor exposes (free-form, vendor-specific). */
  regions: z.array(z.string().min(1)).default([]),
  /** BCP-47-ish language tags the vendor advertises. */
  languages: z.array(z.string().min(1)).default([]),
  /** First-class product gates for the Lumen wedge. */
  supportsBengali: z.boolean().default(false),
  supportsCodeSwitching: z.boolean().default(false),
  authMode: VendorAuthMode,
  /** Privacy posture for operator visibility (not a secret). */
  trainsOnCustomerData: z.boolean().default(false),
  notes: z.string().optional(),
  updatedAt: EpochMs,
});
export type Vendor = z.infer<typeof Vendor>;

/** A conditional override that routes a capability to a specific vendor. */
export const VENDOR_ROUTE_SELECTOR_KINDS = [
  'language',
  'planSlug',
  'region',
  'experiment',
] as const;
export const VendorRouteSelectorKind = z.enum(VENDOR_ROUTE_SELECTOR_KINDS);
export type VendorRouteSelectorKind = z.infer<typeof VendorRouteSelectorKind>;

export const VendorRouteSelector = z.object({
  kind: VendorRouteSelectorKind,
  /** Match value, e.g. language `bn`, planSlug `pro`, region `eu`, experiment bucket id. */
  match: z.string().min(1),
  vendorId: VendorId,
});
export type VendorRouteSelector = z.infer<typeof VendorRouteSelector>;

/** Routing for a single capability: primary + fallbacks + conditional selectors. */
export const CapabilityRoute = z.object({
  capability: Capability,
  primaryVendorId: VendorId,
  /** Ordered failover chain used when a higher-priority vendor errors. */
  fallbackVendorIds: z.array(VendorId).default([]),
  /** Conditional overrides evaluated before primary (first match wins). */
  selectors: z.array(VendorRouteSelector).default([]),
  /** Circuit breaker: consecutive errors before failing over. */
  failoverAfterConsecutiveErrors: z.number().int().positive().default(3),
  /**
   * Optional gradual rollout: send `percent`% of traffic to `vendorId` ahead of
   * the primary before committing it. Deterministic per request (stable hash of
   * the routing bucket key), so a given user always gets the same side — no
   * flapping mid-rollout. Evaluated AFTER selectors, BEFORE the primary.
   */
  canary: z
    .object({
      vendorId: VendorId,
      percent: z.number().int().min(0).max(100),
    })
    .optional(),
  enabled: z.boolean().default(true),
});
export type CapabilityRoute = z.infer<typeof CapabilityRoute>;

/**
 * The dashboard-owned routing policy. Delivered inside the signed managed-config
 * snapshot so clients pick it up on refresh (with offline grace) — no deploy,
 * no user-flow breakage. `version` bumps on every applied change for auditing.
 */
export const VendorRoutingPolicy = z.object({
  version: z.number().int().nonnegative().max(Number.MAX_SAFE_INTEGER),
  routes: z.array(CapabilityRoute),
  updatedAt: EpochMs,
  updatedBy: z.string().min(1).optional(),
});
export type VendorRoutingPolicy = z.infer<typeof VendorRoutingPolicy>;

/**
 * Complete operational change recorded by preview and audit. Metadata fields
 * (`version`, `updatedAt`, `updatedBy`) are intentionally excluded: the server
 * owns them and they do not change routing behavior.
 *
 * Added/removed routes use one `route` change. Existing routes emit one entry
 * per changed field, preserving list order for fallbacks and selectors.
 */
export type RoutingPolicyChange =
  | {
      kind: 'route';
      capability: Capability;
      before: CapabilityRoute | null;
      after: CapabilityRoute | null;
    }
  | {
      kind: 'primary';
      capability: Capability;
      before: VendorId;
      after: VendorId;
    }
  | {
      kind: 'fallbacks';
      capability: Capability;
      before: VendorId[];
      after: VendorId[];
    }
  | {
      kind: 'selectors';
      capability: Capability;
      before: VendorRouteSelector[];
      after: VendorRouteSelector[];
    }
  | {
      kind: 'canary';
      capability: Capability;
      before: NonNullable<CapabilityRoute['canary']> | null;
      after: NonNullable<CapabilityRoute['canary']> | null;
    }
  | {
      kind: 'enabled';
      capability: Capability;
      before: boolean;
      after: boolean;
    }
  | {
      kind: 'failoverThreshold';
      capability: Capability;
      before: number;
      after: number;
    };

/**
 * Preview of the side effects of a proposed vendor/routing change. Produced by
 * @lumen/billing-core before an operator commits, so a change never silently
 * breaks margins or leaves SKUs unpriced. See LUM-0043.
 */
export const VendorChangeSideEffectPreview = z.object({
  capability: Capability,
  fromVendorId: VendorId.nullable(),
  toVendorId: VendorId,
  /** True when every SKU the new vendor needs has a verified rate card. */
  rateCardsResolved: z.boolean(),
  missingRateCardSkus: z.array(z.string().min(1)).default([]),
  /** Signed gross-margin delta at representative utilization (fraction, e.g. -0.08). */
  marginDeltaP50: z.number(),
  marginDeltaP95: z.number(),
  /** Plans whose margin would drop below target if this is applied. */
  plansBelowTarget: z.array(z.string().min(1)).default([]),
  /** True when a pricing pull/verification is still required. */
  requiresPricingVerification: z.boolean(),
});
export type VendorChangeSideEffectPreview = z.infer<typeof VendorChangeSideEffectPreview>;
