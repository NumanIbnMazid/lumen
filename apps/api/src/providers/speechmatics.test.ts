import { describe, expect, it } from 'vitest';
import { batchTempKeyRegion, realtimeWssUrl } from './speechmatics.js';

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

describe('realtimeWssUrl', () => {
  it('only constructs current Speechmatics realtime production hosts', () => {
    expect(realtimeWssUrl('eu1')).toBe('wss://eu.rt.speechmatics.com/v2');
    expect(realtimeWssUrl('us1')).toBe('wss://us.rt.speechmatics.com/v2');

    // Legacy shared-region values must land on a current endpoint. They must
    // never resurrect the retired eu2.rt or au.rt hostnames.
    expect(realtimeWssUrl('eu2')).toBe('wss://eu.rt.speechmatics.com/v2');
    expect(realtimeWssUrl('us2')).toBe('wss://us.rt.speechmatics.com/v2');
    expect(realtimeWssUrl('uk')).toBe('wss://eu.rt.speechmatics.com/v2');
    expect(realtimeWssUrl('au1')).toBe('wss://global.rt.speechmatics.com/v2');
    expect(realtimeWssUrl('ap-southeast' as Parameters<typeof realtimeWssUrl>[0])).toBe(
      'wss://global.rt.speechmatics.com/v2'
    );

    const urls = ['eu1', 'eu2', 'us1', 'us2', 'uk', 'au1'].map((region) =>
      realtimeWssUrl(region as Parameters<typeof realtimeWssUrl>[0])
    );
    expect(new Set(urls)).toEqual(
      new Set([
        'wss://global.rt.speechmatics.com/v2',
        'wss://eu.rt.speechmatics.com/v2',
        'wss://us.rt.speechmatics.com/v2',
      ])
    );
    expect(urls.every((url) => !url.includes('eu2.rt.') && !url.includes('au.rt.'))).toBe(true);
  });
});
