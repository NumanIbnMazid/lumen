import { describe, expect, it } from 'vitest';
import {
  planRevisionModalInitKey,
  shouldInitializePlanRevisionDraft,
} from './planRevisionModalInit.js';

describe('planRevisionModalInit', () => {
  it('builds a stable key while open', () => {
    expect(
      planRevisionModalInitKey({
        open: true,
        mode: 'create',
        initialBaseId: 'rev_starter_1',
        suggestedPriceUsd: 12,
      })
    ).toBe('create::rev_starter_1:12');
  });

  it('does not re-init when only background data would refresh', () => {
    const key = planRevisionModalInitKey({
      open: true,
      mode: 'create',
      initialBaseId: 'rev_starter_1',
    });
    expect(shouldInitializePlanRevisionDraft(true, key, key)).toBe(false);
  });

  it('re-inits when modal opens with a new fork target', () => {
    const first = planRevisionModalInitKey({
      open: true,
      mode: 'create',
      initialBaseId: 'rev_a',
    });
    const second = planRevisionModalInitKey({
      open: true,
      mode: 'create',
      initialBaseId: 'rev_b',
    });
    expect(shouldInitializePlanRevisionDraft(true, first, second)).toBe(true);
  });
});
