import { invoke } from '@tauri-apps/api/core';
import { type UnlistenFn, listen } from '@tauri-apps/api/event';
import { useSyncExternalStore } from 'react';
import { presentAppError } from '../lib/globalErrorHandlers.js';
import { invokeWithFeedback } from '../lib/invokeWithFeedback.js';
import {
  MANAGED_SIGNIN_REQUIRED_MESSAGE,
  describeQuotaBlockedError,
  describeUnknownError,
  userMessageForQuotaReason,
} from '../lib/userFacingError.js';

type RecordingStatus = 'idle' | 'recording' | 'paused' | 'stopping' | 'stopped';

interface RecordingState {
  status: RecordingStatus;
  meetingId: string | null;
  elapsedMs: number;
  audioLevel: number;
  encryptedPath: string | null;
  error: string | null;
  systemAudioActive: boolean;
  systemAudioWarning: string | null;
  /**
   * Why live captions are not running, in the user's words. Set by the backend
   * (`live-captions-blocked`, terminal `live-captions-kickoff-state`, or the
   * `get_live_captions_block` reconcile) and cleared only by the backend.
   *
   * LUM-0174: this used to be cleared by `dismissLiveCaptionsWarning`, which was
   * wired to a `✕` labelled "Dismiss plan notice". Because it is the *only*
   * in-session record that captures were refused, that press did not hide a
   * banner — it deleted the fact, and Pulse went straight back to promising
   * "Captions appear after a few seconds of speech" for the rest of the meeting.
   * Hiding the banner is now `liveCaptionsWarningDismissed`; the reason itself
   * is not the user's to delete.
   */
  liveCaptionsWarning: string | null;
  /**
   * The typed cause behind `liveCaptionsWarning`, when the backend sent one —
   * `'not_signed_in'`, a plan reason (`subscription_inactive`, …), or `null`
   * for an untyped/generic refusal (LUM-0236 review finding 4). Sourced from
   * the `live-captions-blocked` event's `reason` field, the same one Rust
   * types via `is_not_signed_in_kickoff_failure`. Surfaces should key any
   * type-specific behaviour (like the Storage & backup route) on this, not on
   * comparing `liveCaptionsWarning` text — see
   * `userFacingError.ts`'s `shouldOfferCloudSyncRoute`.
   */
  liveCaptionsBlockedReason: string | null;
  /** The user hid the verbose banner. Never hides the capture-status region. */
  liveCaptionsWarningDismissed: boolean;
  transcriptionBackend: string | null;
}

interface UseRecordingReturn extends RecordingState {
  start: () => Promise<void>;
  stop: () => Promise<void>;
  pause: () => Promise<void>;
  resume: () => Promise<void>;
  dismissSystemAudioWarning: () => void;
  dismissLiveCaptionsWarning: () => void;
  dismissError: () => void;
}

// ─────────────────────────────────────────────────────────────────────────────
// Singleton store
//
// Previously `useRecording()` was a regular hook called from ~7 places in the
// main window (Sidebar / SparkButton / RecordingInputControls / useSessions /
// useKeyboardShortcuts / SessionDetail / Home, plus Pulse in its own webview).
// Every call instantiated its own copy of:
//
//   - 6+ Tauri `listen(...)` subscriptions (recording-state, transcription-
//     error, recording-stopped, recording-finalized, recording-finalize-failed,
//     transcription-backend-changed, system-audio-live-changed)
//   - 3 `setInterval` polling timers (backend / heartbeat fallback / meeting-id)
//   - A fresh `RecordingState` snapshot that React reconciled independently
//
// At a 10 Hz heartbeat × 5 active consumers that meant ~5 separate React
// commits per tick and ~5x the IPC bridge traffic. Folding everything into
// one module-scope store driven by `useSyncExternalStore` means:
//
//   - Listeners + intervals start when the **first** consumer subscribes and
//     tear down when the **last** consumer unmounts (resource-aware, no leak
//     even on hot-reload or window close).
//   - One state snapshot — React reconciles each consumer at most once per
//     state change, regardless of how many call sites read the hook.
//   - Component code is unchanged. `useRecording()` keeps the same return
//     shape. New `useRecordingStable()` is the opt-in escape hatch for
//     components that don't need the 10 Hz ticker fields.
//
// The store still lives per-webview (Pulse runs its own JS bundle, so it
// gets its own singleton — that's correct, Pulse has its own listener pool).

