import { describe, expect, it } from 'vitest';
import {
  type MeetingRecoveryStatus,
  formatAudioSize,
  recoveryBlockedDetail,
  recoveryOffer,
} from './meetingRecovery.js';

function status(overrides: Partial<MeetingRecoveryStatus> = {}): MeetingRecoveryStatus {
  return {
    meetingId: 'm-1',
    mode: 'recovery',
    segmentCount: 0,
    canRecover: true,
    blockedCode: null,
    requiresConfirmation: false,
    audioPresent: true,
    audioBytes: 3_500_000,
    audioUnencrypted: false,
    inTrash: false,
    inFlight: false,
    ...overrides,
  };
}

describe('recoveryOffer', () => {
  it('offers recovery on the owner’s exact shape: audio saved, zero transcript', () => {
    // 05c73275 / 10b75402 / 17ed5fae — done, audio on disk, no lines.
    const offer = recoveryOffer(status());
    expect(offer.kind).toBe('offer');
    if (offer.kind !== 'offer') return;
    expect(offer.label).toBe('Transcribe from saved audio');
    expect(offer.requiresConfirmation).toBe(false);
    // The reassurance that the audio still exists is the point of the copy.
    expect(offer.detail).toContain('3.3 MB');
  });

  it('never offers an action that cannot succeed, and explains why instead', () => {
    const gone = recoveryOffer(
      status({ canRecover: false, audioPresent: false, blockedCode: 'audio_no_longer_available' })
    );
    expect(gone.kind).toBe('blocked');
    if (gone.kind !== 'blocked') return;
    expect(gone.detail).toContain('no longer on disk');
  });

  it('distinguishes "no audio was ever saved" from "the audio is gone"', () => {
    // Different user situations with different remedies; identical copy would
    // mislead in both directions.
    expect(recoveryBlockedDetail('no_recording')).not.toBe(
      recoveryBlockedDetail('audio_no_longer_available')
    );
    expect(recoveryBlockedDetail('no_recording')).toContain('No audio was saved');
  });

  it('degrades an unrecognised backend reason to an admission, never to silence', () => {
    const detail = recoveryBlockedDetail('some_future_code');
    expect(detail.length).toBeGreaterThan(0);
    expect(detail).toContain('cannot be transcribed');
  });

  it('requires confirmation and states what it replaces when lines already exist', () => {
    const offer = recoveryOffer(status({ mode: 'reprocess', segmentCount: 412 }));
    expect(offer.kind).toBe('offer');
    if (offer.kind !== 'offer') return;
    expect(offer.requiresConfirmation).toBe(true);
    expect(offer.detail).toContain('412 lines');
    // Spending money is a consequence the user must be told about up front.
    expect(offer.detail).toContain('plan');
  });

  it('singularises the replacement count', () => {
    // 05c73275 really has exactly 1 segment — the off-by-one copy bug is live.
    const offer = recoveryOffer(status({ mode: 'reprocess', segmentCount: 1 }));
    if (offer.kind !== 'offer') return;
    expect(offer.detail).toContain('1 line ');
    expect(offer.detail).not.toContain('1 lines');
  });

  it('does not put a re-run button in the empty state of a healthy session', () => {
    expect(
      recoveryOffer(status({ mode: 'reprocess', segmentCount: 10 }), { hasTranscript: true }).kind
    ).toBe('hidden');
  });

  it('still offers recovery when a zero-line session is filtered to empty', () => {
    // hasTranscript only suppresses *reprocess*; a 0-segment session must keep
    // its offer, which is the whole owner-facing case.
    expect(recoveryOffer(status(), { hasTranscript: true }).kind).toBe('offer');
  });

  it('discloses that recovering will restore a trashed session', () => {
    const offer = recoveryOffer(status({ inTrash: true }));
    if (offer.kind !== 'offer') return;
    expect(offer.restoresFromTrash).toBe(true);
    expect(offer.detail).toContain('restored from Trash');
  });

  it('reports an in-flight pass instead of offering a second one', () => {
    expect(recoveryOffer(status({ inFlight: true })).kind).toBe('running');
  });

  it('is hidden until the status has loaded', () => {
    expect(recoveryOffer(null).kind).toBe('hidden');
  });
});

describe('formatAudioSize', () => {
  it('formats the sizes the owner’s real recordings actually have', () => {
    expect(formatAudioSize(3_500_000)).toBe('3.3 MB');
    expect(formatAudioSize(4_100_000)).toBe('3.9 MB');
    expect(formatAudioSize(308_000)).toBe('0.3 MB');
  });

  it('never renders a misleading 0.0 MB for a small but real file', () => {
    expect(formatAudioSize(2_048)).toBe('<0.1 MB');
  });

  it('handles absent or nonsense sizes without throwing', () => {
    expect(formatAudioSize(0)).toBe('0 MB');
    expect(formatAudioSize(Number.NaN)).toBe('0 MB');
  });
});
