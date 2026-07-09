// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { SpeakerStudioEmptyState } from './SpeakerStudioEmptyState.js';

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

describe('SpeakerStudioEmptyState (LUM-0034 phase E)', () => {
  it('explains the record → name → recognise flow', () => {
    act(() => root?.render(<SpeakerStudioEmptyState />));
    const text = container?.textContent ?? '';
    expect(text).toContain('No voices yet');
    expect(text).toContain('Record a meeting');
    expect(text).toContain('Name a speaker');
    expect(text).toContain('recognises them next time');
    // Three onboarding steps.
    expect(container?.querySelectorAll('li').length).toBe(3);
  });

  it('renders the Live CTA only when a handler is provided', () => {
    act(() => root?.render(<SpeakerStudioEmptyState />));
    expect(container?.querySelector('button')).toBeNull();

    const onGoToLive = vi.fn();
    act(() => root?.render(<SpeakerStudioEmptyState onGoToLive={onGoToLive} />));
    const btn = container?.querySelector('button') as HTMLButtonElement | null;
    expect(btn?.textContent).toContain('Go to Live meeting');
    act(() => btn?.click());
    expect(onGoToLive).toHaveBeenCalledTimes(1);
  });
});
