/**
 * Stateful Tauri IPC mock for the full recording lifecycle.
 *
 * Unlike the base tauri-mock (which returns static responses), this mock
 * maintains a state machine that mirrors the real Tauri backend:
 *
 *   idle → recording → stopping → idle
 *
 * The React app reads `is_recording_active`, `get_active_meeting_id`, etc.
 * on mount and after state transitions; this mock responds correctly to each.
 *
 * Usage:
 *   import { injectRecordingMock, emitTranscriptSegment } from './recording-mock';
 *
 *   test.beforeEach(({ page }) => injectRecordingMock(page));
 *
 *   // Simulate live transcript during test:
 *   await emitTranscriptSegment(page, segment);
 */

import type { Page } from '@playwright/test';
import {
  MEETING_ID,
  MOCK_MEETING,
  MOCK_NOTES,
  MOCK_SESSION_LIST,
  MOCK_SETTINGS,
  MOCK_SPEAKERS,
  MOCK_SUMMARY,
  MOCK_TRANSCRIPT_SEGMENTS,
  MOCK_VOICE_PROFILES,
} from '../fixtures/mock-data';

// ── Types ─────────────────────────────────────────────────────────────────────

export interface MockTranscriptSegment {
  id: string;
  meetingId: string;
  speakerLabel: string;
  text: string;
  startMs: number;
  endMs: number;
  isComplete: boolean;
  confidence: number;
  isFinal: boolean;
}

// ── Script builder ────────────────────────────────────────────────────────────

function buildRecordingMockScript(
  meetingId: string,
  initialState: 'idle' | 'recording',
  data: {
    settings: unknown;
    sessions: unknown[];
    speakers: unknown[];
    summary: unknown | null;
    transcriptSegments: unknown[];
    notes: unknown[];
    voiceProfiles: unknown[];
    meeting: unknown;
  }
): string {
  return `
(function () {
  /* ── State machine ──────────────────────────────────────────────────── */
  const MEETING_ID = ${JSON.stringify(meetingId)};
  const DATA = ${JSON.stringify(data)};

  window.__LUMEN_MOCK__ = {
    recordingState: ${JSON.stringify(initialState)},  // 'idle' | 'recording' | 'stopping'
    activeMeetingId: ${initialState === 'recording' ? JSON.stringify(meetingId) : 'null'},
    elapsedMs: 0,
    _listeners: {},
    _elapsedTimer: null,

    emit(event, payload) {
      const handlers = this._listeners[event] || [];
      for (const h of handlers) {
        try { h({ event, payload }); } catch {}
      }
    },

    startElapsedTimer() {
      const start = Date.now();
      this._elapsedTimer = setInterval(() => {
        this.elapsedMs = Date.now() - start;
      }, 100);
    },

    stopElapsedTimer() {
      if (this._elapsedTimer) {
        clearInterval(this._elapsedTimer);
        this._elapsedTimer = null;
      }
      this.elapsedMs = 0;
    },
  };

  if (${initialState === 'recording'}) {
    window.__LUMEN_MOCK__.startElapsedTimer();
  }

  /* ── Listeners ──────────────────────────────────────────────────────── */
  const listeners = window.__LUMEN_MOCK__._listeners;

  /* ── IPC invoke handler ─────────────────────────────────────────────── */
  async function handleInvoke(cmd, args) {
    const mock = window.__LUMEN_MOCK__;
    switch (cmd) {
      /* Settings */
      case 'get_settings':
      case 'get_settings_boot':
        return DATA.settings;
      case 'save_settings':
        Object.assign(DATA.settings, args || {});
        return null;

      /* Recording state */
      case 'is_recording_active':
        return mock.recordingState === 'recording';
      case 'get_active_meeting_id':
        return mock.activeMeetingId;
      case 'get_active_transcription_backend':
        return mock.recordingState === 'recording' ? 'speechmatics' : null;
      case 'get_recording_duration_ms':
        return mock.elapsedMs;
      case 'get_audio_level':
        return mock.recordingState === 'recording' ? (Math.random() * 0.6 + 0.1) : 0;

      /* Start recording */
      case 'start_recording': {
        mock.recordingState = 'recording';
        mock.activeMeetingId = MEETING_ID;
        mock.startElapsedTimer();
        // Emit heartbeat event so useRecording hook picks up the new state
        setTimeout(() => mock.emit('recording-started', MEETING_ID), 50);
        return { meetingId: MEETING_ID, systemAudioActive: true, systemAudioWarning: null };
      }

      /* Stop recording */
      case 'stop_recording': {
        mock.recordingState = 'stopping';
        mock.stopElapsedTimer();
        // Simulate async processing delay, then emit recording-stopped
        setTimeout(() => {
          mock.recordingState = 'idle';
          mock.activeMeetingId = null;
          mock.emit('recording-stopped', MEETING_ID);
        }, 800);
        return null;
      }

      /* Pulse window (noop in browser context) */
      case 'open_pulse_window':
      case 'close_overlay_window':
      case 'hide_pulse_window':
        return null;

      /* Sessions / meetings */
      case 'search_meetings':
        return DATA.sessions;
      case 'list_meetings':
        return DATA.sessions;
      case 'get_meeting':
        return DATA.sessions.find(s => s.id === (args?.id || MEETING_ID)) ?? DATA.meeting;
      case 'list_trashed_meetings':
        return [];
      case 'rename_meeting':
        if (DATA.meeting.id === (args?.id)) DATA.meeting.title = args.title;
        return null;
      case 'delete_meeting':
      case 'restore_meeting':
      case 'permanently_delete_meeting':
        return null;

      /* Speakers */
      case 'get_speakers':
        return DATA.speakers;
      case 'list_voice_library_profiles':
        return DATA.voiceProfiles;

      /* Transcript */
      case 'get_transcript_segments':
        return DATA.transcriptSegments.filter(s => s.isFinal !== false);
      case 'get_transcript_segments_since':
        return DATA.transcriptSegments.filter(s => (args?.sinceMs ?? 0) <= (s.startMs ?? 0));

      /* Summary */
      case 'get_summary':
        return DATA.summary;
      case 'generate_summary':
        setTimeout(() => mock.emit('summary-generated', { meetingId: MEETING_ID, status: 'complete' }), 1200);
        return { status: 'started' };
      case 'run_meeting_followup':
        return { status: 'started' };

      /* Playback */
      case 'get_meeting_playback_path':
        return { path: null, format: 'wav', pending: false };

      /* Notes */
      case 'list_notes':
        return DATA.notes;
      case 'add_note':
        return { id: 'note-new-' + Date.now(), ...args };
      case 'update_note':
      case 'delete_note':
        return null;

      /* Device / audio inputs */
      case 'list_audio_input_devices':
        return [
          { name: 'MacBook Pro Microphone', isDefault: true },
          { name: 'External USB Microphone', isDefault: false },
          { name: 'AirPods Pro', isDefault: false },
        ];
      case 'set_capture_system_audio_live':
        return null;
      case 'start_transcription':
        return null;

      /* Sync / auth */
      case 'get_sync_status_summary':
        return { state: 'idle', lastSyncedAtUnixMs: Date.now() - 300_000, pendingItems: 0 };
      case 'get_supabase_auth_status':
        return { signedIn: false, supabaseUrlConfigured: false };
      case 'list_unresolved_sync_conflicts':
        return [];
      case 'trigger_cloud_sync_now':
        return null;

      /* Focus */
      case 'focus_main_window':
        return null;

      /* Diagnostics */
      case 'resolve_profile_avatar_path':
        return null;

      default:
        console.debug('[lumen-mock] unhandled invoke:', cmd, args);
        return null;
    }
  }

  /* ── Tauri internals ────────────────────────────────────────────────── */
  window.__TAURI_INTERNALS__ = {
    transformCallback: (cb) => cb,
    invoke: handleInvoke,
    metadata: { version: '2.0.0' },
    listen: async (event, handler) => {
      listeners[event] = listeners[event] || [];
      listeners[event].push(handler);
      return () => {
        listeners[event] = (listeners[event] || []).filter(h => h !== handler);
      };
    },
    emit: async (event, payload) => {
      window.__LUMEN_MOCK__.emit(event, payload);
    },
  };

  window.__TAURI__ = window.__TAURI_INTERNALS__;
})();
`;
}

