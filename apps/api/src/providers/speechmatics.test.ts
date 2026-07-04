import { describe, expect, it } from 'vitest';
import { batchTempKeyRegion } from './speechmatics.js';

describe('batchTempKeyRegion', () => {
  it('maps SaaS portal regions to management API batch temp-key regions', () => {
    expect(batchTempKeyRegion('eu1')).toBe('eu');
    expect(batchTempKeyRegion('eu2')).toBe('eu');
    expect(batchTempKeyRegion('uk')).toBe('eu');
    expect(batchTempKeyRegion('us1')).toBe('usa');
    expect(batchTempKeyRegion('us2')).toBe('usa');
    expect(batchTempKeyRegion('au1')).toBe('au');
  });
});
