// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let mockState: { status: string; transcriptionBackend: string | null } = {
  status: 'idle',
  transcriptionBackend: null,
};
vi.mock('../hooks/useRecording.js', () => ({
  useRecordingStable: () => mockState,
}));

import { VendorIndicator, vendorLabel } from './VendorIndicator.js';

describe('vendorLabel', () => {
  it('maps known ids and title-cases unknown ones', () => {
    expect(vendorLabel('speechmatics')).toBe('Speechmatics');
    expect(vendorLabel('soniox')).toBe('Soniox');
    expect(vendorLabel('acme')).toBe('Acme');
    expect(vendorLabel(null)).toBe('Unknown');
  });
});

describe('VendorIndicator', () => {
  let container: HTMLDivElement;
  let root: Root;
  beforeEach(() => {
    container = document.createElement('div');
    document.body.appendChild(container);
    root = createRoot(container);
  });
  afterEach(() => {
    act(() => root.unmount());
    container.remove();
  });

  it('hides when idle', () => {
    mockState = { status: 'idle', transcriptionBackend: 'soniox' };
    act(() => root.render(<VendorIndicator />));
    expect(container.querySelector('[data-testid="vendor-indicator"]')).toBeNull();
  });

  it('shows the active vendor while recording', () => {
    mockState = { status: 'recording', transcriptionBackend: 'soniox' };
    act(() => root.render(<VendorIndicator />));
    const el = container.querySelector('[data-testid="vendor-indicator"]');
    expect(el).not.toBeNull();
    expect(el?.textContent).toContain('Soniox');
  });

  it('shows Unknown when the backend is not yet reported', () => {
    mockState = { status: 'recording', transcriptionBackend: null };
    act(() => root.render(<VendorIndicator />));
    expect(container.querySelector('[data-testid="vendor-indicator"]')?.textContent).toContain(
      'Unknown'
    );
  });
});
