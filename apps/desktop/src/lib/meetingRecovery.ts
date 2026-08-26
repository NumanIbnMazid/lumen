/**
 * Transcript recovery offer state (LUM-0151, completing the P0 #5 recovery path).
 *
 * A session can end with **zero transcript segments** while its audio sits safely
 * on disk — live captions never connected, the plan was inactive, the app died
 * before finalize. `ipc/recovery.rs` can turn that audio back into a transcript,
 * but until now **nothing in the UI reached those commands**: `retranscribe_meeting`
 * and `meeting_recovery_status` were registered in `main.rs` with zero frontend
 * callers, so a QA pass over the whole session surface (Recap, Transcript, Notes,
 * Playback, Export, Assistant) found no control that could start a recovery. The
 * user was shown a bare "No transcript available" with no reason and no next
 * action, on a session whose audio was recoverable the entire time.
 *
 * This module owns the **decision and the wording**, kept pure and hook-free so
 * the whole state machine is testable without Tauri, mirroring the split used by
 * {@link ./captureProgress.ts}.
 *
 * Honesty rules encoded here, in priority order — the product's worst outcome is
 * a silent failure, so an unavailable recovery must still explain itself:
 *
 * 1. Never offer an action that cannot succeed. `canRecover` false ⇒ explain.
 * 2. Never claim the audio is gone when it is merely unreadable, and never claim
 *    it exists when it does not — those are different user situations with
 *    different remedies.
 * 3. Re-running transcription on a session that already has lines **spends money
 *    and replaces existing content**, so it is never the default and always
 *    states what it will replace.
 */

import type { CaptureFailure } from './captureFailure.js';

/** Mirrors `RecoveryStatus` in `src-tauri/src/ipc/recovery.rs`. */
export type MeetingRecoveryStatus = {
  meetingId: string;
  /** `recovery` (0 segments) | `reprocess` (>=1 segment). */
  mode: 'recovery' | 'reprocess';
  segmentCount: number;
  canRecover: boolean;
  /** Same vocabulary as `RecoveryError.code`; set when `canRecover` is false. */
  blockedCode?: string | null;
  requiresConfirmation: boolean;
  audioPresent: boolean;
  audioBytes: number;
  audioUnencrypted: boolean;
  inTrash: boolean;
  inFlight: boolean;
  /**
   * LUM-0152 — why this session produced no transcript, recorded when the pass
   * failed. Absent when nothing was recorded (a session from before the record
   * existed, or a kill with no stop path), which the UI must state as "we did
   * not record why" rather than as "an unexpected problem".
   */
  captureFailure?: CaptureFailure | null;
};

/** Mirrors `RecoveryError` in `src-tauri/src/ipc/recovery.rs`. */
export type MeetingRecoveryError = {
  code: string;
  message: string;
  reason?: string | null;
  segmentCount?: number | null;
};

export type RecoveryOffer =
  | { kind: 'hidden' }
  | { kind: 'running'; detail: string }
  | { kind: 'blocked'; detail: string }
  | {
      kind: 'offer';
      /** Button label. */
      label: string;
      /** One sentence under the button. Always states the consequence. */
      detail: string;
      /** True when the caller must pass `confirmReprocess`. */
      requiresConfirmation: boolean;
      /** True when the caller must pass `restoreFromTrash`. */
      restoresFromTrash: boolean;
    };

/**
 * Why a recovery cannot be offered, in the user's terms.
 *
 * Deliberately does **not** reuse the backend `message`: those are written for a
 * developer reading a log. Anything unrecognised falls through to a generic line
 * that still admits the code, so a new backend reason degrades to "we don't know"
 * rather than to silence.
 */
export function recoveryBlockedDetail(code: string | null | undefined): string {
  switch (code) {
    case 'no_recording':
      return 'No audio was saved for this session, so there is nothing to transcribe.';
    case 'audio_no_longer_available':
      return 'The audio for this session is no longer on disk, so it cannot be transcribed.';
    case 'audio_file_empty':
      return 'The saved audio file is empty, so there is nothing to transcribe.';
    case 'audio_unreadable':
      return 'The saved audio could not be read, so it cannot be transcribed.';
    case 'meeting_not_found':
      return 'This session could not be found.';
    default:
      return 'This session cannot be transcribed from its audio right now.';
  }
}

/** Human size for the reassurance line — the point is "your audio is safe". */
export function formatAudioSize(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 MB';
  const mb = bytes / (1024 * 1024);
  if (mb < 0.1) return '<0.1 MB';
  if (mb < 10) return `${mb.toFixed(1)} MB`;
  return `${Math.round(mb)} MB`;
}

/**
 * The single decision point for the affordance.
 *
 * `hidden` is returned only when there is genuinely nothing to say — status not
 * loaded yet, or a healthy session with a transcript already showing. A session
 * that *failed* always gets either an offer or an explanation.
 */
export function recoveryOffer(
  status: MeetingRecoveryStatus | null,
  options?: { hasTranscript?: boolean }
): RecoveryOffer {
  if (!status) return { kind: 'hidden' };
  if (status.inFlight) {
    return {
      kind: 'running',
      detail: 'Transcribing from the saved audio. This can take a few minutes.',
    };
  }

  // A healthy session that already shows lines must not carry a re-run button in
  // the empty state; reprocess lives behind an explicit menu, never here.
  if (options?.hasTranscript && status.mode === 'reprocess') {
    return { kind: 'hidden' };
  }

  if (!status.canRecover) {
    return { kind: 'blocked', detail: recoveryBlockedDetail(status.blockedCode) };
  }

  const trashNote = status.inTrash ? ' This session will be restored from Trash.' : '';

  if (status.mode === 'reprocess') {
    return {
      kind: 'offer',
      label: 'Transcribe again from audio',
      detail: `This replaces the ${status.segmentCount} line${
        status.segmentCount === 1 ? '' : 's'
      } already saved for this session and uses transcription from your plan.${trashNote}`,
      requiresConfirmation: true,
      restoresFromTrash: status.inTrash,
    };
  }

  return {
    kind: 'offer',
    label: 'Transcribe from saved audio',
    detail: `The audio for this session was saved (${formatAudioSize(
      status.audioBytes
    )}) and can still be transcribed.${trashNote}`,
    requiresConfirmation: false,
    restoresFromTrash: status.inTrash,
  };
}
