// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { SpeakerIdentityLegend } from './SpeakerIdentityLegend.js';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let container: HTMLDivElement | null = null;
let root: Root | null = null;

beforeEach(() => {
  container = document.createElement('div');
  document.body.appendChild(container);
  root = createRoot(container);
});

afterEach(() => {
  act(() => root?.unmount());
  container?.remove();
  container = null;
  root = null;
});

describe('SpeakerIdentityLegend (LUM-0034 phase E)', () => {
  it('explains all three acoustic identity states', () => {
    act(() => root?.render(<SpeakerIdentityLegend />));
    const text = container?.textContent ?? '';
    // Matches the shared matchStatusLabel vocabulary (speakerDisplay.ts).
    expect(text).toContain('Recognised');
    expect(text).toContain('Confirmed');
    expect(text).toContain('Unidentified');
  });

  it('states the core "never guess" behaviour of the confidence gate', () => {
    act(() => root?.render(<SpeakerIdentityLegend />));
    const text = (container?.textContent ?? '').toLowerCase();
    expect(text).toContain('unnamed');
    expect(text).toContain('trains it');
  });

  it('exposes an accessible region label and one row per state', () => {
    act(() => root?.render(<SpeakerIdentityLegend />));
    const region = container?.querySelector('[aria-label="How Lumen identifies speakers"]');
    expect(region).not.toBeNull();
    expect(container?.querySelectorAll('li').length).toBe(3);
  });

  it('can start as a one-line question that opens on request', () => {
    act(() => root?.render(<SpeakerIdentityLegend defaultOpen={false} />));
    const toggle = container?.querySelector('button');
    const body = container?.querySelector<HTMLElement>(
      `#${CSS.escape(toggle?.getAttribute('aria-controls') ?? '')}`
    );
    expect(toggle?.textContent).toContain('How Lumen identifies voices');
    expect(toggle?.getAttribute('aria-expanded')).toBe('false');
    expect(body?.hidden).toBe(true);
    act(() => toggle?.click());
    expect(toggle?.getAttribute('aria-expanded')).toBe('true');
    expect(body?.hidden).toBe(false);
  });
});
