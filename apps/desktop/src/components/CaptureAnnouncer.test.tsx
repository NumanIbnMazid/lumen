// @vitest-environment happy-dom
import { readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { userMessageForQuotaReason } from '../lib/userFacingError.js';
import {
  CAPTURE_ANNOUNCER_ASSERTIVE_ID,
  CAPTURE_ANNOUNCER_POLITE_ID,
  CaptureAnnouncer,
} from './CaptureAnnouncer.js';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let container: HTMLDivElement | null = null;
let root: Root | null = null;

const T0 = 1_700_000_000_000;
/**
 * The component reads the wall clock, and two `render()` calls in a test are
 * microseconds apart — which the 5 s coalescing floor would (correctly) swallow.
 * Driving `Date.now()` explicitly is what lets a test express "30 s into the
 * meeting" rather than accidentally testing the throttle.
 */
function atMeetingSecond(seconds: number) {
  vi.spyOn(Date, 'now').mockReturnValue(T0 + seconds * 1_000);
}

beforeEach(() => {
  container = document.createElement('div');
  document.body.appendChild(container);
  root = createRoot(container);
  atMeetingSecond(0);
});

afterEach(() => {
  act(() => root?.unmount());
  container?.remove();
  container = null;
  root = null;
  vi.restoreAllMocks();
});

function render(props: Partial<React.ComponentProps<typeof CaptureAnnouncer>> = {}) {
  act(() =>
    root?.render(
      <CaptureAnnouncer
        status="idle"
        elapsedMs={0}
        captionCount={0}
        heardAudio={false}
        {...props}
      />
    )
  );
}

const polite = () => container?.querySelector(`#${CAPTURE_ANNOUNCER_POLITE_ID}`) ?? null;
const assertive = () => container?.querySelector(`#${CAPTURE_ANNOUNCER_ASSERTIVE_ID}`) ?? null;

describe('CaptureAnnouncer — the region exists before the news does', () => {
  it('mounts both live regions while the app is still idle', () => {
    // The structural half of the defect. `PulseCaptureProgress` returns null
    // while inactive, so its region was INSERTED already containing its first
    // message — and a live region created in the same tick as its content
    // announces nothing. That is why a whole real recording measured zero live
    // regions on this surface.
    render({ status: 'idle' });
    expect(polite()).not.toBeNull();
    expect(assertive()).not.toBeNull();
    expect(polite()?.textContent).toBe('');
    expect(assertive()?.textContent).toBe('');
  });

  it('keeps one politeness per node rather than flipping an attribute', () => {
    // React does not guarantee an attribute update commits before a text update
    // in the same commit, so a polite<->assertive swap on one node can race its
    // own content and be announced at the wrong urgency.
    render({ status: 'idle' });
    expect(polite()?.getAttribute('aria-live')).toBe('polite');
    expect(assertive()?.getAttribute('aria-live')).toBe('assertive');
    render({ status: 'recording', elapsedMs: 1_000 });
    expect(polite()?.getAttribute('aria-live')).toBe('polite');
    expect(assertive()?.getAttribute('aria-live')).toBe('assertive');
  });

  it('replaces the whole sentence rather than announcing a diff', () => {
    render({ status: 'idle' });
    expect(polite()?.getAttribute('aria-atomic')).toBe('true');
    expect(assertive()?.getAttribute('aria-atomic')).toBe('true');
  });

  it('renders nothing a sighted user can see', () => {
    render({ status: 'recording', elapsedMs: 1_000 });
    expect(container?.querySelector('.sr-only')).not.toBeNull();
    expect(polite()?.closest('.sr-only')).not.toBeNull();
  });
});

describe('CaptureAnnouncer — what a screen reader hears', () => {
  it('announces capture starting, with no promise about captions attached', () => {
    render({ status: 'idle' });
    expect(polite()?.textContent).toBe('');
    render({ status: 'recording', elapsedMs: 1_000 });
    expect(polite()?.textContent).toBe('Recording started. Waiting for the first captions.');
    expect(assertive()?.textContent).toBe('');
  });

  it('routes a refusal to the assertive region and leaves the polite one alone', () => {
    const reason = userMessageForQuotaReason('subscription_inactive');
    render({ status: 'idle' });
    render({ status: 'recording', elapsedMs: 1_000, blockedMessage: reason });
    expect(assertive()?.textContent).toBe(`Recording started. Live captions are off. ${reason}`);
    expect(polite()?.textContent).toBe('');
  });

  it('announces the transition to captions flowing', () => {
    render({ status: 'idle' });
    atMeetingSecond(1);
    render({ status: 'recording', elapsedMs: 1_000 });
    atMeetingSecond(30);
    render({ status: 'recording', elapsedMs: 30_000, captionCount: 1, heardAudio: true });
    expect(polite()?.textContent).toBe('Captions are coming through.');
  });

  it('announces the end of capture', () => {
    render({ status: 'idle' });
    atMeetingSecond(1);
    render({ status: 'recording', elapsedMs: 1_000 });
    atMeetingSecond(60);
    render({ status: 'stopping', elapsedMs: 60_000 });
    expect(polite()?.textContent).toBe('Recording stopped.');
  });

  it('does not re-announce a state that has not changed', () => {
    // Pulse recomputes this at ~1 Hz for the whole meeting; a level-triggered
    // region would speak the same sentence every second until the meeting ended.
    // `captioning` is stable for as long as finals keep landing, so this holds
    // one kind across two minutes of 1 Hz recomputation.
    const flowing = { status: 'recording' as const, captionCount: 1, heardAudio: true };
    render({ status: 'idle' });
    atMeetingSecond(1);
    render({ ...flowing, elapsedMs: 1_000 });
    const first = polite()?.textContent;
    polite()?.replaceChildren();
    for (let s = 2; s <= 120; s++) {
      atMeetingSecond(s);
      render({ ...flowing, elapsedMs: s * 1_000 });
    }
    expect(first).toBe('Recording started. Captions are coming through.');
    expect(polite()?.textContent).toBe('');
  });
});

describe('CaptureAnnouncer — wiring into the Pulse shell', () => {
  // Source-level, in the same spirit as `themes.tokens.test.ts`: this is the one
  // invariant no component test can reach, because rendering `Pulse` needs the
  // whole Tauri surface. Deleting the mount, or moving it under a status gate,
  // restores the original defect — a capture surface with no live region — and
  // every behavioural test above would still pass.
  const pulseSource = readFileSync(
    resolve(dirname(fileURLToPath(import.meta.url)), '../windows/Pulse.tsx'),
    'utf8'
  );

  // Match the JSX element, not the substring: `<CaptureAnnouncerAnythingElse`
  // must not satisfy this, or renaming the mount away silently passes.
  const MOUNT = /<CaptureAnnouncer[\s/>]/;
  const STRIP = /<PulseCaptureProgress[\s/>]/;

  it('is mounted by the Pulse window', () => {
    expect(pulseSource).toMatch(MOUNT);
  });

  it('is mounted above the capture strip, so it survives every disclosure state', () => {
    // `PulseCaptureProgress` returns null while inactive and lives below the
    // HUD; the announcer has to sit at the top of the shell, outside anything
    // that can unmount it, or it is once again created in the same tick as its
    // first message.
    const announcerAt = pulseSource.search(MOUNT);
    const stripAt = pulseSource.search(STRIP);
    expect(announcerAt).toBeGreaterThan(-1);
    expect(stripAt).toBeGreaterThan(-1);
    expect(announcerAt).toBeLessThan(stripAt);
  });

  it('leaves exactly one live region owning the capture fact in this realm', () => {
    // Two regions carrying the same fact speak it twice.
    const stripSource = readFileSync(
      resolve(dirname(fileURLToPath(import.meta.url)), './PulseCaptureProgress.tsx'),
      'utf8'
    );
    expect(stripSource).toContain('aria-live="off"');
    expect(stripSource).not.toContain("aria-live={blocked ? 'assertive' : 'polite'}");
  });
});