const INITIAL_STATE: RecordingState = {
  status: 'idle',
  meetingId: null,
  elapsedMs: 0,
  audioLevel: 0,
  encryptedPath: null,
  error: null,
  systemAudioActive: false,
  systemAudioWarning: null,
  liveCaptionsWarning: null,
  liveCaptionsBlockedReason: null,
  liveCaptionsWarningDismissed: false,
  transcriptionBackend: null,
};

type StableState = Omit<RecordingState, 'elapsedMs' | 'audioLevel'>;

let currentState: RecordingState = INITIAL_STATE;
// Stable-fields snapshot — referentially equal across high-frequency ticker
// updates so `useRecordingStable()` consumers skip the 10 Hz re-render storm.
// Refreshed only when one of the stable fields actually changes.
let currentStableState: StableState = projectStable(currentState);
const subscribers = new Set<() => void>();

function projectStable(s: RecordingState): StableState {
  return {
    status: s.status,
    meetingId: s.meetingId,
    encryptedPath: s.encryptedPath,
    error: s.error,
    systemAudioActive: s.systemAudioActive,
    systemAudioWarning: s.systemAudioWarning,
    liveCaptionsWarning: s.liveCaptionsWarning,
    liveCaptionsBlockedReason: s.liveCaptionsBlockedReason,
    liveCaptionsWarningDismissed: s.liveCaptionsWarningDismissed,
    transcriptionBackend: s.transcriptionBackend,
  };
}

function stableEquals(a: StableState, b: StableState): boolean {
  return (
    a.status === b.status &&
    a.meetingId === b.meetingId &&
    a.encryptedPath === b.encryptedPath &&
    a.error === b.error &&
    a.systemAudioActive === b.systemAudioActive &&
    a.systemAudioWarning === b.systemAudioWarning &&
    a.liveCaptionsWarning === b.liveCaptionsWarning &&
    a.liveCaptionsBlockedReason === b.liveCaptionsBlockedReason &&
    a.liveCaptionsWarningDismissed === b.liveCaptionsWarningDismissed &&
    a.transcriptionBackend === b.transcriptionBackend
  );
}

function setState(updater: (s: RecordingState) => RecordingState): void {
  const next = updater(currentState);
  if (next === currentState) return;
  currentState = next;
  const nextStable = projectStable(next);
  if (!stableEquals(currentStableState, nextStable)) {
    currentStableState = nextStable;
  }
  for (const cb of subscribers) cb();
}

function getSnapshot(): RecordingState {
  return currentState;
}

function getStableSnapshot(): StableState {
  return currentStableState;
}

// ─── Global listener / timer lifecycle ──────────────────────────────────────

let activeSubscribers = 0;
let lastHeartbeatMs = 0;
/** After an explicit pause/resume, honour the optimistic status for this long so a
 *  `recording-state` heartbeat emitted just before Rust registered the toggle can't
 *  flicker it back (LUM-0097). */
const PAUSE_RESUME_GRACE_MS = 1000;
let explicitPauseResumeUntil = 0;
let unlistenHeartbeat: UnlistenFn | null = null;
let unlistenTranscriptError: UnlistenFn | null = null;
let unlistenLiveCaptionsBlocked: UnlistenFn | null = null;
let unlistenLiveCaptionsKickoff: UnlistenFn | null = null;
let unlistenRecordingStopped: UnlistenFn | null = null;
let unlistenRecordingFinalized: UnlistenFn | null = null;
let unlistenRecordingFinalizeFailed: UnlistenFn | null = null;
let unlistenBackendChanged: UnlistenFn | null = null;
let unlistenSystemAudioLive: UnlistenFn | null = null;
let backendPollTimer: ReturnType<typeof setInterval> | null = null;
let heartbeatFallbackTimer: ReturnType<typeof setInterval> | null = null;
let meetingIdPollTimer: ReturnType<typeof setInterval> | null = null;
let stopTransitionTimer: ReturnType<typeof setTimeout> | null = null;
let stopWatchdogTimer: ReturnType<typeof setTimeout> | null = null;
let listenersGeneration = 0;
let stoppingInFlight = false;
let startingInFlight = false;

/** Fail-safe: `stop()` hands the stopped→idle transition + `stoppingInFlight`
 *  reset entirely to the `recording-stopped` event. That event can be dropped
 *  (Windows WebView2 under load — the transcript path already guards against it),
 *  which would strand the UI in "Stopping…" forever with Start blocked. If it
 *  hasn't landed within this window, reconcile against the backend truth. */
