// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { LanguageChip } from './LanguageChip.js';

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

const text = () => container?.textContent ?? '';

describe('LanguageChip (LUM-0034 phase D / LUM-0051)', () => {
  it('shows the manual language label', () => {
    act(() => root?.render(<LanguageChip selected="bn" />));
    expect(text()).toContain('Bengali');
  });

  it('shows "Auto" before detection resolves', () => {
    act(() => root?.render(<LanguageChip selected="auto" />));
    expect(text()).toContain('Auto');
    expect(text()).not.toContain('·');
  });

  it('surfaces the detected language once auto resolves', () => {
    act(() => root?.render(<LanguageChip selected="auto" detected="bn" />));
    expect(text()).toContain('Auto · Bengali');
  });
});
