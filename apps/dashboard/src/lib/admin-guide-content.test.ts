import { describe, expect, it } from 'vitest';
import { ADMIN_GUIDES, getAdminGuide } from './admin-guide-content.js';

describe('admin-guide-content', () => {
  it('exposes guides for all complex admin surfaces', () => {
    expect(Object.keys(ADMIN_GUIDES).sort()).toEqual(
      [
        'bulk-config',
        'config-rollouts',
        'finance',
        'managed-config',
        'plan-studio',
        'pricing-inbox',
        'vendor-ops',
      ].sort()
    );
  });

  it('returns non-empty sections', () => {
    const guide = getAdminGuide('config-rollouts');
    expect(guide.sections.length).toBeGreaterThan(0);
    expect(guide.summary.length).toBeGreaterThan(20);
  });
});