const STOP_WATCHDOG_MS = 4000;

function closeRecordingChrome(): void {
  void invokeWithFeedback<void>('close_overlay_window');
  void invokeWithFeedback<void>('hide_pulse_window');
}

function clearStoppingInFlight(): void {
  stoppingInFlight = false;
}

function clearStopTransitionTimer(): void {
  if (stopTransitionTimer) {
    clearTimeout(stopTransitionTimer);
    stopTransitionTimer = null;
  }
}

function scheduleStopToIdleTransition(): void {
  clearStopTransitionTimer();
  stopTransitionTimer = setTimeout(() => {
    stopTransitionTimer = null;
    setState((s) => (s.status === 'stopped' ? { ...s, status: 'idle' } : s));
  }, 1500);
}

function clearStopWatchdog(): void {
  if (stopWatchdogTimer) {
    clearTimeout(stopWatchdogTimer);
    stopWatchdogTimer = null;
  }
}

/** Arm after a successful `stop_recording` RPC. If `recording-stopped` never
 *  fires, reconcile against `is_recording_active` so the UI can't get stuck in
 *  "Stopping…". Cancelled when the event does land (in the event handler). */
function armStopWatchdog(): void {
  clearStopWatchdog();
  stopWatchdogTimer = setTimeout(() => {
    stopWatchdogTimer = null;
    if (currentState.status !== 'stopping') return; // the event already handled it
    void invoke<boolean>('is_recording_active')
      .catch(() => false)
      .then((stillActive) => {
        if (currentState.status !== 'stopping') return;
        clearStoppingInFlight();
        if (stillActive) {
          // stop didn't take — return to a usable recording state so Stop can retry.
          setState((s) => (s.status === 'stopping' ? { ...s, status: 'recording' } : s));
          return;
        }
        // Backend confirms stopped but the event was dropped — finish teardown.
        closeRecordingChrome();
        scheduleStopToIdleTransition();
        setState((s) =>
          s.status === 'stopping'
            ? {
                ...s,
                status: 'stopped',
                audioLevel: 0,
                meetingId: null,
                systemAudioActive: false,
                systemAudioWarning: null,
                liveCaptionsWarning: null,
                liveCaptionsBlockedReason: null,
                liveCaptionsWarningDismissed: false,
                transcriptionBackend: null,
              }
            : s
        );
      });
  }, STOP_WATCHDOG_MS);
}

function quotaWarningMessage(reason: unknown, fallback?: string): string {
  // LUM-0236: managed cloud is configured but no session is active — not a
  // plan reason, so it is handled before `userMessageForQuotaReason` (whose
  // vocabulary is plan reasons only) rather than added to it. Reuses the exact
  // sentence Settings → Transcription already shows for this precondition
  // (`ManagedConfigPanel.tsx`), so Record never has to invent a second wording.
  if (reason === 'not_signed_in') return MANAGED_SIGNIN_REQUIRED_MESSAGE;
  if (typeof reason === 'string' && reason.length > 0) {
    return userMessageForQuotaReason(reason);
  }
  const described = describeQuotaBlockedError(fallback ?? reason);
  if (described) return described.userMessage;
  // Not a plan block at all. Rust also uses `live-captions-blocked` to report a
  // kick-off that failed for other reasons (LUM-0174), and its sentence is
  // already written for the user — falling through to the plan copy here would
  // blame billing for a network fault.
  if (typeof fallback === 'string' && fallback.trim().length > 0) return fallback.trim();
  return userMessageForQuotaReason(null);
}

/**
 * A backend sentence that is already user-ready, unless it is a raw
 * `quota_blocked:{…}` envelope — in which case it becomes the plan copy.
 *
 * Deliberately *not* `quotaWarningMessage`: that one falls back to the generic
 * plan sentence for anything it cannot parse, which would replace an accurate
 * message ("another recording is still active") with a false one about billing.
 */
function backendMessageForUser(message: string): string {
  return describeQuotaBlockedError(message)?.userMessage ?? message;
}

