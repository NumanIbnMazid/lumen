import { describe, expect, it } from 'vitest';
import { resolvePulseMeetingId } from './pulseMeetingIdentity.js';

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
