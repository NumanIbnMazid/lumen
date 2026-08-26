// Routing resolution for the vendor platform. Given the dashboard-owned
// VendorRoutingPolicy, a capability, and a request context, produce the ordered
// vendor chain to try (conditional selectors first, then primary, then
// fallbacks). Pure — the policy is data; this is the only place it is interpreted.
import type {
  Capability,
  CapabilityRoute,
  RoutingPolicyChange,
  Vendor,
  VendorId,
  VendorRoutingPolicy,
} from '@lumen/shared-contracts';
import type { ImplementedCapability, ProviderAdapterMap, ProviderRegistry } from './index.js';

export interface RoutingContext {
  language?: string;
  planSlug?: string;
  region?: string;
  experiment?: string;
  /** Stable key (e.g. userId) that decides which side of a canary rollout a
   * request lands on. Same key → same side every time (no flapping). */
  bucketKey?: string;
}

/**
 * Deterministic 0–99 bucket for a key (FNV-1a). A request with `bucketKey` k is
 * in a canary of `percent`% iff `canaryBucket(k) < percent`, so ramping the
 * percent only ever ADDS requests to the canary — a request never flaps back.
 */
export function canaryBucket(key: string): number {
  let h = 0x811c9dc5;
  for (let i = 0; i < key.length; i++) {
    h ^= key.charCodeAt(i);
    h = Math.imul(h, 0x01000193);
  }
  return (h >>> 0) % 100;
}

/**
 * A sensible starting routing policy (version 0) the dashboard can then edit.
 * Lumen is multilingual-first; per-language selectors let operators route any
 * language to its best vendor. The default pins `bn` (Bengali — a required
 * first-class language) to Speechmatics. Batch and live use Speechmatics
 * without advertising an unimplemented fallback; recap/chat use AssemblyAI.
 * `now` is injected so this stays pure/testable.
 */
export function defaultRoutingPolicy(now: number): VendorRoutingPolicy {
  const route = (
    capability: Capability,
    primaryVendorId: VendorId,
    fallbackVendorIds: VendorId[] = [],
    selectors: CapabilityRoute['selectors'] = []
  ): CapabilityRoute => ({
    capability,
    primaryVendorId,
    fallbackVendorIds,
    selectors,
    failoverAfterConsecutiveErrors: 3,
    enabled: true,
  });
  return {
    version: 0,
    updatedAt: now,
    updatedBy: 'system:default',
    routes: [
      route(
        'stt.batch',
        'speechmatics',
        [],
        [{ kind: 'language', match: 'bn', vendorId: 'speechmatics' }]
      ),
      route(
        'stt.live',
        'speechmatics',
        [],
        [{ kind: 'language', match: 'bn', vendorId: 'speechmatics' }]
      ),
      route('llm.recap', 'assemblyai'),
      route('llm.chat', 'assemblyai'),
    ],
  };
}

/**
 * Selector precedence by KIND (LUM-0061). Resolution honours this order so a
 * more specific selector (language) always beats a broader one (plan/region),
 * independent of the operator's array order. Within a kind, first-declared wins.
 */
export const SELECTOR_KIND_PRECEDENCE: Record<string, number> = {
  language: 0,
  region: 1,
  planSlug: 2,
  experiment: 3,
};

/** Does a selector match the request context? Language also matches by base tag. */
function selectorMatches(kind: string, match: string, ctx: RoutingContext): boolean {
  switch (kind) {
    case 'language': {
      const lang = (ctx.language ?? '').toLowerCase();
      const m = match.toLowerCase();
      // Exact, or base-tag match either way (bn ↔ bn-BD).
      return lang === m || lang.split('-')[0] === m || m.split('-')[0] === lang.split('-')[0];
    }
    case 'planSlug':
      return ctx.planSlug === match;
    case 'region':
      return ctx.region === match;
    case 'experiment':
      return ctx.experiment === match;
    default:
      return false;
  }
}

/** The CapabilityRoute for a capability, or null when absent/disabled. */
export function routeFor(
  policy: VendorRoutingPolicy,
  capability: Capability
): CapabilityRoute | null {
  const route = policy.routes.find((r) => r.capability === capability);
  return route?.enabled ? route : null;
}

/**
 * Ordered, de-duplicated vendor chain to try for a capability + context.
 * Order: matching selectors by KIND precedence (language > region > planSlug >
 * experiment; first-declared within a kind) → canary (if this request is in the
 * rollout) → primary → fallbacks. Returns [] when the capability has no enabled
 * route. An explicit selector still wins over the canary — the canary only
 * gradually replaces the PRIMARY for un-selected traffic.
 */
