import type {
  Capability,
  Vendor,
  VendorChangeSideEffectPreview,
  VendorId,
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
