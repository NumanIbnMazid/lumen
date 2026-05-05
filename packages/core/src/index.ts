// @lumen/core — domain entities, use cases, and ports.
// Rule: never import from React, Tauri, Node-only APIs, or HTTP/SQL libraries.

export {
  createMeeting,
  isMeetingStatus,
  MEETING_STATUSES,
  type Meeting,
  type MeetingId,
  type MeetingStatus,
} from './entities/meeting.js';

export {
  createRecording,
  isRecordingStatus,
  RECORDING_STATUSES,
  type Recording,
  type RecordingId,
  type RecordingResult,
  type RecordingStatus,
} from './entities/recording.js';

export type {
  AudioLevelSample,
  AudioRecorder,
  RecordingOptions,
} from './ports/audio-recorder.js';

export {
  createTranscriptSegment,
  type TranscriptSegment,
  type TranscriptSegmentId,
} from './entities/transcript.js';
