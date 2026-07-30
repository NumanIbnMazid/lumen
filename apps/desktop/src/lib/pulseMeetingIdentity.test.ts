import { describe, expect, it } from 'vitest';
import { resolvePulseMeetingId, shouldResetPulseDisclosure } from './pulseMeetingIdentity.js';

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
