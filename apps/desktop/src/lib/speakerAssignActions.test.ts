import { describe, expect, it } from 'vitest';
import { findSpeakerNameCollision, toLineCorrectionWire } from './speakerAssignActions.js';

describe('findSpeakerNameCollision (LUM-0101 SC2)', () => {
  const speakers = [
    { id: 's1', name: 'Alice' },
    { id: 's2', name: 'Bob' },
    { id: 's3', name: null },
  ];
  const profiles = [{ name: 'Alice' }, { name: 'Carol' }];

  it('flags a rename onto ANOTHER speaker/profile name (would merge identities)', () => {
    // Renaming s3 → "Alice" collides with s1 (a different speaker).
    expect(findSpeakerNameCollision('Alice', 's3', speakers, profiles)).toBe('Alice');
    // Case/space-insensitive; matches a library profile too.
    expect(findSpeakerNameCollision('  cArOl ', 's3', speakers, profiles)).toBe('Carol');
  });

  it('returns null when the name is free, empty, or the speaker keeps its own name', () => {
    expect(findSpeakerNameCollision('Dave', 's3', speakers, profiles)).toBeNull(); // free
    expect(findSpeakerNameCollision('   ', 's3', speakers, profiles)).toBeNull(); // empty
    expect(findSpeakerNameCollision('Alice', 's1', speakers, profiles)).toBeNull(); // s1 re-typing its own name (no-op)
  });
});

// Wire-contract tests for `speaker_correct_lines`'s `target` argument —
// the Rust side asserts the same shapes in
// `src-tauri/src/ipc/pipeline.rs` (`line_correction_target_tests`).
describe('toLineCorrectionWire', () => {
  it('maps meeting_speaker to the speaker variant', () => {
    expect(toLineCorrectionWire({ kind: 'meeting_speaker', speakerId: 'spk-1' })).toEqual({
      kind: 'speaker',
      speaker_id: 'spk-1',
    });
  });

  it('maps voice_profile to the voice_profile variant', () => {
    expect(toLineCorrectionWire({ kind: 'voice_profile', voiceProfileId: 'vp-1' })).toEqual({
      kind: 'voice_profile',
      voice_profile_id: 'vp-1',
    });
  });

  it('maps new_name to the new_name variant', () => {
    expect(toLineCorrectionWire({ kind: 'new_name', displayName: 'Alice' })).toEqual({
      kind: 'new_name',
      display_name: 'Alice',
    });
  });

  it('maps reset to the reset variant', () => {
    expect(toLineCorrectionWire({ kind: 'reset' })).toEqual({ kind: 'reset' });
  });
});