export function resolveVendorChain(
  policy: VendorRoutingPolicy,
  capability: Capability,
  ctx: RoutingContext = {}
): VendorId[] {
  const route = routeFor(policy, capability);
  if (!route) return [];
  const ordered: VendorId[] = [];
  // Stable sort by kind precedence so "Bengali → X" wins over "plan → Y"
  // regardless of the order the operator declared the selectors in.
  const selectors = [...route.selectors].sort(
    (a, b) => (SELECTOR_KIND_PRECEDENCE[a.kind] ?? 99) - (SELECTOR_KIND_PRECEDENCE[b.kind] ?? 99)
  );
  for (const sel of selectors) {
    if (selectorMatches(sel.kind, sel.match, ctx)) ordered.push(sel.vendorId);
  }
  if (route.canary && canaryBucket(ctx.bucketKey ?? '') < route.canary.percent) {
    ordered.push(route.canary.vendorId);
  }
  ordered.push(route.primaryVendorId, ...route.fallbackVendorIds);
  return [...new Set(ordered)];
}

/**
 * Build the `(capability) => VendorId` resolver that billing-core's COGS math
 * consumes (its `VendorForCapability`). Returns the head of the routed chain for
 * each capability so a plan is costed at the vendor that would actually serve it;
 * falls back to `fallbackVendorId` when the capability has no enabled route.
 *
 * This is the seam between routing and pricing: the dashboard/API builds one of
 * these from the active policy and passes it to `estimateRevisionCogsUsd`,
 * `previewMidSubscriptionImpact`, and `previewVendorChangeSideEffects` so a vendor
 * switch's margin + mid-subscription exposure reflect the real routed cost
 * (LUM-0061). billing-core never imports this package; the function is threaded in.
 */
export function resolveVendorForCapability(
  policy: VendorRoutingPolicy,
  ctx: RoutingContext = {},
  fallbackVendorId: VendorId = 'speechmatics'
): (capability: Capability) => VendorId {
  return (capability) => resolveVendorChain(policy, capability, ctx)[0] ?? fallbackVendorId;
}

/**
 * Resolve a concrete adapter for a capability + context: the first vendor in the
 * chain that has an adapter registered for this capability. Throws when the
 * capability is unrouted or no vendor in the chain is registered.
 */
export function resolveAdapter<C extends ImplementedCapability>(
  registry: ProviderRegistry,
  policy: VendorRoutingPolicy,
  capability: C,
  ctx: RoutingContext = {}
): { vendorId: VendorId; adapter: ProviderAdapterMap[C] } {
  const chain = resolveVendorChain(policy, capability as Capability, ctx);
  if (chain.length === 0) {
    throw new Error(`No enabled route for capability ${capability}`);
  }
  for (const vendorId of chain) {
    if (registry.has(vendorId, capability)) {
      return { vendorId, adapter: registry.resolve(vendorId, capability) };
    }
  }
  throw new Error(
    `No registered adapter for capability ${capability} among routed vendors: ${chain.join(', ')}`
  );
}

/** A vendor move that needs a pricing side-effect calculation. */
export interface VendorRouteChange {
  capability: Capability;
  fromVendorId: VendorId | null;
  toVendorId: VendorId;
  /**
   * Present when the change is scoped to a routing SELECTOR (e.g. a per-language
   * override) rather than the capability's primary vendor. The margin preview
   * costs it as the whole capability moving from→to — a conservative upper bound,
   * since a language selector only affects that language's share of traffic. The
   * dashboard uses `{kind, match}` to label it ("Bengali (bn): A → B").
   */
  selector?: { kind: string; match: string };
}

const selectorKey = (kind: string, match: string) => `${kind}\u0000${match.toLowerCase()}`;

/**
 * Diff two routing policies for the vendor-change side-effect preview. Emits:
 *  - one PRIMARY change per capability whose primary vendor differs (added routes
 *    have from=null); and
 *  - one SELECTOR change per capability selector whose EFFECTIVE vendor for its
 *    match changed — a re-pointed selector, a newly-added one (was matching the
 *    old primary), or a removed one (now falls to the new primary). This catches
 *    re-routing a pinned language (e.g. Bengali Speechmatics→Soniox) that leaves
 *    the primary untouched, which the primary-only diff silently missed.
 *
 * Selector granularity needs a baseline, so from a null `oldPolicy` (a brand-new
 * policy) only primary changes are emitted — the selectors ride along.
 */
export function diffVendorRoutingMoves(
  oldPolicy: VendorRoutingPolicy | null,
  newPolicy: VendorRoutingPolicy
): VendorRouteChange[] {
  const oldRoutes = new Map<Capability, CapabilityRoute>();
  for (const r of oldPolicy?.routes ?? []) oldRoutes.set(r.capability, r);
  const changes: VendorRouteChange[] = [];
  for (const r of newPolicy.routes) {
    const old = oldRoutes.get(r.capability) ?? null;
    const from = old?.primaryVendorId ?? null;
    if (from !== r.primaryVendorId) {
      changes.push({ capability: r.capability, fromVendorId: from, toVendorId: r.primaryVendorId });
    }
    if (!old) continue; // no baseline → selector-level diff is not meaningful

    const oldSel = new Map(old.selectors.map((s) => [selectorKey(s.kind, s.match), s.vendorId]));
    const newSel = new Map(r.selectors.map((s) => [selectorKey(s.kind, s.match), s.vendorId]));
    for (const key of new Set([...oldSel.keys(), ...newSel.keys()])) {
      // Absent selector ⇒ that match resolved to the capability's primary.
      const oldEff = oldSel.get(key) ?? old.primaryVendorId;
      const newEff = newSel.get(key) ?? r.primaryVendorId;
      if (oldEff === newEff) continue;
      const src =
        r.selectors.find((s) => selectorKey(s.kind, s.match) === key) ??
        old.selectors.find((s) => selectorKey(s.kind, s.match) === key);
      if (!src) continue;
      changes.push({
        capability: r.capability,
        fromVendorId: oldEff,
        toVendorId: newEff,
        selector: { kind: src.kind, match: src.match },
      });
    }
  }
  return changes;
}

