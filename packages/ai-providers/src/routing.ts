// Routing resolution for the vendor platform. Given the dashboard-owned
// VendorRoutingPolicy, a capability, and a request context, produce the ordered
// vendor chain to try (conditional selectors first, then primary, then
// fallbacks). Pure — the policy is data; this is the only place it is interpreted.
import type {
  Capability,
  CapabilityRoute,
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
}

/**
 * A sensible starting routing policy (version 0) the dashboard can then edit.
 * Lumen is multilingual-first; per-language selectors let operators route any
 * language to its best vendor. The default pins `bn` (Bengali — a required
 * first-class language) to Speechmatics; everything else uses Speechmatics
 * primary with AssemblyAI fallback; recap/chat use AssemblyAI. `now` is
 * injected so this stays pure/testable.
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
        ['assemblyai'],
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
 * experiment; first-declared within a kind) → primary → fallbacks. Returns []
 * when the capability has no enabled route.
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

/** A single capability route change between two policy versions. */
export interface RouteChange {
  capability: Capability;
  fromVendorId: VendorId | null;
  toVendorId: VendorId;
}

/**
 * Diff two routing policies by PRIMARY vendor per capability. Emits one change
 * per capability whose primary vendor differs (added routes have from=null).
 * This is the exact input previewVendorChangeSideEffects needs, so the dashboard
 * can show margin/rate-card impact before applying a policy edit.
 */
export function diffRoutingPolicies(
  oldPolicy: VendorRoutingPolicy | null,
  newPolicy: VendorRoutingPolicy
): RouteChange[] {
  const oldPrimary = new Map<Capability, VendorId>();
  for (const r of oldPolicy?.routes ?? []) oldPrimary.set(r.capability, r.primaryVendorId);
  const changes: RouteChange[] = [];
  for (const r of newPolicy.routes) {
    const from = oldPrimary.get(r.capability) ?? null;
    if (from !== r.primaryVendorId) {
      changes.push({ capability: r.capability, fromVendorId: from, toVendorId: r.primaryVendorId });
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
  }));
}
