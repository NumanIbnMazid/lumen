import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { transparencyToAlphaMult } from '../lib/documentTheme.js';
import { AccentPicker, GlassLevelControl, TransparencySlider } from './AppearancePanel.js';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

// The Settings → Theme controls apply appearance LIVE: each handler both calls
// its onChange (persisted to Rust settings) AND imperatively updates the document
// so the whole app reskins instantly, before any IPC round-trip. That optimistic
// DOM write is the signature configurable-appearance feature (LUM-0034) and had
// no handler-level coverage — only the token *values* were tested. These lock the
// wiring: a refactor that drops the imperative update would fail here instead of
// silently shipping a picker that "does nothing until restart".

describe('AppearancePanel controls apply appearance live', () => {
  let container: HTMLDivElement;
  let root: Root;

  beforeEach(() => {
    container = document.createElement('div');
    document.body.appendChild(container);
    root = createRoot(container);
    // These tests mutate the shared <html>; reset so order can't bleed.
    document.documentElement.removeAttribute('data-accent');
    document.documentElement.removeAttribute('data-glass');
    document.documentElement.style.removeProperty('--lumen-glass-alpha-mult');
  });

  afterEach(async () => {
    await act(async () => {
      root.unmount();
    });
    container.remove();
  });

  function clickRadio(match: (b: Element) => boolean): void {
    const btn = [...container.querySelectorAll('[role="radio"]')].find(match);
    expect(btn, 'radio option not found').toBeTruthy();
    btn?.dispatchEvent(new MouseEvent('click', { bubbles: true }));
  }

  it('AccentPicker: clicking a swatch calls onChange and sets data-accent live', async () => {
    const onChange = vi.fn();
    await act(async () => {
      root.render(<AccentPicker value="iris" onChange={onChange} />);
    });
    await act(async () => {
      clickRadio((b) => b.getAttribute('title') === 'Ember');
    });
    expect(onChange).toHaveBeenCalledWith('ember');
    expect(document.documentElement.getAttribute('data-accent')).toBe('ember');
  });

  it('GlassLevelControl: choosing "Off" calls onChange and sets data-glass=off (a11y opaque)', async () => {
    const onChange = vi.fn();
    await act(async () => {
      root.render(<GlassLevelControl value="standard" onChange={onChange} />);
    });
    await act(async () => {
      clickRadio((b) => b.textContent?.trim() === 'Off');
    });
    expect(onChange).toHaveBeenCalledWith('off');
    expect(document.documentElement.getAttribute('data-glass')).toBe('off');
  });

  it('TransparencySlider: moving the slider writes the alpha-mult CSS var', async () => {
    const onChange = vi.fn();
    await act(async () => {
      root.render(<TransparencySlider value={50} onChange={onChange} />);
    });
    const input = container.querySelector('input[type="range"]') as HTMLInputElement;
    expect(input).toBeTruthy();
    // Bypass React's value tracker so the controlled input actually fires onChange.
    const setValue = Object.getOwnPropertyDescriptor(
      window.HTMLInputElement.prototype,
      'value'
    )?.set;
    await act(async () => {
      setValue?.call(input, '80');
      input.dispatchEvent(new Event('input', { bubbles: true }));
    });
    expect(onChange).toHaveBeenCalledWith(80);
    expect(document.documentElement.style.getPropertyValue('--lumen-glass-alpha-mult')).toBe(
      transparencyToAlphaMult(80).toFixed(3)
    );
  });

  it('TransparencySlider is inert (disabled) when glass is off', async () => {
    const onChange = vi.fn();
    await act(async () => {
      root.render(<TransparencySlider value={50} disabled onChange={onChange} />);
    });
    const input = container.querySelector('input[type="range"]') as HTMLInputElement;
    expect(input.disabled).toBe(true);
  });
});
