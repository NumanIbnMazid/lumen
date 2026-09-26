import { CAPTURE_FIRST_CAPTION_HINT } from './captureProgress.js';

/** Presentation is separate from capture: stopped audio can still be saving. */
export type RecordingPhase = 'recording' | 'paused' | 'finalizing' | 'saved' | 'failed';
export const recordingPhaseLabel: Record<RecordingPhase, string> = {
  recording: 'Live',
  paused: 'Paused',
  finalizing: 'Saving recording…',
  saved: 'Saved',
  failed: 'Recording could not be saved',
};
export const recordingPhaseHint: Record<RecordingPhase, string> = {
  recording: CAPTURE_FIRST_CAPTION_HINT,
  paused: 'Capture is paused. The recording timeline continues.',
  finalizing: 'Finishing the audio and transcript. Playback will be ready when saving finishes.',
  saved: 'Recording saved.',
  failed: 'The audio could not be saved. Check the transcript before closing this session.',
};
