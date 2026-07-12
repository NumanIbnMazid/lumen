// @vitest-environment happy-dom
import { describe, expect, it } from 'vitest';
import {
  DEFAULT_APPEARANCE,
  applyDocumentAppearance,
  applyDocumentTheme,
  clampTransparency,
  isAccentKey,
  isGlassLevel,
  transparencyToAlphaMult,
} from './documentTheme.js';

describe('configurable appearance (LUM-0034)', () => {
  it('slider midpoint preserves the authored look exactly (mult 1.0)', () => {
    // The whole migration story: existing users see zero visual change.
    expect(transparencyToAlphaMult(50)).toBe(1);
  });

  it('solid end is frosted-opaque, clear end never fully invisible', () => {
    // Apple beta-3 lesson: default frosted; clear is bounded so text always
    // keeps a tint film beneath it (WCAG over unknown backdrops).
    expect(transparencyToAlphaMult(0)).toBeCloseTo(1.8);
    expect(transparencyToAlphaMult(100)).toBeCloseTo(0.35);
    expect(transparencyToAlphaMult(100)).toBeGreaterThan(0);
  });

  it('clamps garbage transparency values into the slider range', () => {
    expect(clampTransparency(-20)).toBe(0);
    expect(clampTransparency(400)).toBe(100);
    expect(clampTransparency(Number.NaN)).toBe(50);
    expect(clampTransparency('nope')).toBe(50);
    expect(clampTransparency(undefined)).toBe(50);
  });

  it('type guards accept the known sets and reject junk', () => {
    expect(isGlassLevel('standard')).toBe(true);
    expect(isGlassLevel('off')).toBe(true);
    expect(isGlassLevel('mega')).toBe(false);
    expect(isGlassLevel(3)).toBe(false);
    expect(isAccentKey('iris')).toBe(true);
    expect(isAccentKey('ember')).toBe(true);
    expect(isAccentKey('neon')).toBe(false);
  });

  it('applyDocumentAppearance writes all four channels to <html>', () => {
    applyDocumentAppearance({
      theme: 'aurora',
      glassLevel: 'prominent',
      panelTransparency: 75,
      accent: 'horizon',
    });
    const el = document.documentElement;
    expect(el.getAttribute('data-theme')).toBe('aurora');
    expect(el.getAttribute('data-glass')).toBe('prominent');
    expect(el.getAttribute('data-accent')).toBe('horizon');
    expect(el.style.getPropertyValue('--lumen-glass-alpha-mult')).toBe(
      transparencyToAlphaMult(75).toFixed(3)
    );
  });

  it('defaults resolve to the pre-redesign behavior', () => {
    applyDocumentAppearance(DEFAULT_APPEARANCE);
    const el = document.documentElement;
    // system resolves per OS; glass + accent land on the authored defaults.
    expect(el.getAttribute('data-glass')).toBe('standard');
    expect(el.getAttribute('data-accent')).toBe('iris');
    expect(el.style.getPropertyValue('--lumen-glass-alpha-mult')).toBe('1.000');
  });

  // theme-boot.js paints an inline body/html background before the bundle loads;
  // if left in place it wins over the theme-reactive CSS and a dark→light theme
  // switch leaves the gutter dark. applyDocumentAppearance must drop it so the
  // `var(--lumen-bg-deep)` rules govern (verified in-browser; this locks it).
  it('clears the boot-time inline background so themed CSS governs', () => {
    document.documentElement.style.backgroundColor = '#07070b';
    document.body.style.backgroundColor = '#07070b';
    applyDocumentAppearance({ ...DEFAULT_APPEARANCE, theme: 'daybreak' });
    expect(document.documentElement.style.backgroundColor).toBe('');
    expect(document.body.style.backgroundColor).toBe('');
  });

  it('applyDocumentTheme also clears the boot-time inline background', () => {
    document.body.style.backgroundColor = '#07070b';
    applyDocumentTheme('daybreak');
    expect(document.body.style.backgroundColor).toBe('');
  });
});
