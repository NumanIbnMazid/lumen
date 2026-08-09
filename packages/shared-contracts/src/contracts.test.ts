import { describe, expect, it } from 'vitest';
import { EffectiveManagedConfig } from './config.js';
import { EntitlementSnapshot, SignedEntitlement, signedEnvelope } from './entitlements.js';
import { PlanRevision } from './plans.js';
import {
  AccuracyMode,
  SPEECHMATICS_BATCH_REGIONS,
  SPEECHMATICS_REALTIME_HOSTS,
  SPEECHMATICS_REALTIME_REGIONS,
  SPEECHMATICS_REGIONS,
  SpeechmaticsRegion,
  TranscriptLatencyMode,
} from './primitives.js';
import { PricingAlert, ProviderRateCard } from './providers.js';
import { Subscription, TrialGrant } from './subscription.js';
import { UsageEvent, UsageIngestRequest } from './usage.js';
import {
  Vendor,
  VendorChangeSideEffectPreview,
  VendorId,
  VendorRoutingPolicy,
} from './vendor-routing.js';

const config: EffectiveManagedConfig = {
  region: { value: 'eu1', locked: true },
  liveAccuracy: { value: 'enhanced', locked: true },
  batchAccuracy: { value: 'enhanced', locked: false, allowed: ['standard', 'enhanced'] },
  transcriptLatency: {
    value: 'accuracy',
    locked: false,
    allowed: ['speed', 'balanced', 'accuracy'],
  },
  recapModel: 'gpt-5-nano',
  chatModel: 'gemini-2.5-flash-lite',
  maxSpeakers: 10,
  speakerThreshold: 0.82,
  acousticMatchThreshold: 0.7,
  localContextAdvanceMs: 4000,
  speakerIdentitySource: 'vendor',
  sonioxEndpointing: {
    enabled: true,
    latencyAdjustmentLevel: 2,
    sensitivity: 0.3,
    maxDelayMs: 1500,
  },
  postMeetingBatchEnabled: false,
};

const planRevision: PlanRevision = {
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
  features: {
    aiAssistant: true,
    batchReprocess: true,
    cloudSync: true,
    export: true,
    teamAdmin: false,
  },
  technical: { ...config },
  effectiveFrom: 1_700_000_000_000,
  isPublic: true,
  paddlePriceId: null,
};

describe('config contracts', () => {
  it('accepts a fully specified managed config', () => {
    expect(EffectiveManagedConfig.parse(config)).toEqual(config);
  });

  it('defaults speaker identity to the DER-gated local engine', () => {
    expect(
      EffectiveManagedConfig.parse({ ...config, speakerIdentitySource: undefined })
        .speakerIdentitySource
    ).toBe('local');
  });

  it('rejects maxSpeakers out of range', () => {
    expect(() => EffectiveManagedConfig.parse({ ...config, maxSpeakers: 99 })).toThrow();
  });

  it('rejects speakerThreshold below floor', () => {
    expect(() => EffectiveManagedConfig.parse({ ...config, speakerThreshold: 0.1 })).toThrow();
  });

  it('enumerates accuracy and latency modes', () => {
    expect(AccuracyMode.options).toContain('enhanced');
    expect(TranscriptLatencyMode.options).toContain('balanced');
  });

  it('keeps current batch regions separate from realtime routing hosts', () => {
    expect(SPEECHMATICS_BATCH_REGIONS).toEqual(['eu1', 'eu2', 'us1', 'us2', 'au1']);
    expect(SPEECHMATICS_REGIONS).toBe(SPEECHMATICS_BATCH_REGIONS);
    expect(SPEECHMATICS_REALTIME_REGIONS).toEqual(['global', 'eu', 'us']);
    expect(SPEECHMATICS_REALTIME_HOSTS).toEqual([
      'global.rt.speechmatics.com',
      'eu.rt.speechmatics.com',
      'us.rt.speechmatics.com',
    ]);

    expect(SpeechmaticsRegion.parse('eu1')).toBe('eu1');
    expect(SpeechmaticsRegion.parse('us1')).toBe('us1');
    expect(SpeechmaticsRegion.parse('eu2')).toBe('eu2');
    expect(SpeechmaticsRegion.parse('us2')).toBe('us2');
    expect(SpeechmaticsRegion.parse('uk')).toBe('eu1');
    expect(SpeechmaticsRegion.parse('au1')).toBe('au1');
    expect(() => SpeechmaticsRegion.parse('ap-southeast')).toThrow();
  });
});

