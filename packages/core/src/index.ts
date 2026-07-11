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

export {
  applySpeakerCorrections,
  computeConversationAnalytics,
  computeTeamRollup,
  recomputeAnalyticsAfterCorrection,
  resolveCorrectedSpeakerId,
  type ConversationAnalytics,
  type ConversationTurn,
  type MeetingTurns,
  type SpeakerCorrections,
  type SpeakerRollupStat,
  type SpeakerStat,
  type TeamAnalyticsRollup,
} from './entities/conversation-analytics.js';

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

export {
  createSpeaker,
  type Speaker,
  type SpeakerId,
} from './entities/speaker.js';

export {
  createSummary,
  isSummaryTemplate,
  SUMMARY_TEMPLATES,
  type Summary,
  type SummaryId,
  type SummarySection,
  type SummaryTemplate,
  type SummaryTimestamp,
} from './entities/summary.js';
