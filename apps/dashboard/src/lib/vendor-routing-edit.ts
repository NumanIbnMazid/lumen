import type {
  Capability,
  CapabilityRoute,
  RoutingPolicyChange,
  Vendor,
  VendorChangeSideEffectPreview,
  VendorId,
  VendorRouteSelector,
  VendorRoutingPolicy,
} from '@lumen/shared-contracts';

export interface PrimarySwap {
  capability: Capability;
  from: VendorId;
  to: VendorId;
}

/**
 * Active vendors that advertise the capability — the only valid primary picks.
 * Client-side mirror of the server's validateRoutingPolicy primary rule, so the
 * editor never offers a pick that would 422 on PUT.
 */
export function eligiblePrimaryVendors(
  vendors: readonly Vendor[],
  capability: Capability
): Vendor[] {
  return vendors.filter((v) => v.status === 'active' && v.capabilities.includes(capability));
}

/**
 * Return a new policy with one capability's primary vendor swapped. Pure route
 * edit only — no version bump (that happens once at save, so N swaps still
 * produce a single new revision). Unknown capability → policy returned unchanged.
 */
export function applyPrimarySwap(
  policy: VendorRoutingPolicy,
  capability: Capability,
  toVendorId: VendorId
): VendorRoutingPolicy {
  return {
    ...policy,
    routes: policy.routes.map((r) => {
      if (r.capability !== capability) return r;

      const promotedIndex = r.fallbackVendorIds.indexOf(toVendorId);
      const candidateFallbacks = r.fallbackVendorIds.map((vendorId, index) =>
        index === promotedIndex ? r.primaryVendorId : vendorId
      );
      const seen = new Set<VendorId>();
      const fallbackVendorIds = candidateFallbacks.filter((vendorId) => {
        if (vendorId === toVendorId || seen.has(vendorId)) return false;
        seen.add(vendorId);
        return true;
      });

      return { ...r, primaryVendorId: toVendorId, fallbackVendorIds };
    }),
  };
}

/** Structural chain problems mirrored from the authoritative server validator. */
export function routingChainProblems(policy: VendorRoutingPolicy): string[] {
  const problems: string[] = [];
  const seenCapabilities = new Set<Capability>();
  for (const route of policy.routes) {
    if (seenCapabilities.has(route.capability)) {
      problems.push(`${route.capability}: capability route is duplicated`);
    }
    seenCapabilities.add(route.capability);

    const seenFallbacks = new Set<VendorId>();
    for (const fallback of route.fallbackVendorIds) {
      if (fallback === route.primaryVendorId) {
        problems.push(
          `${route.capability} fallback: primary vendor '${fallback}' cannot also be a fallback`
        );
      }
      if (seenFallbacks.has(fallback)) {
        problems.push(`${route.capability} fallback: vendor '${fallback}' is duplicated`);
      }
      seenFallbacks.add(fallback);
    }

    const seenSelectors = new Set<string>();
    for (const selector of route.selectors) {
      const key = `${selector.kind}\u0000${selector.match.toLowerCase()}`;
      if (seenSelectors.has(key)) {
        problems.push(
          `${route.capability} selector ${selector.kind}=${selector.match}: selector is duplicated`
        );
      }
      seenSelectors.add(key);
    }
  }
  return problems;
}

/** Primary-vendor changes between a base policy and an edited draft. */
export function pendingPrimarySwaps(
  base: VendorRoutingPolicy,
  edited: VendorRoutingPolicy
): PrimarySwap[] {
  const basePrimary = new Map<Capability, VendorId>();
  for (const r of base.routes) basePrimary.set(r.capability, r.primaryVendorId);
  const swaps: PrimarySwap[] = [];
  for (const r of edited.routes) {
    const from = basePrimary.get(r.capability);
    if (from !== undefined && from !== r.primaryVendorId) {
      swaps.push({ capability: r.capability, from, to: r.primaryVendorId });
    }
  }
  return swaps;
}

/**
 * Whether two policy snapshots differ in any operator-controlled operational
 * field. Server-owned metadata is intentionally ignored.
 */
export function hasOperationalRoutingChanges(
  base: VendorRoutingPolicy,
  edited: VendorRoutingPolicy
): boolean {
  return JSON.stringify(base.routes) !== JSON.stringify(edited.routes);
}

/** Stable identity for the exact operational draft approved by Preview. */
export function operationalRoutingFingerprint(policy: VendorRoutingPolicy): string {
  return JSON.stringify(policy.routes);
}

