import type { MeetingId } from '../entities/meeting.js';
import type { RecordingResult } from '../entities/recording.js';

export interface RecordingOptions {
  readonly meetingId: MeetingId;
  readonly captureMic: boolean;
  readonly captureSystemAudio: boolean;
}

export interface AudioLevelSample {
  readonly micRms: number;
  readonly systemRms: number;
}

/** Port implemented by the Tauri Rust layer; never by sidecar or browser. */
export interface AudioRecorder {
  start(opts: RecordingOptions): Promise<void>;
  pause(): Promise<void>;
  resume(): Promise<void>;
  stop(): Promise<RecordingResult>;
  getAudioLevel(): Promise<AudioLevelSample>;
}
