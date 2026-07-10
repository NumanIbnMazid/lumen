// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { ActiveSpeakerIndicator } from './ActiveSpeakerIndicator.js';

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

describe('ActiveSpeakerIndicator (LUM-0034 phase F / LUM-0068)', () => {
  it('shows the speaker name and the plain-language identity state', () => {
    act(() => root?.render(<ActiveSpeakerIndicator name="Rashid" status="auto" speaking />));
    const text = container?.textContent ?? '';
    expect(text).toContain('Rashid');
    expect(text).toContain('Recognised'); // auto → Recognised (shared vocabulary)
  });

  it('maps each match status to its label', () => {
    act(() => root?.render(<ActiveSpeakerIndicator name="Speaker 2" status="unknown" />));
    expect(container?.textContent).toContain('Unidentified');
    act(() => root?.render(<ActiveSpeakerIndicator name="Nadia" status="manual" />));
    expect(container?.textContent).toContain('Confirmed');
  });

  it('announces the active speaker for screen readers', () => {
    act(() => root?.render(<ActiveSpeakerIndicator name="Rashid" status="auto" speaking />));
    // <output> carries an implicit status role; assert the semantic element.
    const region = container?.querySelector('output');
    expect(region).not.toBeNull();
    expect(region?.getAttribute('aria-live')).toBe('polite');
    expect(region?.getAttribute('aria-label')).toBe('Speaking: Rashid — Recognised');
  });

  it('pulses only while speaking (reduced-motion handled in CSS)', () => {
    act(() => root?.render(<ActiveSpeakerIndicator name="Rashid" status="auto" speaking />));
    expect(container?.querySelector('.lumen-speaking-dot--live')).not.toBeNull();
    act(() =>
      root?.render(<ActiveSpeakerIndicator name="Rashid" status="auto" speaking={false} />)
    );
    expect(container?.querySelector('.lumen-speaking-dot--live')).toBeNull();
    expect(container?.querySelector('.lumen-speaking-dot')).not.toBeNull();
  });
});