function setLiveCaptionsBlocked(payload: {
  meetingId?: string | undefined;
  reason?: string | null | undefined;
  message?: string | undefined;
}): void {
  const s = currentState;
  if (payload.meetingId && s.meetingId && payload.meetingId !== s.meetingId) return;
  setState((cur) => ({
    ...cur,
    liveCaptionsWarning: quotaWarningMessage(payload.reason, payload.message),
    // The typed cause straight from Rust — see `liveCaptionsBlockedReason`'s
    // doc comment. This is the one path that actually carries it.
    liveCaptionsBlockedReason: payload.reason ?? null,
    // A fresh refusal is a new fact — re-raise the banner even if an earlier one
    // was hidden.
    liveCaptionsWarningDismissed: false,
  }));
}

/// LUM-0144/kickoff-retry: the backend announces that a kick-off is waiting on a
/// previous session's drain instead of returning silently.
///
/// LUM-0174 changed what happens to the *terminal* statuses. This used to be
/// `status === 'waiting' ? message : null`, i.e. every non-waiting status wiped the
/// warning. Rust emits four terminal messages here — `another_session_active`,
/// `recording_no_longer_active`, `previous_session_never_released`, `kickoff_error`
/// (`ipc/transcription.rs`) — each already written for a user to read, and
/// `PendingDecision::Refuse` emits its one unconditionally rather than only after a
/// `waiting`. The frontend received every one of them and threw it away. Only
/// `started` means captions are genuinely coming; that is the single status that
/// clears the notice.
function setLiveCaptionsKickoffState(payload: {
  meetingId?: string;
  status?: string;
  message?: string;
}): void {
  const s = currentState;
  if (payload.meetingId && s.meetingId && payload.meetingId !== s.meetingId) return;
  if (payload.status === 'started') {
    setState((cur) => ({
      ...cur,
      liveCaptionsWarning: null,
      liveCaptionsBlockedReason: null,
      liveCaptionsWarningDismissed: false,
    }));
    return;
  }
  const message = payload.message?.trim();
  if (!message) return;
  setState((cur) => ({
    ...cur,
    // `failed` carries the raw kick-off error, which may be a `quota_blocked:{…}`
    // envelope. Route it through the same humaniser the banner uses so a JSON
    // blob can never reach the surface.
    liveCaptionsWarning: backendMessageForUser(message),
    // This event never carries a typed `reason` (unlike `live-captions-blocked`
    // above) — null it rather than leave a stale one from a prior refusal. This
    // is the one same-tick transient `shouldOfferCloudSyncRoute`'s doc comment
    // describes: `run_kickoff_with_retry`'s `Err` arm emits this immediately
    // before the typed `live-captions-blocked` event corrects it.
    liveCaptionsBlockedReason: null,
    liveCaptionsWarningDismissed: false,
  }));
}

function humanizeError(err: unknown): string {
  const quota = describeQuotaBlockedError(err);
  if (quota) return quota.userMessage;
  return describeUnknownError(err).userMessage;
}

async function startLiveCaptions(
  meetingId: string
): Promise<{ quotaWarning?: string; error?: string }> {
  try {
    await invoke<void>('start_transcription', {
      meeting_id: meetingId,
      meetingId,
      model: null,
    });
    return {};
  } catch (e) {
    const quota = describeQuotaBlockedError(e);
    if (quota) return { quotaWarning: quota.userMessage };
    presentAppError(e);
    return { error: describeUnknownError(e).userMessage };
  }
}

/** Meeting whose refusal state has already been pulled from Rust, so the
 *  reconcile below runs once per session rather than once per poll tick. */
let reconciledBlockMeetingId: string | null = null;

/**
 * Ask Rust why live captions are not running (LUM-0174).
 *
 * Tauri does not replay events to a listener that registers later, and this
 * store lives per-webview. A Pulse window that reloaded, or one built by
 * `open_pulse_window`'s cold-start fallback *after* `start_recording` already
 * spawned and failed the kick-off, would never see `live-captions-blocked` and
 * would sit on "Captions appear after a few seconds of speech" for the whole
 * meeting. The event stays the fast path; this is the one that cannot be missed.
 */
function reconcileLiveCaptionsBlock(meetingId: string): void {
  if (reconciledBlockMeetingId === meetingId) return;
  reconciledBlockMeetingId = meetingId;
  void invoke<{ meetingId: string; reason: string | null; message: string } | null>(
    'get_live_captions_block'
  )
    .then((block) => {
      if (!block || block.meetingId !== currentState.meetingId) return;
      setLiveCaptionsBlocked(block);
    })
    .catch(() => {});
}