/**
 * Reapply only the operator's desired primary destinations onto a freshly read
 * valid policy. Remote changes to every other route field remain authoritative;
 * a route removed remotely is never recreated from the stale draft.
 */
export function reapplyPrimarySwapIntents(
  freshBase: VendorRoutingPolicy,
  intents: readonly PrimarySwap[]
): VendorRoutingPolicy {
  const desiredPrimary = new Map(intents.map((intent) => [intent.capability, intent.to]));
  let reapplied = freshBase;
  for (const route of freshBase.routes) {
    const desired = desiredPrimary.get(route.capability);
    if (desired !== undefined && desired !== route.primaryVendorId) {
      reapplied = applyPrimarySwap(reapplied, route.capability, desired);
    }
  }
  return reapplied;
}

/** Stamp the draft as a new revision for PUT: version = base + 1, updatedAt = now. */
export function preparePolicyForSave(
  edited: VendorRoutingPolicy,
  base: VendorRoutingPolicy,
  at: number
): VendorRoutingPolicy {
  return { ...edited, version: base.version + 1, updatedAt: at };
}

/** One-line human summary of a change's side effects for the preview panel. */
export function previewSummaryLine(p: VendorChangeSideEffectPreview): string {
  const parts = [`${p.capability} → ${p.toVendorId}`];
  if (p.missingRateCardSkus.length > 0) {
    parts.push(`${p.missingRateCardSkus.length} unpriced SKU(s)`);
  }
  if (p.requiresPricingVerification) parts.push('pricing verification required');
  if (p.plansBelowTarget.length > 0) {
    parts.push(`${p.plansBelowTarget.length} plan(s) below margin target`);
  }
  if (parts.length === 1) parts.push('no blocking side effects');
  return parts.join(' · ');
}

const vendorChain = (vendorIds: readonly VendorId[]) =>
  vendorIds.length > 0 ? vendorIds.join(' → ') : 'none';

const selectorChain = (selectors: readonly VendorRouteSelector[]) =>
  selectors.length > 0
    ? selectors
        .map((selector) => `${selector.kind}=${selector.match} → ${selector.vendorId}`)
        .join(', ')
    : 'none';

const canaryLabel = (canary: NonNullable<CapabilityRoute['canary']> | null) =>
  canary ? `${canary.percent}% → ${canary.vendorId}` : 'none';

const consecutiveErrors = (count: number) =>
  `${count} consecutive ${count === 1 ? 'error' : 'errors'}`;

function routeSummary(route: CapabilityRoute): string {
  return [
    `primary ${route.primaryVendorId}`,
    route.fallbackVendorIds.length > 0
      ? `fallbacks ${vendorChain(route.fallbackVendorIds)}`
      : 'no fallbacks',
    route.selectors.length > 0 ? `selectors ${selectorChain(route.selectors)}` : 'no selectors',
    route.canary ? `canary ${canaryLabel(route.canary)}` : 'no canary',
    route.enabled ? 'enabled' : 'disabled',
    `fail over after ${consecutiveErrors(route.failoverAfterConsecutiveErrors)}`,
  ].join('; ');
}

/** One complete, human-readable line for an operational routing-policy change. */
export function routingPolicyChangeSummaryLine(change: RoutingPolicyChange): string {
  switch (change.kind) {
    case 'route':
      if (change.before === null && change.after !== null) {
        return `${change.capability} route added: ${routeSummary(change.after)}`;
      }
      if (change.before !== null && change.after === null) {
        return `${change.capability} route removed: ${routeSummary(change.before)}`;
      }
      if (change.before !== null && change.after !== null) {
        return `${change.capability} route replaced: [${routeSummary(change.before)}] → [${routeSummary(change.after)}]`;
      }
      return `${change.capability} route: none → none`;
    case 'primary':
      return `${change.capability} primary: ${change.before} → ${change.after}`;
    case 'fallbacks':
      return `${change.capability} fallbacks: ${vendorChain(change.before)} → ${vendorChain(change.after)}`;
    case 'selectors':
      return `${change.capability} selectors: ${selectorChain(change.before)} → ${selectorChain(change.after)}`;
    case 'canary':
      return `${change.capability} canary: ${canaryLabel(change.before)} → ${canaryLabel(change.after)}`;
    case 'enabled':
      return `${change.capability}: ${change.before ? 'enabled' : 'disabled'} → ${change.after ? 'enabled' : 'disabled'}`;
    case 'failoverThreshold':
      return `${change.capability} failover threshold: ${consecutiveErrors(change.before)} → ${consecutiveErrors(change.after)}`;
  }
}
