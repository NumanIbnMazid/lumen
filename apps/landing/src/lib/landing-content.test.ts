import { describe, expect, it } from 'vitest';
import { LANDING_HERO, LANDING_META, LANDING_VALUE_PROPS } from './landing-content.js';

describe('landing content', () => {
  it('states the decided positioning: multilingual + auto-detect, correction-trained, cross-device', () => {
    const blob = [
      LANDING_HERO.eyebrow,
      LANDING_HERO.headline,
      LANDING_HERO.subhead,
      ...LANDING_VALUE_PROPS.flatMap((v) => [v.title, v.body]),
    ]
      .join(' ')
      .toLowerCase();
    expect(blob).toMatch(/language/); // multilingual-first
    expect(blob).toMatch(/detect/); // auto language detection
    expect(blob).toMatch(/switch|mixed|code-switch/); // mixed-language sessions in general
    expect(blob).toContain('bengali'); // first-class member, mentioned once
    expect(blob).toMatch(/correct/); // correction-trained wedge
    expect(blob).toMatch(/sync|device/); // cross-device memory
    // Guard against re-drifting into a single-language identity: Bengali/Bangla
    // must not headline the hero.
    const hero = `${LANDING_HERO.eyebrow} ${LANDING_HERO.headline}`.toLowerCase();
    expect(hero).not.toMatch(/bangla|bengali/);
  });

  it('has a real CTA to the trial checkout', () => {
    expect(LANDING_HERO.primaryCta.href).toBe('/checkout?plan=trial');
    expect(LANDING_HERO.primaryCta.label.length).toBeGreaterThan(0);
  });

  it('ships at least three value props, each with title and body', () => {
    expect(LANDING_VALUE_PROPS.length).toBeGreaterThanOrEqual(3);
    for (const v of LANDING_VALUE_PROPS) {
      expect(v.title.length).toBeGreaterThan(0);
      expect(v.body.length).toBeGreaterThan(20);
    }
  });

  it('carries SEO meta aligned to the positioning', () => {
    expect(LANDING_META.title.toLowerCase()).toContain('multilingual');
    expect(LANDING_META.description.toLowerCase()).toMatch(/languages/);
    expect(LANDING_META.description.toLowerCase()).toMatch(/auto-detect|detect/);
    expect(LANDING_META.url).toMatch(/^https:\/\//);
  });
});