// ── Public API ────────────────────────────────────────────────────────────────

/**
 * Injects the stateful recording mock into the page. Call in `test.beforeEach`.
 */
export async function injectRecordingMock(
  page: Page,
  opts: {
    /** Start with recording already active (for session-detail tests). */
    initialState?: 'idle' | 'recording';
    /** Override individual mock data fields. */
    overrides?: Partial<typeof MOCK_SETTINGS>;
  } = {}
): Promise<void> {
  const { initialState = 'idle' } = opts;
  const script = buildRecordingMockScript(MEETING_ID, initialState, {
    settings: MOCK_SETTINGS,
    sessions: MOCK_SESSION_LIST,
    speakers: MOCK_SPEAKERS,
    summary: MOCK_SUMMARY,
    transcriptSegments: MOCK_TRANSCRIPT_SEGMENTS,
    notes: MOCK_NOTES,
    voiceProfiles: MOCK_VOICE_PROFILES,
    meeting: MOCK_MEETING,
  });
  await page.addInitScript({ content: script });
}

/**
 * Emits a transcript segment event as if Speechmatics returned it.
 * Call during a recording test after `injectRecordingMock`.
 */
export async function emitTranscriptSegment(
  page: Page,
  segment: MockTranscriptSegment
): Promise<void> {
  await page.evaluate((seg) => {
    window.__LUMEN_MOCK__?.emit('transcript-segment-added', seg);
  }, segment);
}

/**
 * Emits a batch of transcript segments with configurable delay between each.
 */
export async function streamTranscriptSegments(
  page: Page,
  segments: MockTranscriptSegment[],
  delayMs = 1200
): Promise<void> {
  for (const seg of segments) {
    await emitTranscriptSegment(page, seg);
    await page.waitForTimeout(delayMs);
  }
}

/**
 * Simulates the recording-stopped event (as if Tauri fired it after encryption).
 * Useful for testing navigation to session detail without going through the full
 * stop_recording IPC call.
 */
export async function emitRecordingStopped(page: Page): Promise<void> {
  await page.evaluate((mid) => {
    window.__LUMEN_MOCK__?.emit('recording-stopped', mid);
  }, MEETING_ID);
}

// Declare the mock global for TypeScript
declare global {
  interface Window {
    __LUMEN_MOCK__: {
      recordingState: string;
      activeMeetingId: string | null;
      elapsedMs: number;
      _listeners: Record<string, Array<(e: { event: string; payload: unknown }) => void>>;
      emit: (event: string, payload: unknown) => void;
      startElapsedTimer: () => void;
      stopElapsedTimer: () => void;
      _elapsedTimer: ReturnType<typeof setInterval> | null;
    };
  }
}
