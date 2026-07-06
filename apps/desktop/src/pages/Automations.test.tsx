// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { AutomationsPage } from './Automations.js';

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

describe('AutomationsPage (LUM-0034 phase C scaffold)', () => {
  it('renders the heading and a designed empty state', () => {
    act(() => root?.render(<AutomationsPage />));
    const text = container?.textContent ?? '';
    expect(text).toContain('Automations');
    expect(text).toContain('Nothing automated yet');
  });
});