function startGlobalListeners(): void {
  const generation = ++listenersGeneration;
  clearStopTransitionTimer();
  reconciledBlockMeetingId = null;
  // Snapshot the active meeting on every (re)start so that page reloads /
  // hot-reload of the JS bundle re-attach to an in-flight Rust recording.
  void invoke<boolean>('is_recording_active')
    .then((active) => {
      if (!active) return;
      return invoke<string | null>('get_active_meeting_id');
    })
    .then((id) => {
      if (!id) return;
      lastHeartbeatMs = Date.now();
      setState((s) => (s.status === 'idle' ? { ...s, status: 'recording', meetingId: id } : s));
      reconcileLiveCaptionsBlock(id);
    })
    .catch(() => {});

  void invoke<string | null>('get_active_transcription_backend')
    .then((backend) => {
      setState((s) => ({ ...s, transcriptionBackend: backend ?? s.transcriptionBackend }));
    })
    .catch(() => {});

  void listen<{
    durationMs: number;
    audioLevel: number;
    muted: boolean;
    isPaused: boolean;
  }>('recording-state', ({ payload }) => {
    lastHeartbeatMs = Date.now();
    setState((s) => {
      // During the pause/resume grace window, keep the user's explicit optimistic
      // status; a stale heartbeat must not flip 'paused' back to 'recording'.
      const inGrace =
        Date.now() < explicitPauseResumeUntil &&
        (s.status === 'paused' || s.status === 'recording');
      const status =
        s.status === 'stopping' || s.status === 'stopped'
          ? s.status
          : inGrace
            ? s.status
            : payload.isPaused
              ? 'paused'
              : 'recording';
      return { ...s, status, elapsedMs: payload.durationMs, audioLevel: payload.audioLevel };
    });
  }).then((fn) => {
    if (generation !== listenersGeneration) {
      fn();
      return;
    }
    unlistenHeartbeat = fn;
  });

  void listen<string>('transcription-error', ({ payload }) => {
    setState((s) => ({ ...s, error: `Transcription error: ${payload}` }));
  }).then((fn) => {
    if (generation !== listenersGeneration) {
      fn();
      return;
    }
    unlistenTranscriptError = fn;
  });

  void listen<string>('transcription-backend-changed', ({ payload }) => {
    setState((s) => ({ ...s, transcriptionBackend: payload ?? null }));
  }).then((fn) => {
    if (generation !== listenersGeneration) {
      fn();
      return;
    }
    unlistenBackendChanged = fn;
  });

  void listen<{
    systemAudioActive: boolean;
    systemAudioWarning: string | null;
  }>('system-audio-live-changed', ({ payload }) => {
    setState((s) => ({
      ...s,
      systemAudioActive: payload.systemAudioActive,
      systemAudioWarning: payload.systemAudioWarning ?? null,
    }));
  }).then((fn) => {
    if (generation !== listenersGeneration) {
      fn();
      return;
    }
    unlistenSystemAudioLive = fn;
  });

  void listen<{ meetingId?: string; reason?: string; message?: string }>(
    'live-captions-blocked',
    ({ payload }) => {
      setLiveCaptionsBlocked(payload);
    }
  ).then((fn) => {
    if (generation !== listenersGeneration) {
      fn();
      return;
    }
    unlistenLiveCaptionsBlocked = fn;
  });

  void listen<{ meetingId?: string; status?: string; message?: string }>(
    'live-captions-kickoff-state',
    ({ payload }) => {
      setLiveCaptionsKickoffState(payload);
    }
  ).then((fn) => {
    if (generation !== listenersGeneration) {
      fn();
      return;
    }
    unlistenLiveCaptionsKickoff = fn;
  });

  void listen<string>('recording-stopped', ({ payload }) => {
    const s = currentState;
    if (s.meetingId && payload && s.meetingId !== payload) return;
    if (s.status !== 'stopping' && s.status !== 'recording' && s.status !== 'paused') return;

    clearStopWatchdog();
    clearStoppingInFlight();
    closeRecordingChrome();
    scheduleStopToIdleTransition();
    setState((cur) => ({
      ...cur,
      status: 'stopped',
      audioLevel: 0,
      meetingId: null,
      systemAudioActive: false,
      systemAudioWarning: null,
      liveCaptionsWarning: null,
      liveCaptionsBlockedReason: null,
      liveCaptionsWarningDismissed: false,
      transcriptionBackend: null,
    }));
  }).then((fn) => {
    if (generation !== listenersGeneration) {
      fn();
      return;
    }
    unlistenRecordingStopped = fn;
  });

  void listen<{ meetingId: string; encryptedPath: string; durationMs: number }>(
    'recording-finalized',
    ({ payload }) => {
      const { meetingId, encryptedPath } = payload;
      if (!meetingId || !encryptedPath) return;
      setState((s) => (s.encryptedPath === encryptedPath ? s : { ...s, encryptedPath }));
      void invokeWithFeedback<void>('run_meeting_followup', {
        meeting_id: meetingId,
        meetingId,
        encrypted_path: encryptedPath,
        encryptedPath,
      });
    }
  ).then((fn) => {
    if (generation !== listenersGeneration) {
      fn();
      return;
    }
    unlistenRecordingFinalized = fn;
  });

  void listen<{ meetingId: string; message: string }>(
    'recording-finalize-failed',
    ({ payload }) => {
      setState((s) => ({
        ...s,
        error: `Could not finalize recording: ${payload.message}`,
      }));
    }
  ).then((fn) => {
    if (generation !== listenersGeneration) {
      fn();
      return;
    }
    unlistenRecordingFinalizeFailed = fn;
  });

  // Backend reliability fallback — only ticks while we believe the recording is active.
  backendPollTimer = setInterval(() => {
    const s = currentState;
    if (s.status !== 'recording' && s.status !== 'paused') return;
    void invoke<string | null>('get_active_transcription_backend')
      .then((backend) => {
        setState((cur) => {
          if (cur.status !== 'recording' && cur.status !== 'paused') return cur;
          const next = backend ?? null;
          return cur.transcriptionBackend === next ? cur : { ...cur, transcriptionBackend: next };
        });
      })
      .catch(() => {});
  }, 1000);

  // Heartbeat-missed fallback: if event stream stalls (>1.2 s gap), poll Rust.
  heartbeatFallbackTimer = setInterval(() => {
    const s = currentState;
    if (s.status !== 'recording' && s.status !== 'paused') return;
    if (Date.now() - lastHeartbeatMs <= 1200) return;
    void Promise.all([
      invoke<number>('get_recording_duration_ms').catch(() => null),
      invoke<number>('get_audio_level').catch(() => null),
    ]).then(([durationMs, audioLevel]) => {
      setState((cur) => {
        if (cur.status !== 'recording' && cur.status !== 'paused') return cur;
        return {
          ...cur,
          elapsedMs: durationMs ?? cur.elapsedMs,
          audioLevel: audioLevel ?? cur.audioLevel,
        };
      });
    });
  }, 300);

  // Meeting-id reconciliation so cross-window actions target the live session.
  meetingIdPollTimer = setInterval(() => {
    const s = currentState;
    // Idle-desync recovery: the backend is recording but the UI shows idle (e.g.
    // start() hit the 'already recording' branch but couldn't resolve the id).
    // Guarded against racing an in-flight start/stop. (LUM-0097)
    if (s.status === 'idle' && !startingInFlight && !stoppingInFlight) {
      void invoke<boolean>('is_recording_active')
        .then((active) => (active ? invoke<string | null>('get_active_meeting_id') : null))
        .then((id) => {
          if (!id) return;
          setState((cur) =>
            cur.status === 'idle' && !startingInFlight && !stoppingInFlight
              ? { ...cur, status: 'recording', meetingId: id }
              : cur
          );
          reconcileLiveCaptionsBlock(id);
        })
        .catch(() => {});
      return;
    }
    if (s.status !== 'recording' && s.status !== 'paused') return;
    void invoke<boolean>('is_recording_active')
      .then((active) => {
        if (!active) {
          setState((cur) => {
            if (cur.status !== 'recording' && cur.status !== 'paused') return cur;
            return {
              ...cur,
              status: 'idle',
              meetingId: null,
              audioLevel: 0,
              systemAudioActive: false,
              systemAudioWarning: null,
              liveCaptionsWarning: null,
              liveCaptionsBlockedReason: null,
              liveCaptionsWarningDismissed: false,
              transcriptionBackend: null,
            };
          });
          return null;
        }
        return invoke<string | null>('get_active_meeting_id');
      })
      .then((id) => {
        if (!id) return;
        setState((cur) => (cur.meetingId === id ? cur : { ...cur, meetingId: id }));
        reconcileLiveCaptionsBlock(id);
      })
      .catch(() => {});
  }, 1200);
}

