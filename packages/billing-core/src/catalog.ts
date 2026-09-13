import type {
  AccuracyMode,
  PlanFeatureFlags,
  PlanRevision,
  PlanTechnicalProfile,
  ProviderRateCard,
  SpeechmaticsRegion,
  TranscriptLatencyMode,
} from '@lumen/shared-contracts';
import { DEFAULT_SONIOX_ENDPOINTING } from '@lumen/shared-contracts';
import type { RateLookup } from './drift.js';

const OFFICIAL_VENDOR_URL: Partial<Record<ProviderRateCard['provider'], string>> = {
  speechmatics: 'https://www.speechmatics.com/pricing',
  assemblyai: 'https://www.assemblyai.com/pricing',
  soniox: 'https://soniox.com/pricing/',
  elevenlabs: 'https://elevenlabs.io/pricing/api',
};

/**
 * Seed vendor rates (USD), captured 2026 from public pricing. These are the
 * starting figures for the dashboard rate cards; the drift detector reconciles
 * them against real invoices/usage over time.
 */
export const SEED_RATE_CARDS: ProviderRateCard[] = [
  card('rc_sm_rt_enh', 'speechmatics', 'rt_enhanced', 'hour', 0.56),
  card('rc_sm_rt_std', 'speechmatics', 'rt_standard', 'hour', 0.24),
  card('rc_sm_b_enh', 'speechmatics', 'batch_enhanced', 'hour', 0.4),
  card('rc_sm_b_std', 'speechmatics', 'batch_standard', 'hour', 0.24),
  card('rc_aai_nano_in', 'assemblyai', 'llm:gpt-5-nano', 'mtok_in', 0.05),
  card('rc_aai_nano_out', 'assemblyai', 'llm:gpt-5-nano', 'mtok_out', 0.4),
  card('rc_aai_flash_in', 'assemblyai', 'llm:gemini-2.5-flash-lite', 'mtok_in', 0.1),
  card('rc_aai_flash_out', 'assemblyai', 'llm:gemini-2.5-flash-lite', 'mtok_out', 0.4),
  // Soniox is single-tier real-time pricing (no standard/enhanced split) —
  // both SKUs seed at the same published rate (LUM-0062 managed relay vendor).
  card('rc_snx_rt_enh', 'soniox', 'rt_enhanced', 'hour', 0.12),
  card('rc_snx_rt_std', 'soniox', 'rt_standard', 'hour', 0.12),
  // ElevenLabs Scribe v2 Realtime standard API PAYG rate (no diarization —
  // routed to it only where the plan doesn't need speaker labels).
  card('rc_el_rt_enh', 'elevenlabs', 'rt_enhanced', 'hour', 0.39),
  card('rc_el_rt_std', 'elevenlabs', 'rt_standard', 'hour', 0.39),
];

function card(
  id: string,
  provider: ProviderRateCard['provider'],
  sku: string,
  unit: ProviderRateCard['unit'],
  unitCostUsd: number
): ProviderRateCard {
  return {
    id,
    provider,
    sku,
    unit,
    unitCostUsd,
    effectiveFrom: 0,
    source: OFFICIAL_VENDOR_URL[provider] ?? 'manual',
    verifiedAt: 0,
  };
}

/** Missing pricing is not a free rate; callers may defer accounting until configured. */
export class MissingRateCardError extends Error {
  constructor(
    readonly vendorId: ProviderRateCard['provider'],
    readonly sku: string
  ) {
    super(`no rate card for ${vendorId}/${sku}`);
    this.name = 'MissingRateCardError';
  }
}

/** Build a {@link RateLookup} from a set of rate cards (first match wins). */
export function makeRateLookup(cards: readonly ProviderRateCard[]): RateLookup {
  return (provider, sku) => {
    const hit = cards.find((c) => c.provider === provider && c.sku === sku);
    if (!hit) throw new MissingRateCardError(provider, sku);
    return hit.unitCostUsd;
  };
}

