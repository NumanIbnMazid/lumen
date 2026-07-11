import { describe, expect, it } from 'vitest';
import { isAutoLanguage, resolveEffectiveLanguage } from './language.js';
import { defaultRoutingPolicy, resolveVendorChain } from './routing.js';

describe('isAutoLanguage', () => {
  it('treats undefined, empty, and "auto" (any case) as auto', () => {
    expect(isAutoLanguage(undefined)).toBe(true);
    expect(isAutoLanguage('')).toBe(true);
    expect(isAutoLanguage('  ')).toBe(true);
    expect(isAutoLanguage('AUTO')).toBe(true);
    expect(isAutoLanguage('en')).toBe(false);
    expect(isAutoLanguage('bn-BD')).toBe(false);
  });
});

describe('resolveEffectiveLanguage', () => {
  it('lets a manual selection override detection', () => {
    expect(
      resolveEffectiveLanguage({ declared: 'en', detected: { language: 'bn', confidence: 0.99 } })
    ).toEqual({ language: 'en', source: 'manual' });
  });

  it('uses a confident detection when set to auto', () => {
    expect(
      resolveEffectiveLanguage({ declared: 'auto', detected: { language: 'bn', confidence: 0.8 } })
    ).toEqual({ language: 'bn', source: 'detected' });
  });

  it('falls back when auto and detection is missing or low-confidence', () => {
    expect(resolveEffectiveLanguage({ declared: 'auto', detected: null })).toEqual({
      language: 'en',
      source: 'fallback',
    });
    expect(
      resolveEffectiveLanguage({
        declared: 'auto',
        detected: { language: 'bn', confidence: 0.3 },
        fallback: 'en',
      })
    ).toEqual({ language: 'en', source: 'fallback' });
  });

  it('honors a custom fallback and treats a detected "auto"/empty as no detection', () => {
    expect(
      resolveEffectiveLanguage({
        declared: '',
        detected: { language: 'auto', confidence: 1 },
        fallback: 'hi',
      })
    ).toEqual({ language: 'hi', source: 'fallback' });
    expect(
      // `declared` omitted entirely — the auto path when the user never picked.
      resolveEffectiveLanguage({ detected: { language: '', confidence: 1 }, fallback: 'FR' })
    ).toEqual({ language: 'fr', source: 'fallback' });
  });

  it('respects a custom minConfidence threshold', () => {
    const detected = { language: 'bn', confidence: 0.6 };
    expect(
      resolveEffectiveLanguage({ declared: 'auto', detected, minConfidence: 0.7 }).source
    ).toBe('fallback');
    expect(
      resolveEffectiveLanguage({ declared: 'auto', detected, minConfidence: 0.5 }).source
    ).toBe('detected');
  });

  it('feeds routing so a detected bn hits the bn selector (Speechmatics)', () => {
    const eff = resolveEffectiveLanguage({
      declared: 'auto',
      detected: { language: 'bn', confidence: 0.9 },
    });
    const policy = defaultRoutingPolicy(0);
    const chain = resolveVendorChain(policy, 'stt.batch', { language: eff.language });
    expect(chain[0]).toBe('speechmatics');
  });
});