function stopGlobalListeners(): void {
  listenersGeneration++;
  clearStopTransitionTimer();
  clearStopWatchdog();
  unlistenHeartbeat?.();
  unlistenHeartbeat = null;
  unlistenTranscriptError?.();
  unlistenTranscriptError = null;
  unlistenLiveCaptionsBlocked?.();
  unlistenLiveCaptionsBlocked = null;
  unlistenLiveCaptionsKickoff?.();
  unlistenLiveCaptionsKickoff = null;
  unlistenRecordingStopped?.();
  unlistenRecordingStopped = null;
  unlistenRecordingFinalized?.();
  unlistenRecordingFinalized = null;
  unlistenRecordingFinalizeFailed?.();
  unlistenRecordingFinalizeFailed = null;
  unlistenBackendChanged?.();
  unlistenBackendChanged = null;
  unlistenSystemAudioLive?.();
  unlistenSystemAudioLive = null;
  if (backendPollTimer) clearInterval(backendPollTimer);
  backendPollTimer = null;
  if (heartbeatFallbackTimer) clearInterval(heartbeatFallbackTimer);
  heartbeatFallbackTimer = null;
  if (meetingIdPollTimer) clearInterval(meetingIdPollTimer);
  meetingIdPollTimer = null;
}

function subscribe(cb: () => void): () => void {
  subscribers.add(cb);
  activeSubscribers++;
  if (activeSubscribers === 1) startGlobalListeners();
  return () => {
    subscribers.delete(cb);
    activeSubscribers--;
    if (activeSubscribers === 0) stopGlobalListeners();
  };
}