describe('plan revision contract', () => {
  it('parses a valid revision', () => {
    expect(PlanRevision.parse(planRevision).planSlug).toBe('pro');
  });

  it('defaults a plan profile to local speaker identity', () => {
    const technical = { ...planRevision.technical, speakerIdentitySource: undefined };
    expect(PlanRevision.parse({ ...planRevision, technical }).technical.speakerIdentitySource).toBe(
      'local'
    );
  });

  it('rejects a negative price', () => {
    expect(() => PlanRevision.parse({ ...planRevision, priceUsd: -1 })).toThrow();
  });

  it('rejects a non-positive concurrency limit', () => {
    expect(() => PlanRevision.parse({ ...planRevision, concurrencyLimit: 0 })).toThrow();
  });
});

describe('subscription + trial contracts', () => {
  it('parses a subscription pinned to a revision', () => {
    const sub: Subscription = {
      id: 'sub_1',
      userId: 'user_1',
      orgId: null,
      paddleSubscriptionId: 'pad_1',
      paddleCustomerId: null,
      status: 'active',
      planRevisionId: 'rev_pro_1',
      currentPeriodEnd: 1_800_000_000_000,
      createdAt: 1_700_000_000_000,
      canceledAt: null,
    };
    expect(Subscription.parse(sub).status).toBe('active');
  });

  it('parses a trial grant', () => {
    const t: TrialGrant = {
      id: 'trial_1',
      userId: 'user_1',
      minutes: 60,
      aiCredits: 200,
      deviceFingerprint: 'fp_abc',
      claimedAt: 1_700_000_000_000,
    };
    expect(TrialGrant.parse(t).minutes).toBe(60);
  });
});

describe('usage contracts', () => {
  const event: UsageEvent = {
    clientEventId: '11111111-1111-4111-8111-111111111111',
    userId: 'user_1',
    kind: 'stt.stream.tick',
    meetingId: 'meet_1',
    billableSeconds: 30,
    estCostUsd: 0.0028,
    createdAt: 1_700_000_000_000,
  };

  it('parses a usage event', () => {
    expect(UsageEvent.parse(event).kind).toBe('stt.stream.tick');
  });

  it('rejects a non-uuid clientEventId', () => {
    expect(() => UsageEvent.parse({ ...event, clientEventId: 'nope' })).toThrow();
  });

  it('accepts a batch ingest request', () => {
    expect(UsageIngestRequest.parse({ events: [event] }).events).toHaveLength(1);
  });

  it('accepts null optional token fields from desktop serde', () => {
    expect(
      UsageEvent.parse({
        ...event,
        inTokens: null,
        outTokens: null,
        billableSeconds: null,
      }).kind
    ).toBe('stt.stream.tick');
  });

  it('rejects an empty ingest batch', () => {
    expect(() => UsageIngestRequest.parse({ events: [] })).toThrow();
  });
});

