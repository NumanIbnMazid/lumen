import {
  DEFAULT_PLAN_REVISIONS,
  SEED_RATE_CARDS,
  mergeTechnicalProfile,
  revisionTechnicalMarginDelta,
} from '@lumen/billing-core';
import { describe, expect, it } from 'vitest';

describe('mergeTechnicalProfile', () => {
  it('merges partial policy updates', () => {
    const proPlan = DEFAULT_PLAN_REVISIONS.find((p) => p.id === 'rev_pro_1');
    expect(proPlan).toBeDefined();
    if (!proPlan) return;
    const base = proPlan.technical;
    const merged = mergeTechnicalProfile(base, {
      liveAccuracy: { value: 'enhanced', locked: true },
    });
    expect(merged.liveAccuracy.value).toBe('enhanced');
    expect(merged.batchAccuracy.value).toBe(base.batchAccuracy.value);
  });

  it('merges the Soniox endpoint policy atomically', () => {
    const plan = DEFAULT_PLAN_REVISIONS.find((p) => p.id === 'rev_pro_1');
    expect(plan).toBeDefined();
    if (!plan) return;
    const merged = mergeTechnicalProfile(plan.technical, {
      sonioxEndpointing: {
        enabled: true,
        latencyAdjustmentLevel: 1,
        sensitivity: 0.1,
        maxDelayMs: 1_000,
      },
    });
    expect(merged.sonioxEndpointing).toEqual({
      enabled: true,
      latencyAdjustmentLevel: 1,
      sensitivity: 0.1,
      maxDelayMs: 1_000,
    });
  });
});

describe('revisionTechnicalMarginDelta', () => {
  it('shows margin drop when enabling post-meeting batch', () => {
    const plan = DEFAULT_PLAN_REVISIONS.find((p) => p.id === 'rev_pro_1');
    expect(plan).toBeDefined();
    if (!plan) return;
    const technicalAfter = {
      ...plan.technical,
      postMeetingBatchEnabled: true,
    };
    const impact = revisionTechnicalMarginDelta(plan, technicalAfter, SEED_RATE_CARDS);
    expect(impact.marginDeltaFraction).toBeLessThan(0);
    expect(impact.after.cogsUsd).toBeGreaterThan(impact.before.cogsUsd);
  });
});
