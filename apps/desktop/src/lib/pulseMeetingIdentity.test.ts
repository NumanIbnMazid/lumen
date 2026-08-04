import { describe, expect, it } from 'vitest';
// Read as text, not imported as a module: rendering the Pulse shell needs a
// native window to resize, and this suite has none.
import pulseSource from '../windows/Pulse.tsx?raw';
import {
  PULSE_DEFAULT_DISCLOSURE,
  resolvePulseMeetingId,
  shouldResetPulseDisclosure,
} from './pulseMeetingIdentity.js';

describe('resolvePulseMeetingId', () => {
  it('prefers the active recording over a stale preloaded-window event id', () => {
    expect(resolvePulseMeetingId('meeting-new', 'meeting-old')).toBe('meeting-new');
  });

  it('uses the event id while the recording singleton is still warming up', () => {
    expect(resolvePulseMeetingId(null, 'meeting-event')).toBe('meeting-event');
  });

  it('stays unbound before any recording starts', () => {
    expect(resolvePulseMeetingId(null, null)).toBeNull();
  });
});

describe('shouldResetPulseDisclosure', () => {
  it('resets when the preloaded shell is rebound to a different session', () => {
    // LUM-0134: the Pulse webview is built once and only hidden, so without this
    // the Details/Captions state is scoped to the app launch, not the recording.
    expect(shouldResetPulseDisclosure('meeting-old', 'meeting-new')).toBe(true);
  });

  it('resets on the first bind of a freshly shown shell', () => {
    expect(shouldResetPulseDisclosure(null, 'meeting-new')).toBe(true);
  });

  it('does not collapse a panel the user just opened when the same id re-arrives', () => {
    expect(shouldResetPulseDisclosure('meeting-new', 'meeting-new')).toBe(false);
  });

  it('does not reset when the shell is unbound', () => {
    expect(shouldResetPulseDisclosure('meeting-old', null)).toBe(false);
    expect(shouldResetPulseDisclosure(null, null)).toBe(false);
  });
});

describe('PULSE_DEFAULT_DISCLOSURE', () => {
  it('opens a session on the captions, not on an empty shell', () => {
    // LUM-0196, answered by the owner: the window exists to show a meeting
    // being transcribed, so its purpose must not sit behind a toggle the
    // reader has to find. Details is settings and provenance, so it stays shut.
    expect(PULSE_DEFAULT_DISCLOSURE.showTranscript).toBe(true);
    expect(PULSE_DEFAULT_DISCLOSURE.showRecordingChrome).toBe(false);
  });
});

/**
 * These read `Pulse.tsx` as text rather than rendering it.
 *
 * That is a weaker check than a render and is stated plainly rather than
 * dressed up: the Pulse shell drives native window resizing through Tauri
 * `invoke`, and this suite has no window to resize. What it does pin is the one
 * failure this constant exists to prevent — a default declared in a tested
 * module while the component keeps its own literal, so the constant is correct
 * and inert. That has already happened twice in this area: LUM-0134 (initial
 * state and rebind reset disagreed) and LUM-0191 (a fix wired to a pane that
 * had already transformed its input).
 *
 * A render test that drives the disclosure through a real session is the
 * stronger guard and is not written yet.
 */
describe('Pulse.tsx takes its disclosure default from one place', () => {
  const source = pulseSource;

  it('initialises both disclosure states from the constant', () => {
    // Whitespace-insensitive: these must survive a reformat, or the guard
    // starts failing for reasons that have nothing to do with the default.
    expect(source).toMatch(/useState\(\s*PULSE_DEFAULT_DISCLOSURE\.showTranscript\s*\)/);
    expect(source).toMatch(/useState\(\s*PULSE_DEFAULT_DISCLOSURE\.showRecordingChrome\s*\)/);
  });

  it('resets a rebound shell to the same constant', () => {
    expect(source).toMatch(/resizeThen\(\s*PULSE_DEFAULT_DISCLOSURE\s*,/);
    expect(source).toMatch(/setShowTranscript\(\s*PULSE_DEFAULT_DISCLOSURE\.showTranscript\s*\)/);
  });
});
