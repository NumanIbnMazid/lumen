// Routing resolution for the vendor platform. Given the dashboard-owned
// VendorRoutingPolicy, a capability, and a request context, produce the ordered
// vendor chain to try (conditional selectors first, then primary, then
// fallbacks). Pure — the policy is data; this is the only place it is interpreted.
import type {
  Capability,
  CapabilityRoute,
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
 * Encodes the Lumen wedge: Bengali batch STT routes to Speechmatics; everything
 * else uses Speechmatics primary with AssemblyAI fallback; recap/chat use
 * AssemblyAI. `now` is injected so this stays pure/testable.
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
 * Order: matching selectors (first-match-first, in declared order) → primary →
 * fallbacks. Returns [] when the capability has no enabled route.
 */
export function resolveVendorChain(
  policy: VendorRoutingPolicy,
  capability: Capability,
  ctx: RoutingContext = {}
): VendorId[] {
  const route = routeFor(policy, capability);
  if (!route) return [];
  const ordered: VendorId[] = [];
  for (const sel of route.selectors) {
    if (selectorMatches(sel.kind, sel.match, ctx)) ordered.push(sel.vendorId);
  }
  ordered.push(route.primaryVendorId, ...route.fallbackVendorIds);
  return [...new Set(ordered)];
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
