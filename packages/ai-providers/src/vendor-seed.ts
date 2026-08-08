// Default vendor registry seed for the dashboard (LUM-0037) and routing validation.
// ADVISORY DATA, editable from the dashboard — it does not constrain VendorId.
//
// Honesty rule: only the two vendors we actually have adapters for (speechmatics,
// assemblyai) are `active` with confidently-known capabilities. The rest are
// `benchmark-only` with their advertised capabilities, and Bengali/code-switching
// are left `false` with a note until LUM-0032 measures them — we do not assert
// unverified vendor claims as fact.
import type { Capability, Vendor, VendorRoutingPolicy } from '@lumen/shared-contracts';

// trainsOnCustomerData is optional in the seed (defaults false) — we don't assert
// a privacy posture for unverified candidates.
type SeedVendor = Omit<Vendor, 'updatedAt' | 'trainsOnCustomerData'> & {
  trainsOnCustomerData?: boolean;
};

const SEED: SeedVendor[] = [
  {
    id: 'speechmatics',
    displayName: 'Speechmatics',
    status: 'active',
    capabilities: ['stt.live', 'stt.batch', 'diarization', 'language.detect'],
    regions: ['eu1', 'eu2', 'us1', 'us2', 'uk', 'au1'],
    languages: ['en', 'bn', 'hi', 'ur', 'ar', 'es', 'fr', 'de'],
    supportsBengali: true,
    supportsCodeSwitching: true,
    authMode: 'temp-token',
    trainsOnCustomerData: false,
    notes:
      'Primary STT + diarization. Realtime uses a per-session temp token; batch via server proxy.',
  },
  {
    id: 'assemblyai',
    displayName: 'AssemblyAI',
    status: 'active',
    capabilities: ['stt.batch', 'diarization', 'llm.recap', 'llm.chat'],
    regions: ['us', 'eu'],
    languages: ['en', 'es', 'fr', 'de', 'hi'],
    supportsBengali: false,
    supportsCodeSwitching: false,
    authMode: 'server-proxy',
    notes: 'LLM recap/chat gateway + batch STT. Bengali not verified — pending LUM-0032.',
  },
  {
    id: 'deepgram',
    displayName: 'Deepgram',
    status: 'benchmark-only',
    capabilities: ['stt.live', 'stt.batch', 'diarization', 'language.detect'],
    regions: ['us', 'eu'],
    languages: ['en'],
    supportsBengali: false,
    supportsCodeSwitching: false,
    authMode: 'server-proxy',
    notes:
      'Candidate. Capabilities advertised; Bengali/code-switching unverified — pending LUM-0032.',
  },
  {
    id: 'soniox',
    displayName: 'Soniox',
    status: 'active',
    capabilities: ['stt.live', 'stt.batch', 'language.detect'],
    regions: [],
    languages: ['en', 'bn', 'hi', 'ur', 'ar', 'es', 'fr', 'de'],
    supportsBengali: true,
    supportsCodeSwitching: true,
    authMode: 'temp-token',
    notes:
      'Live adapter implemented (stt-rt-v5, direct WebSocket with scoped temporary key, multilingual code-switch). Bengali/DER accuracy still pending the LUM-0056 bakeoff.',
  },
  {
    id: 'gladia',
    displayName: 'Gladia',
    status: 'benchmark-only',
    capabilities: ['stt.live', 'stt.batch', 'diarization'],
    regions: [],
    languages: [],
    supportsBengali: false,
    supportsCodeSwitching: false,
    authMode: 'server-proxy',
    notes: 'Candidate. Unverified — pending LUM-0032.',
  },
  {
    id: 'google',
    displayName: 'Google Speech-to-Text',
    status: 'benchmark-only',
    capabilities: ['stt.live', 'stt.batch', 'diarization', 'translation'],
    regions: [],
    languages: [],
    supportsBengali: false,
    supportsCodeSwitching: false,
    authMode: 'server-proxy',
    notes: 'Candidate. Unverified — pending LUM-0032.',
  },
  {
    id: 'azure',
    displayName: 'Azure AI Speech',
    status: 'benchmark-only',
    capabilities: ['stt.live', 'stt.batch', 'diarization', 'translation'],
    regions: [],
    languages: [],
    supportsBengali: false,
    supportsCodeSwitching: false,
    authMode: 'server-proxy',
    notes: 'Candidate. Unverified — pending LUM-0032.',
  },
  {
    id: 'aws',
    displayName: 'AWS Transcribe',
    status: 'benchmark-only',
    capabilities: ['stt.live', 'stt.batch', 'diarization'],
    regions: [],
    languages: [],
    supportsBengali: false,
    supportsCodeSwitching: false,
    authMode: 'server-proxy',
    notes: 'Candidate. Unverified — pending LUM-0032.',
  },
  {
    id: 'elevenlabs',
    displayName: 'ElevenLabs',
    status: 'active',
    capabilities: ['stt.live', 'stt.batch'],
    regions: [],
    languages: [],
    supportsBengali: false,
    supportsCodeSwitching: false,
    // Realtime has a client-safe single-use token → direct connect (temp-token),
    // NOT the audio relay. server-proxy would (wrongly) route it through /live-relay.
    authMode: 'temp-token',
    notes:
      'Live adapter implemented (Scribe v2 Realtime, ~150 ms, 90+ languages). No diarization on realtime. Bengali accuracy pending the LUM-0056 bakeoff.',
  },
  {
    id: 'local',
    displayName: 'On-device (Lumen Local)',
    status: 'active',
    capabilities: ['stt.live', 'stt.batch'],
    regions: [],
    languages: ['en'],
    supportsBengali: false,
    supportsCodeSwitching: false,
    authMode: 'local',
    trainsOnCustomerData: false,
    notes:
      'On-device streaming transducer via ONNX Runtime. No network, no vendor cost. No diarization — speaker attribution uses the local acoustic timeline. Manual testing enabled (LUM-0210 Phase 0 pending bakeoff).',
  },
  {
    id: 'moonshine',
    displayName: 'On-device — Moonshine',
    status: 'active',
    capabilities: ['stt.live', 'stt.batch'],
    regions: [],
    languages: ['en'],
    supportsBengali: false,
    supportsCodeSwitching: false,
    authMode: 'local',
    trainsOnCustomerData: false,
    notes:
      'On-device streaming via Moonshine Voice core (ONNX Runtime). No network, no vendor cost. Manual testing enabled (LUM-0211 Phase 0 pending bakeoff). Word timestamps via optional attention decoder; speaker attribution uses local acoustic timeline.',
  },
];

