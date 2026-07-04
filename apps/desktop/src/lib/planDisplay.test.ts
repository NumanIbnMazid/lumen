import { describe, expect, it } from 'vitest';
import { formatPlanName, planFeatureSummary } from './planDisplay.js';

describe('planDisplay', () => {
  it('maps plan slugs to labels', () => {
    expect(formatPlanName('pro')).toBe('Pro');
    expect(formatPlanName('none')).toBe('No plan');
    expect(formatPlanName('trial')).toBe('Free trial');
  });

  it('summarizes enabled features', () => {
    expect(
      planFeatureSummary({
        aiAssistant: true,
        batchReprocess: false,
        cloudSync: true,
        export: true,
        teamAdmin: false,
      })
    ).toEqual(['Cloud sync', 'AI assistant', 'Export']);
  });
});