// ─── Stable action callbacks ────────────────────────────────────────────────

const start = async (): Promise<void> => {
  // Re-entrancy guard: `status` stays 'idle' while start_recording is in flight
  // (mic-permission prompt / device init can be slow), so the Record button stays
  // enabled — a second click would fire a second start_recording + open_pulse_window.
  if (startingInFlight || stoppingInFlight) return;
  startingInFlight = true;
  let recordingStarted = false;
  try {
    clearStopTransitionTimer();
    setState((s) => ({
      ...s,
      error: null,
      systemAudioWarning: null,
      liveCaptionsWarning: null,
      liveCaptionsBlockedReason: null,
    }));
    const res = await invoke<{
      meetingId: string;
      systemAudioActive: boolean;
      systemAudioWarning: string | null;
    }>('start_recording');
    recordingStarted = true;
    const { meetingId: meeting_id, systemAudioActive, systemAudioWarning } = res;
    setState((s) => ({
      ...s,
      status: 'recording',
      meetingId: meeting_id,
      elapsedMs: 0,
      audioLevel: 0,
      encryptedPath: null,
      systemAudioActive,
      systemAudioWarning,
    }));

    // Speechmatics is kicked off on the Rust side inside `start_recording`
    // (see `kick_off_speechmatics`), so the WS handshake overlaps with this
    // open_pulse_window roundtrip and the user-visible UI work. We still
    // invoke `start_transcription` as a no-op fallback: if the kick-off
    // skipped (missing API key) the user may have configured it just before
    // hitting Record, and this gives them a second chance. The IPC is
    // idempotent — when Speechmatics is already running it returns Ok(())
    // without restarting.
    //
    // Pulse is preloaded hidden at startup so showing it is just an
    // `app.emit_to("pulse", "pulse-set-meeting-id", …)` + show, which no
    // longer races with anything on the main thread.
    const pulse = await invokeWithFeedback<void>('open_pulse_window', {
      meeting_id,
      meetingId: meeting_id,
    });
    const liveCaptions = await startLiveCaptions(meeting_id);
    if (!pulse.ok) {
      await invokeWithFeedback<void>('stop_recording');
      setState((s) => ({
        ...s,
        status: 'idle',
        meetingId: null,
        error: 'Could not open the recording window. Please try again.',
      }));
      return;
    }
    if (liveCaptions.quotaWarning) {
      // The BYOK/self-hosted synchronous kick-off path (`startLiveCaptions`'s
      // `describeQuotaBlockedError` branch) never yields `not_signed_in` — it
      // is plan reasons only — so this is never the sign-in precondition.
      setState((s) => ({
        ...s,
        liveCaptionsWarning: liveCaptions.quotaWarning ?? null,
        liveCaptionsBlockedReason: null,
      }));
    }
    if (liveCaptions.error) {
      setState((s) => ({ ...s, error: liveCaptions.error ?? null }));
    }
  } catch (e) {
    const msg = String(e);
    if (msg.toLowerCase().includes('already recording')) {
      const active = await invoke<boolean>('is_recording_active').catch(() => false);
      const id = active
        ? await invoke<string | null>('get_active_meeting_id').catch(() => null)
        : null;
      if (id) {
        setState((s) => ({ ...s, status: 'recording', meetingId: id, error: null }));
        await invokeWithFeedback<void>('open_pulse_window', { meeting_id: id, meetingId: id });
      }
      return;
    }
    if (recordingStarted) {
      await invokeWithFeedback<void>('stop_recording');
    }
    presentAppError(e);
    setState((s) => ({ ...s, status: 'idle', error: humanizeError(e) }));
  } finally {
    startingInFlight = false;
  }
};