const sameOrderedValue = (left: unknown, right: unknown) =>
  JSON.stringify(left) === JSON.stringify(right);

/**
 * Complete, deterministic operational diff used by both preview and audit.
 * Metadata changes are omitted because the server owns policy version, actor,
 * and timestamp; they never change runtime routing.
 */
export function diffRoutingPolicies(
  oldPolicy: VendorRoutingPolicy | null,
  newPolicy: VendorRoutingPolicy
): RoutingPolicyChange[] {
  const oldRoutes = new Map<Capability, CapabilityRoute>();
  const newRoutes = new Map<Capability, CapabilityRoute>();
  for (const route of oldPolicy?.routes ?? []) oldRoutes.set(route.capability, route);
  for (const route of newPolicy.routes) newRoutes.set(route.capability, route);

  const capabilities: Capability[] = [];
  for (const route of oldPolicy?.routes ?? []) capabilities.push(route.capability);
  for (const route of newPolicy.routes) {
    if (!oldRoutes.has(route.capability)) capabilities.push(route.capability);
  }

  const changes: RoutingPolicyChange[] = [];
  for (const capability of capabilities) {
    const before = oldRoutes.get(capability) ?? null;
    const after = newRoutes.get(capability) ?? null;
    if (!before || !after) {
      changes.push({ kind: 'route', capability, before, after });
      continue;
    }
    if (before.primaryVendorId !== after.primaryVendorId) {
      changes.push({
        kind: 'primary',
        capability,
        before: before.primaryVendorId,
        after: after.primaryVendorId,
      });
    }
    if (!sameOrderedValue(before.fallbackVendorIds, after.fallbackVendorIds)) {
      changes.push({
        kind: 'fallbacks',
        capability,
        before: before.fallbackVendorIds,
        after: after.fallbackVendorIds,
      });
    }
    if (!sameOrderedValue(before.selectors, after.selectors)) {
      changes.push({
        kind: 'selectors',
        capability,
        before: before.selectors,
        after: after.selectors,
      });
    }
    const beforeCanary = before.canary ?? null;
    const afterCanary = after.canary ?? null;
    if (!sameOrderedValue(beforeCanary, afterCanary)) {
      changes.push({
        kind: 'canary',
        capability,
        before: beforeCanary,
        after: afterCanary,
      });
    }
    if (before.enabled !== after.enabled) {
      changes.push({
        kind: 'enabled',
        capability,
        before: before.enabled,
        after: after.enabled,
      });
    }
    if (before.failoverAfterConsecutiveErrors !== after.failoverAfterConsecutiveErrors) {
      changes.push({
        kind: 'failoverThreshold',
        capability,
        before: before.failoverAfterConsecutiveErrors,
        after: after.failoverAfterConsecutiveErrors,
      });
    }
  }
  return changes;
}

/** Dashboard display row for one capability's routing. */
export interface RoutingSummaryRow {
  capability: Capability;
  enabled: boolean;
  primaryVendorId: VendorId;
  primaryActive: boolean;
  fallbackVendorIds: VendorId[];
  selectorCount: number;
  /** True when a language=bn selector routes this capability (Bengali is a required first-class language). */
  hasBengaliSelector: boolean;
  /** Active gradual rollout for this capability, if any (LUM-0043). */
  canary: { vendorId: VendorId; percent: number } | null;
}

/**
 * Render a routing policy for the dashboard: per capability, the primary/fallbacks,
 * whether the primary vendor is currently active in the registry seed, and whether
 * a Bengali language selector is in play.
 */
export function summarizeRouting(
  policy: VendorRoutingPolicy,
  vendors: Vendor[] = []
): RoutingSummaryRow[] {
  const active = new Set(vendors.filter((v) => v.status === 'active').map((v) => v.id));
  return policy.routes.map((r) => ({
    capability: r.capability,
    enabled: r.enabled,
    primaryVendorId: r.primaryVendorId,
    primaryActive: active.has(r.primaryVendorId),
    fallbackVendorIds: r.fallbackVendorIds,
    selectorCount: r.selectors.length,
    hasBengaliSelector: r.selectors.some(
      (s) => s.kind === 'language' && s.match.toLowerCase().split('-')[0] === 'bn'
    ),
    canary: r.canary ?? null,
  }));
}
