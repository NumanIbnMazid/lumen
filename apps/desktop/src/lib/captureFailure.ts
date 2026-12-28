/**
 * Why a session produced no transcript, in the user's words (LUM-0152).
 *
 * The defect this closes: the app knew a capture session failed because
 * his plan was inactive — it logged `live captions blocked: subscription_inactive`
 * and then `Transcription produced no usable lines` — and the session view
 * showed *"An unexpected problem occurred."* The in-recording Pulse banner had
 * said the honest thing seconds earlier; that honesty was destroyed at stop.
 *
 * So this module deliberately does **not** invent new wording for a plan block.
 * It routes straight through {@link userMessageForQuotaReason}, which is the
 * exact function the Pulse banner uses, so the sentence the user reads after the
 * meeting is byte-for-byte the sentence they read during it.
 *
 * Kept pure and hook-free (mirroring `meetingRecovery.ts`) so every branch of the
 * decision table is testable without Tauri.
 */

import { describeUnknownError, userMessageForQuotaReason } from './userFacingError.js';

/** Mirrors `CaptureFailure` in `src-tauri/src/post_meeting/capture_failure.rs`. */
export type CaptureFailure = {
  /**
   * `plan_blocked` | `transcription_unavailable` | `no_speech_detected` |
   * `recording_missing` | `unknown`. Treated as a closed vocabulary: anything
   * unrecognised degrades to the honest-unknown branch, never to silence.
   */
  code: string;
  /** Plan reason for `plan_blocked` — the `userMessageForQuotaReason` vocabulary. */
  reason?: string | null;
  /** Unix ms the failure was recorded. */
  atMs?: number;
};

export type EmptySessionExplanation = {
  /** Short statement of what happened. Never blames the user. */
  headline: string;
  /** One or two sentences that name the cause and the next action. */
  detail: string;
  /**
   * True when Lumen genuinely does not know. The *only* case where generic
   * "we don't know" copy is allowed — the whole ticket is that this branch was
   * being used for fully diagnosed failures.
   */
  unknown: boolean;
};

/** Why the "Create recap" call to action is not offered. Stated, never silent. */
export const RECAP_NEEDS_TRANSCRIPT =
  'A recap is written from the transcript, so there is nothing to summarise until this session has one.';

/**
 * Turn a recorded failure into the copy the session view shows.
 *
 * `null`/`undefined` means no reason was ever recorded — which is a real state
 * (sessions that failed before this shipped, or an app kill with no stop path).
 * It must read as "we did not record why", not as "an unexpected problem".
 */
export function explainCaptureFailure(
  failure: CaptureFailure | null | undefined
): EmptySessionExplanation {
  const reason = failure?.reason?.trim() || null;

  switch (failure?.code) {
    case 'plan_blocked':
      return {
        headline: 'Live captions were blocked for this session',
        // Identical wording to the in-recording Pulse banner, by construction.
        detail: userMessageForQuotaReason(reason),
        unknown: false,
      };
    case 'no_speech_detected':
      return {
        headline: 'No speech was recognised in this recording',
        detail:
          'Lumen processed the audio and found nothing it could transcribe. If you expected words here, check that the right microphone and system audio were captured.',
        unknown: false,
      };
    case 'transcription_unavailable':
      return {
        headline: 'Transcription could not run for this session',
        detail:
          'The transcription service was unavailable. If this session has saved audio, you can try transcription again.',
        unknown: false,
      };
    case 'batch_not_run':
      return {
        headline: 'No transcript was saved',
        detail:
          'Automatic transcription after recording is off. You can transcribe the saved audio from this session.',
        unknown: false,
      };
    case 'batch_key_missing':
      return {
        headline: 'Saved audio needs a transcription key',
        detail:
          'Add your Speechmatics API key in Settings → Transcription, then choose Transcribe from saved audio.',
        unknown: false,
      };
    case 'recording_missing':
      return {
        headline: 'No audio was saved for this session',
        detail:
          'There is no recording on disk for this session, so a transcript cannot be produced from it.',
        unknown: false,
      };
    default:
      return {
        headline: 'This session has no transcript',
        detail:
          'Lumen did not record why this one produced nothing. Your audio and notes are unchanged.',
        unknown: true,
      };
  }
}

/**
 * The message shown when a recovery run fails, while the user is watching.
 *
 * Replaces the previous *"See the Recap tab for details"*, which pointed at a
 * banner that only said "An unexpected problem occurred" — a dead end confirmed
 * on screen in the session-4 QA run.
 */
export function recoveryFailureMessage(
  code: string | null | undefined,
  reason: string | null | undefined,
  message?: string
): string {
  if (code === 'recap_failed') {
    return describeUnknownError(message, { command: 'generate_summary' }).userMessage;
  }
  const explanation = explainCaptureFailure(code ? { code, reason: reason ?? null } : null);
  if (explanation.unknown) {
    return 'Transcribing from audio did not finish, and Lumen could not tell why. Your audio is unchanged — you can try again.';
  }
  return `Transcribing from audio did not finish. ${explanation.detail}`;
}