const stop = async (): Promise<void> => {
  if (stoppingInFlight) return;
  stoppingInFlight = true;
  setState((s) => ({ ...s, status: 'stopping', audioLevel: 0, error: null }));
  try {
    // `stop_recording` returns as soon as capture is detached; stream joins,
    // ASR drain, and encryption continue on Rust worker threads. UI chrome
    // closes on the `recording-stopped` event — do not block here on that work.
    const sr = await invokeWithFeedback<{ meetingId: string; durationMs: number }>(
      'stop_recording'
    );
    if (!sr.ok) {
      clearStoppingInFlight();
      closeRecordingChrome();
      setState((s) => ({
        ...s,
        status: 'idle',
        audioLevel: 0,
        error: 'Could not stop recording. Please try again.',
      }));
      return;
    }
    // `recording-stopped` event owns stopped→idle transition and chrome teardown.
    // Arm a watchdog in case that event is dropped, so we never stick in "Stopping…".
    armStopWatchdog();
  } catch (e) {
    clearStopWatchdog();
    clearStoppingInFlight();
    closeRecordingChrome();
    presentAppError(e);
    setState((s) => ({ ...s, status: 'idle', error: humanizeError(e) }));
  }
};

const pause = async (): Promise<void> => {
  const r = await invokeWithFeedback<void>('pause_recording');
  if (!r.ok) return;
  explicitPauseResumeUntil = Date.now() + PAUSE_RESUME_GRACE_MS;
  setState((s) => ({ ...s, status: 'paused' }));
};

const resume = async (): Promise<void> => {
  const r = await invokeWithFeedback<void>('resume_recording');
  if (!r.ok) return;
  explicitPauseResumeUntil = Date.now() + PAUSE_RESUME_GRACE_MS;
  setState((s) => ({ ...s, status: 'recording' }));
};

const dismissSystemAudioWarning = (): void => {
  setState((s) => ({ ...s, systemAudioWarning: null }));
};

/**
 * Hide the verbose plan banner. It does **not** clear `liveCaptionsWarning`:
 * the capture-status region and the Pulse caption panel keep reporting the
 * refusal for the rest of the session (LUM-0174).
 */
const dismissLiveCaptionsWarning = (): void => {
  setState((s) =>
    s.liveCaptionsWarningDismissed ? s : { ...s, liveCaptionsWarningDismissed: true }
  );
};

const dismissError = (): void => {
  setState((s) => ({ ...s, error: null }));
};

// ─── Public hooks ───────────────────────────────────────────────────────────

export function useRecording(): UseRecordingReturn {
  const state = useSyncExternalStore(subscribe, getSnapshot, getSnapshot);
  return {
    ...state,
    start,
    stop,
    pause,
    resume,
    dismissSystemAudioWarning,
    dismissLiveCaptionsWarning,
    dismissError,
  };
}

/**
 * Like `useRecording()` but **skips** the 10 Hz ticker fields
 * (`elapsedMs`, `audioLevel`) so the caller does not re-render on every
 * Rust heartbeat. Use this from components that only react to status /
 * meeting-id changes — most pages in the app fit this profile.
 *
 * The returned object exposes the same action callbacks as `useRecording()`
 * so it is a drop-in replacement for callers that never read the ticker.
 */
export function useRecordingStable(): Omit<UseRecordingReturn, 'elapsedMs' | 'audioLevel'> {
  const state = useSyncExternalStore(subscribe, getStableSnapshot, getStableSnapshot);
  return {
    ...state,
    start,
    stop,
    pause,
    resume,
    dismissSystemAudioWarning,
    dismissLiveCaptionsWarning,
    dismissError,
  };
}
