import { describe, expect, it } from 'vitest';
import type { SessionRow } from '../hooks/useSessions.js';
import { displayDeviceLabel, sessionAudioChip } from './deviceDisplay.js';

function session(over: Partial<SessionRow>): SessionRow {
  return {
    id: over.id ?? 'm1',
    title: over.title ?? null,
    status: over.status ?? 'done',
    createdAt: over.createdAt ?? 0,
    startedAt: over.startedAt ?? null,
    endedAt: over.endedAt ?? null,
    durationMs: over.durationMs ?? null,
    segmentCount: over.segmentCount ?? 0,
    ...over,
  };
}

describe('sessionAudioChip', () => {
  it('returns null when no device metadata', () => {
    expect(sessionAudioChip(session({}))).toBeNull();
  });

  it('returns This device when origin matches install', () => {
    const c = sessionAudioChip(
      session({
        audioOriginDeviceId: 'd1',
        audioDeviceLabel: 'MacBook',
        audioOnThisInstall: true,
      })
    );
    expect(c?.short).toBe('This device');
    expect(c?.title).toContain('this device');
  });

  it('replaces generic This device label with platform name', () => {
    expect(displayDeviceLabel('This device', 'macos')).toBe('macOS device');
    const c = sessionAudioChip(
      session({
        audioOriginDeviceId: 'other',
        audioDeviceLabel: 'This device',
        audioDevicePlatform: 'macos',
        audioOnThisInstall: false,
      })
    );
    expect(c?.short).toBe('macOS device');
  });

  it('uses label and platform for other devices', () => {
    const c = sessionAudioChip(
      session({
        audioOriginDeviceId: 'other',
        audioDeviceLabel: 'Work laptop',
        audioDevicePlatform: 'macos',
        audioOnThisInstall: false,
      })
    );
    expect(c?.short).toBe('Work laptop');
    expect(c?.title).toContain('Work laptop');
    expect(c?.title).toContain('macOS');
  });
});