describe('vendor routing contracts', () => {
  it('accepts new vendor ids without editing a closed enum', () => {
    expect(VendorId.parse('soniox')).toBe('soniox');
    expect(VendorId.parse('custom-vendor-1')).toBe('custom-vendor-1');
    expect(() => VendorId.parse('Speechmatics')).toThrow();
    expect(() => VendorId.parse('x')).toThrow();
  });

  it('accepts a vendor registry record with multilingual capabilities', () => {
    const vendor: Vendor = {
      id: 'soniox',
      displayName: 'Soniox',
      status: 'benchmark-only',
      capabilities: ['stt.live', 'diarization', 'language.detect'],
      regions: ['global'],
      languages: ['bn', 'en'],
      supportsBengali: true,
      supportsCodeSwitching: true,
      authMode: 'server-proxy',
      trainsOnCustomerData: false,
      updatedAt: 1_800_000_000_000,
    };

    expect(Vendor.parse(vendor)).toEqual(vendor);
  });

  it('accepts a routing policy with capability-level primary, fallbacks, and selectors', () => {
    const policy: VendorRoutingPolicy = {
      version: 3,
      routes: [
        {
          capability: 'stt.live',
          primaryVendorId: 'speechmatics',
          fallbackVendorIds: ['deepgram'],
          selectors: [{ kind: 'language', match: 'bn', vendorId: 'soniox' }],
          failoverAfterConsecutiveErrors: 2,
          enabled: true,
        },
        {
          capability: 'llm.recap',
          primaryVendorId: 'assemblyai',
          fallbackVendorIds: [],
          selectors: [],
          failoverAfterConsecutiveErrors: 3,
          enabled: true,
        },
      ],
      updatedAt: 1_800_000_000_000,
      updatedBy: 'admin@example.com',
    };

    expect(VendorRoutingPolicy.parse(policy)).toEqual(policy);
  });

  it('keeps usage metadata backward compatible while adding vendorId and capability', () => {
    const event: UsageEvent = {
      clientEventId: '11111111-1111-4111-8111-111111111111',
      userId: 'user_1',
      kind: 'stt.stream.tick',
      meetingId: 'meeting_1',
      billableSeconds: 60,
      estCostUsd: 0.0093,
      createdAt: 1_800_000_000_000,
      metadata: {
        provider: 'speechmatics',
        vendorId: 'soniox',
        capability: 'stt.live',
        channel: 'rt_multilingual',
        accuracy: 'enhanced',
        region: 'global',
      },
    };

    expect(UsageEvent.parse(event)).toEqual(event);
  });

  it('describes vendor-change side effects before an operator commits', () => {
    const preview: VendorChangeSideEffectPreview = {
      capability: 'stt.live',
      fromVendorId: 'speechmatics',
      toVendorId: 'soniox',
      rateCardsResolved: false,
      missingRateCardSkus: ['soniox:stt-live-multilingual'],
      marginDeltaP50: -0.04,
      marginDeltaP95: -0.09,
      plansBelowTarget: ['starter'],
      requiresPricingVerification: true,
    };

    expect(VendorChangeSideEffectPreview.parse(preview)).toEqual(preview);
  });
});

describe('provider + alert contracts', () => {
  it('parses a rate card', () => {
    const card: ProviderRateCard = {
      id: 'rc_1',
      provider: 'speechmatics',
      sku: 'rt_enhanced',
      unit: 'hour',
      unitCostUsd: 0.56,
      effectiveFrom: 1_700_000_000_000,
      source: 'pricing-page',
      verifiedAt: 1_700_000_000_000,
    };
    expect(ProviderRateCard.parse(card).unitCostUsd).toBe(0.56);
  });

  it('parses a pricing alert with signed delta', () => {
    const alert: PricingAlert = {
      id: 'al_1',
      provider: 'speechmatics',
      sku: 'rt_enhanced',
      unit: 'hour',
      previousUnitCostUsd: 0.56,
      observedUnitCostUsd: 0.62,
      deltaFraction: 0.107,
      status: 'pending',
      detectedAt: 1_700_000_000_000,
    };
    expect(PricingAlert.parse(alert).status).toBe('pending');
  });
});

describe('signed entitlement envelope', () => {
  const snapshot: EntitlementSnapshot = {
    userId: 'user_1',
    planSlug: 'pro',
    planRevisionId: 'rev_pro_1',
    status: 'active',
    includedMinutes: 1200,
    minutesUsed: 100,
    minutesRemaining: 1100,
    aiCredits: 6000,
    aiCreditsUsed: 10,
    aiCreditsRemaining: 5990,
    concurrencyLimit: 2,
    features: planRevision.features,
    byokEnabled: false,
    periodEnd: 1_800_000_000_000,
    issuedAt: 1_700_000_000_000,
    expiresAt: 1_700_600_000_000,
  };

  it('parses a signed entitlement', () => {
    const env: SignedEntitlement = {
      payload: snapshot,
      signature: 'base64sig',
      alg: 'ed25519',
      keyId: 'k1',
    };
    expect(SignedEntitlement.parse(env).payload.minutesRemaining).toBe(1100);
  });

  it('rejects a non-ed25519 algorithm', () => {
    const env = { payload: snapshot, signature: 's', alg: 'rsa', keyId: 'k1' };
    expect(() => SignedEntitlement.parse(env)).toThrow();
  });

  it('builds a generic envelope schema', () => {
    const Env = signedEnvelope(EntitlementSnapshot);
    expect(
      Env.parse({ payload: snapshot, signature: 's', alg: 'ed25519', keyId: 'k1' })
    ).toBeTruthy();
  });
});
