// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { MANAGED_SIGNIN_REQUIRED_MESSAGE } from '../lib/userFacingError.js';
import { PulsePlanNotice } from './PulsePlanNotice.js';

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

function render(props: Partial<React.ComponentProps<typeof PulsePlanNotice>> = {}) {
  act(() =>
    root?.render(
      <PulsePlanNotice
        message="Live captions need an active Lumen plan."
        onDismiss={() => {}}
        onGoToCloudSync={() => {}}
        {...props}
      />
    )
  );
}

function goToCloudSyncButton(): HTMLButtonElement | null {
  const buttons = container?.querySelectorAll('button') ?? [];
  for (const button of Array.from(buttons)) {
    if (button.textContent?.includes('Storage & backup')) return button as HTMLButtonElement;
  }
  return null;
}

describe('PulsePlanNotice (LUM-0174 / LUM-0236)', () => {
  it('always shows the refusal message', () => {
    render({ message: 'Live captions could not start, so this session is recording audio only.' });
    expect(container?.textContent).toContain(
      'Live captions could not start, so this session is recording audio only.'
    );
  });

  it('dismisses on the ✕ control', () => {
    const onDismiss = vi.fn();
    render({ onDismiss });
    const dismiss = container?.querySelector<HTMLButtonElement>(
      '[aria-label="Dismiss plan notice"]'
    );
    expect(dismiss).not.toBeNull();
    act(() => dismiss?.click());
    expect(onDismiss).toHaveBeenCalledTimes(1);
  });

  it('does not offer the Storage & backup route for a plan-limit refusal', () => {
    render({
      message: 'Live captions need an active Lumen plan. Claim a free trial or subscribe.',
    });
    expect(goToCloudSyncButton()).toBeNull();
  });

  it('does not offer the route for the generic, still-unclassified refusal', () => {
    render({ message: 'Live captions could not start, so this session is recording audio only.' });
    expect(goToCloudSyncButton()).toBeNull();
  });

  /**
   * LUM-0236: this is the one refusal reason with a concrete, one-click
   * remedy. Pulse has no client-side router (see the component's doc
   * comment), so the affordance is a button invoking a callback rather than
   * an in-place `<a href>` — unlike `HomeLiveCaptions`'s equivalent `Link`.
   * Asserted directly below (no `<a>` in the tree), rather than by checking
   * the button-finder helper's own return type, which can only ever be a
   * `<button>` since it searches `querySelectorAll('button')`.
   */
  it('offers a Storage & backup route for the sign-in precondition, and it invokes the callback', () => {
    const onGoToCloudSync = vi.fn();
    render({ message: MANAGED_SIGNIN_REQUIRED_MESSAGE, onGoToCloudSync });
    const button = goToCloudSyncButton();
    expect(button).not.toBeNull();
    act(() => button?.click());
    expect(onGoToCloudSync).toHaveBeenCalledTimes(1);
  });

  it('renders a button, not a link, because Pulse has no client-side router to navigate', () => {
    render({ message: MANAGED_SIGNIN_REQUIRED_MESSAGE, onGoToCloudSync: vi.fn() });
    expect(container?.querySelector('a')).toBeNull();
  });

  // LUM-0236 review finding 4: the route is keyed on the typed reason first,
  // not on comparing the message text.
  describe('typed reason (review finding 4)', () => {
    it('offers the route when reason is not_signed_in, regardless of the message text', () => {
      render({ message: 'a differently worded sentence', reason: 'not_signed_in' });
      expect(goToCloudSyncButton()).not.toBeNull();
    });

    it('never offers the route for a different reason, even if the message matches the sign-in sentence', () => {
      render({ message: MANAGED_SIGNIN_REQUIRED_MESSAGE, reason: 'subscription_inactive' });
      expect(goToCloudSyncButton()).toBeNull();
    });

    it('falls back to the message comparison when no reason is supplied', () => {
      render({ message: MANAGED_SIGNIN_REQUIRED_MESSAGE, reason: null });
      expect(goToCloudSyncButton()).not.toBeNull();
    });
  });

  it('keeps the dismiss control working alongside the route affordance', () => {
    const onDismiss = vi.fn();
    render({ message: MANAGED_SIGNIN_REQUIRED_MESSAGE, onDismiss });
    const dismiss = container?.querySelector<HTMLButtonElement>(
      '[aria-label="Dismiss plan notice"]'
    );
    act(() => dismiss?.click());
    expect(onDismiss).toHaveBeenCalledTimes(1);
  });

  // Review finding 5: the button needs the repo's interactive shape
  // (rounded, bordered, `.lumen-interactive-hover`) — mirrors
  // HomeLiveCaptions's equivalent affordance. This pins the classes; a real
  // theme/hover-state pass in the browser design-QA lane is still needed
  // (see the findings file).
  it('gives the route button the repo interactive shape, not a bare unstyled control', () => {
    render({ message: MANAGED_SIGNIN_REQUIRED_MESSAGE });
    const button = goToCloudSyncButton();
    expect(button?.className).toContain('lumen-interactive-hover');
    expect(button?.className).toMatch(/rounded-(md|lg|xl|full)/);
    expect(button?.getAttribute('style')).toContain('border');
  });
});
