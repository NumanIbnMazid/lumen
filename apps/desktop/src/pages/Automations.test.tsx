// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { AutomationsView } from './Automations.js';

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

describe('AutomationsView (LUM-0034 phase F)', () => {
  it('renders the heading, the Rules section, and the upcoming sections', () => {
    act(() =>
      root?.render(
        <AutomationsView
          autoTranscribeEnabled={false}
          saving={false}
          onToggleAutoTranscribe={() => {}}
        />
      )
    );
    const text = container?.textContent ?? '';
    expect(text).toContain('Automations');
    expect(text).toContain('Rules');
    expect(text).toContain('Auto-transcribe after a meeting');
    expect(text).toContain('Summary templates');
    expect(text).toContain('Integrations');
  });

  it('reflects the auto-transcribe state on the switch', () => {
    act(() =>
      root?.render(
        <AutomationsView autoTranscribeEnabled onToggleAutoTranscribe={() => {}} saving={false} />
      )
    );
    const sw = container?.querySelector('[role="switch"]');
    expect(sw?.getAttribute('aria-checked')).toBe('true');
    expect(container?.textContent ?? '').toContain('On');
  });

  it('toggles from off to on when the switch is clicked', () => {
    const onToggle = vi.fn();
    act(() =>
      root?.render(
        <AutomationsView
          autoTranscribeEnabled={false}
          onToggleAutoTranscribe={onToggle}
          saving={false}
        />
      )
    );
    const sw = container?.querySelector('[role="switch"]') as HTMLButtonElement | null;
    act(() => sw?.click());
    expect(onToggle).toHaveBeenCalledWith(true);
  });

  it('disables the switch while a save is in flight', () => {
    const onToggle = vi.fn();
    act(() =>
      root?.render(
        <AutomationsView autoTranscribeEnabled={false} onToggleAutoTranscribe={onToggle} saving />
      )
    );
    const sw = container?.querySelector('[role="switch"]') as HTMLButtonElement | null;
    expect(sw?.disabled).toBe(true);
    act(() => sw?.click());
    expect(onToggle).not.toHaveBeenCalled();
  });
});