/** The default vendor registry seed, stamped with `now`. */
export function defaultVendorSeed(now: number): Vendor[] {
  return SEED.map((v) => ({ trainsOnCustomerData: false, ...v, updatedAt: now }));
}

/**
 * Validate a routing policy against the vendor registry: every routed vendor must
 * exist, be `active`, and advertise the capability it's routed for. Returns the
 * list of problems (empty = valid) so the dashboard can block a bad policy write
 * before it ships in the signed config.
 */
export function validateRoutingPolicy(policy: VendorRoutingPolicy, vendors: Vendor[]): string[] {
  const byId = new Map(vendors.map((v) => [v.id, v]));
  const problems: string[] = [];
  const seenCapabilities = new Set<Capability>();
  const check = (vendorId: string, capability: Capability, where: string) => {
    const v = byId.get(vendorId);
    if (!v) {
      problems.push(`${where}: unknown vendor '${vendorId}'`);
      return;
    }
    if (v.status !== 'active') {
      problems.push(`${where}: vendor '${vendorId}' is ${v.status}, not active`);
    }
    if (!v.capabilities.includes(capability)) {
      problems.push(`${where}: vendor '${vendorId}' does not advertise '${capability}'`);
    }
  };
  for (const route of policy.routes) {
    if (seenCapabilities.has(route.capability)) {
      problems.push(`${route.capability}: capability route is duplicated`);
    }
    seenCapabilities.add(route.capability);

    const seenFallbacks = new Set<string>();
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

    if (!route.enabled) continue;
    check(route.primaryVendorId, route.capability, `${route.capability} primary`);
    for (const f of route.fallbackVendorIds) {
      check(f, route.capability, `${route.capability} fallback`);
    }
    for (const s of route.selectors) {
      check(s.vendorId, route.capability, `${route.capability} selector ${s.kind}=${s.match}`);
    }
    if (route.canary) {
      check(route.canary.vendorId, route.capability, `${route.capability} canary`);
    }
  }
  return problems;
}

/** Vendors that are active AND advertise a capability. */
export function vendorsForCapability(vendors: Vendor[], capability: Capability): Vendor[] {
  return vendors.filter((v) => v.status === 'active' && v.capabilities.includes(capability));
}

/**
 * Language coverage for the admin dashboard: for a capability, which active
 * vendors advertise a language (base-tag match, so `bn` matches `bn-BD`), and
 * whether any of them flags Bengali support.
 */
export function languageCoverage(
  vendors: Vendor[],
  capability: Capability,
  language: string
): { vendorIds: string[]; anyBengali: boolean } {
  const base = language.toLowerCase().split('-')[0];
  const matches = vendorsForCapability(vendors, capability).filter((v) =>
    v.languages.some((l) => l.toLowerCase().split('-')[0] === base)
  );
  return {
    vendorIds: matches.map((v) => v.id),
    anyBengali: base === 'bn' && matches.some((v) => v.supportsBengali),
  };
}
