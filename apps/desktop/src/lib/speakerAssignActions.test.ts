import { describe, expect, it } from 'vitest';
import { toLineCorrectionWire } from './speakerAssignActions.js';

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
