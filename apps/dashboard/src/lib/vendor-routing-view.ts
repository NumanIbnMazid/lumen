import type { Capability, Vendor, VendorId, VendorStatus } from '@lumen/shared-contracts';

/** Human labels for capability ids shown in the routing table. */
const CAPABILITY_LABELS: Record<string, string> = {
  'stt.live': 'Live transcription',
  'stt.batch': 'Batch transcription',
  diarization: 'Speaker diarization',
  'language.detect': 'Language detection',
  translation: 'Translation',
  'llm.recap': 'Recap (LLM)',
  'llm.chat': 'Chat (LLM)',
};

export function capabilityLabel(capability: Capability): string {
  return CAPABILITY_LABELS[capability] ?? capability;
}

export type BadgeTone = 'neutral' | 'success' | 'warn' | 'danger' | 'info';

/** Vendor lifecycle → badge tone. active ships traffic, benchmark-only is amber. */
export function vendorStatusTone(status: VendorStatus): BadgeTone {
  switch (status) {
    case 'active':
      return 'success';
    case 'benchmark-only':
      return 'warn';
    default:
      return 'neutral';
  }
}

/** Resolve a vendor's display name from the registry, falling back to its id. */
export function vendorName(vendors: readonly Vendor[], id: VendorId): string {
  return vendors.find((v) => v.id === id)?.displayName ?? id;
}

/**
 * Whether the primary vendor for a route is currently able to serve traffic.
 * A route pointing at an inactive/unknown primary is a config hazard the UI
 * must surface (danger), even if the policy validated when it was written.
 */
export function primaryHealthTone(primaryActive: boolean): BadgeTone {
  return primaryActive ? 'success' : 'danger';
}