function profile(opts: {
  region?: SpeechmaticsRegion;
  liveAccuracy: AccuracyMode;
  liveLocked: boolean;
  batchAccuracy: AccuracyMode;
  latency: TranscriptLatencyMode;
  latencyLocked: boolean;
  maxSpeakers: number;
  recapModel?: string;
  chatModel?: string;
}): PlanTechnicalProfile {
  const accuracyAllowed: AccuracyMode[] = ['standard', 'enhanced'];
  const latencyAllowed: TranscriptLatencyMode[] = ['speed', 'balanced', 'accuracy'];
  return {
    region: { value: opts.region ?? 'eu1', locked: true },
    liveAccuracy: opts.liveLocked
      ? { value: opts.liveAccuracy, locked: true }
      : { value: opts.liveAccuracy, locked: false, allowed: accuracyAllowed },
    batchAccuracy: { value: opts.batchAccuracy, locked: false, allowed: accuracyAllowed },
    transcriptLatency: opts.latencyLocked
      ? { value: opts.latency, locked: true }
      : { value: opts.latency, locked: false, allowed: latencyAllowed },
    recapModel: opts.recapModel ?? 'gpt-5-nano',
    chatModel: opts.chatModel ?? 'gemini-2.5-flash-lite',
    maxSpeakers: opts.maxSpeakers,
    speakerThreshold: 0.82,
    // 0.55 → 0.40, 2026-08-07 (LUM-0209). 0.55 was below the accuracy floor on
    // both fixtures — LibriSpeech-20 F1 0.929 against a 0.93 floor, AMI 0.864
    // against 0.90 — and split four real participants into nine clusters. 0.40
    // is the only value in the sweep clearing both floors (0.944 and 0.905).
    //
    // The earlier reasoning here was that a labelled 15-reader Soniox replay
    // merged two adjacent readers at 0.50, so 0.55 was safer. That measurement
    // could see merging, because two readers becoming one is loud, but not
    // over-splitting, because an over-split cluster is never promoted and was
    // assumed invisible. It is not invisible: it renders as an "Unknown
    // speaker" row, which is what users have been reporting (LUM-0206).
    //
    // This is the fallback for a plan that sets nothing. It stays tunable per
    // plan and per user from the dashboard, which is the right place for a
    // deployment whose audio is cleaner than a meeting.
    acousticMatchThreshold: 0.4,
    // The 20-reader A/B retained more people at this 4 s advance than at 2 s,
    // while retaining the overlap needed for speaker-boundary evidence.
    localContextAdvanceMs: 4_000,
    speakerIdentitySource: 'local',
    sonioxEndpointing: { ...DEFAULT_SONIOX_ENDPOINTING },
    postMeetingBatchEnabled: false,
  };
}

const features = (f: Partial<PlanFeatureFlags>): PlanFeatureFlags => ({
  aiAssistant: false,
  batchReprocess: false,
  cloudSync: false,
  export: true,
  teamAdmin: false,
  ...f,
});

/**
 * The illustrative launch ladder. Numbers are a defensible starting point to be
 * validated against beta P95 telemetry before locking (see docs/phase2/10).
 */
export const DEFAULT_PLAN_REVISIONS: PlanRevision[] = [
  {
    id: 'rev_trial_1',
    planSlug: 'trial',
    version: 1,
    displayName: 'Free trial',
    priceUsd: 0,
    billingInterval: 'month',
    includedMinutes: 60,
    aiCredits: 200,
    overageUsdPerHour: 0,
    concurrencyLimit: 1,
    features: features({ aiAssistant: true }),
    technical: profile({
      liveAccuracy: 'standard',
      liveLocked: true,
      batchAccuracy: 'standard',
      latency: 'speed',
      latencyLocked: true,
      maxSpeakers: 20,
    }),
    effectiveFrom: 0,
    isPublic: false,
    paddlePriceId: null,
  },
  {
    id: 'rev_starter_1',
    planSlug: 'starter',
    version: 1,
    displayName: 'Starter',
    priceUsd: 12,
    billingInterval: 'month',
    includedMinutes: 480,
    aiCredits: 1500,
    overageUsdPerHour: 0.9,
    concurrencyLimit: 1,
    features: features({ aiAssistant: true, cloudSync: true }),
    technical: profile({
      liveAccuracy: 'standard',
      liveLocked: true,
      batchAccuracy: 'standard',
      latency: 'balanced',
      latencyLocked: true,
      maxSpeakers: 20,
    }),
    effectiveFrom: 0,
    isPublic: true,
    paddlePriceId: null,
  },
  {
    id: 'rev_pro_1',
    planSlug: 'pro',
    version: 1,
    displayName: 'Pro',
    priceUsd: 29,
    billingInterval: 'month',
    includedMinutes: 1200,
    aiCredits: 6000,
    overageUsdPerHour: 0.9,
    concurrencyLimit: 2,
    features: features({ aiAssistant: true, batchReprocess: true, cloudSync: true }),
    technical: profile({
      liveAccuracy: 'enhanced',
      liveLocked: false,
      batchAccuracy: 'enhanced',
      latency: 'accuracy',
      latencyLocked: false,
      maxSpeakers: 20,
    }),
    effectiveFrom: 0,
    isPublic: true,
    paddlePriceId: null,
  },
  {
    id: 'rev_team_1',
    planSlug: 'team',
    version: 1,
    displayName: 'Team',
    priceUsd: 79,
    billingInterval: 'month',
    includedMinutes: 2400,
    aiCredits: 12000,
    overageUsdPerHour: 0.9,
    concurrencyLimit: 5,
    features: features({
      aiAssistant: true,
      batchReprocess: true,
      cloudSync: true,
      teamAdmin: true,
    }),
    technical: profile({
      liveAccuracy: 'enhanced',
      liveLocked: false,
      batchAccuracy: 'enhanced',
      latency: 'accuracy',
      latencyLocked: false,
      maxSpeakers: 20,
    }),
    effectiveFrom: 0,
    isPublic: true,
    paddlePriceId: null,
  },
];
