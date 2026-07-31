/**
 * Collapsed-Pulse capture-progress state (LUM-0134).
 *
 * Pulse defaults to collapsed, so a user who never finds the `Captions` toggle
 * sees only a timer, a vendor label and an `aria-hidden` level bar. On a vendor
 * that commits late that window sat at 01:04 with nothing visible and read as
 * broken. This resolves what the collapsed header should say about **capture and
 * stream health** — never about accuracy, correctness or verification, which is
 * LUM-0130's boundary.
 *
 * Deliberate input choices:
 *
 * - `finalCount` only. Transcript **partials** are not an input: they arrive at
 *   3–10 Hz on the audio-capture thread and must not reach the Pulse shell (see
 *   the subscription comment in `Pulse.tsx`). The pre-first-caption signal is
 *   therefore time + audio level, not partial text.
 * - `heardAudio` is a sticky latch owned by the caller. `audioLevel` alone is
 *   instantaneous and drops to ~0 between words, so keying the "no sound yet"
 *   copy on it directly would flap once per syllable.
 *
 * Pure and hook-free so the state machine is testable without mounting Pulse
 * (which owns Tauri listeners and OS-window resizes) — the same split as
 * {@link ./stableSpeakerChrome.ts}'s `stableSpeakerChromeForOrder`.
 */

/** Mirrors `RecordingStatus` in `hooks/useRecording.ts`. */
export type CaptureProgressStatus = 'idle' | 'recording' | 'paused' | 'stopping' | 'stopped';

export type CaptureProgressKind =
  | 'inactive'
  | 'blocked'
  | 'paused'
  | 'silent'
  | 'listening'
  | 'waiting'
  | 'captioning';

/** Mixer RMS (mic ⊔ system, see `audio/mixer.rs`) that counts as sound reaching us. */
export const CAPTURE_AUDIBLE_LEVEL = 0.02;
/** Stay optimistic this long before saying nothing has been picked up — silence is legitimate. */
export const CAPTURE_SILENCE_HINT_MS = 6_000;
/** Past this, a caption-less stream is a late finalizer rather than a cold start. */
export const CAPTURE_SLOW_CAPTION_MS = 20_000;

/**
 * One vocabulary, not two: these are the exact strings the expanded panel's
 * placeholder already shows (`PulseListeningPlaceholder` in
 * `windows/PulseTranscriptPanel.tsx`).
 */
export const CAPTURE_LISTENING_LABEL = 'Listening…';
export const CAPTURE_FIRST_CAPTION_HINT = 'Captions appear after a few seconds of speech.';
/** Lead-in for a refused stream. Deliberately not "Listening" — nothing is listening. */
export const CAPTURE_BLOCKED_LABEL = 'Captions off';

export interface CaptureProgressInput {
  status: CaptureProgressStatus;
  /** Recording duration from the heartbeat. Quantise at the call site — thresholds are seconds-grained. */
  elapsedMs: number;
  /** Instantaneous mixer RMS. Optional: `heardAudio` is the flap-free signal. */
  audioLevel?: number;
  /** Finalised captions for this meeting. Partials are intentionally excluded. */
  finalCount: number;
  /** Sticky: audio crossed {@link CAPTURE_AUDIBLE_LEVEL} at least once this session. */
  heardAudio?: boolean;
  /**
   * Why live captions were refused, already in the user's words (LUM-0174).
   *
   * Highest precedence of every input, above `captioning` as well as the early
   * states: a refusal can arrive mid-session (`maybe_stop_live_for_quota`) after
   * captions have already landed, and "captions are coming through" would then be
   * false about the rest of the meeting. Nothing else in this table may describe a
   * refused stream as listening, waiting, or on the way.
   */
  blockedMessage?: string | null | undefined;
  /**
   * Whether the captions pane is already open (LUM-0196).
   *
   * Without this the hint told the user to open something they were already
   * reading, for the whole meeting — the one instruction guaranteed to be wrong
   * for anyone actually watching their captions. When the pane is open the same
   * state is still worth reporting; it just should not issue an instruction that
   * has already been carried out.
   */
  captionsVisible?: boolean | undefined;
}

export interface CaptureProgress {
  kind: CaptureProgressKind;
  /** Short lead-in. Empty while `inactive`. */
  label: string;
  /** One sentence of detail. Empty while `inactive`. */
  detail: string;
  /** Flattened sentence for the `aria-live` region. Empty while `inactive`. */
  announcement: string;
}

const INACTIVE: CaptureProgress = {
  kind: 'inactive',
  label: '',
  detail: '',
  announcement: '',
};

function present(kind: CaptureProgressKind, label: string, detail: string): CaptureProgress {
  // The ellipsis is a visual "still going" cue; screen readers get a sentence.
  return { kind, label, detail, announcement: `${label.replace(/…$/, '')}. ${detail}` };
}

function finiteOrZero(value: number | undefined): number {
  return typeof value === 'number' && Number.isFinite(value) ? Math.max(0, value) : 0;
}

/**
 * Decide what the Pulse capture-status region should report.
 *
 * Precedence: not live → **refused** → paused → captions landed → nothing heard
 * → slow finalizer → the ordinary early wait.
 */
export function captureProgressState(input: CaptureProgressInput): CaptureProgress {
  const { status, finalCount } = input;
  if (status !== 'recording' && status !== 'paused') return INACTIVE;

  const blockedMessage = input.blockedMessage?.trim();
  if (blockedMessage) {
    // The reason and the remedy come from `userMessageForQuotaReason`, which is
    // also what the banner and the post-meeting recap show — one sentence, one
    // source, so the three surfaces cannot drift apart.
    return present('blocked', CAPTURE_BLOCKED_LABEL, blockedMessage);
  }

  if (status === 'paused') {
    // The HUD already reads "Paused"; this says what that means for capture.
    return present('paused', 'Paused', 'Audio capture is on hold.');
  }

  const elapsedMs = finiteOrZero(input.elapsedMs);
  const hasSound =
    input.heardAudio === true || finiteOrZero(input.audioLevel) >= CAPTURE_AUDIBLE_LEVEL;

  if (finalCount > 0) {
    return present(
      'captioning',
      CAPTURE_LISTENING_LABEL,
      input.captionsVisible === true
        ? 'Captions are coming through.'
        : 'Captions are coming through — open Captions to read them.'
    );
  }
  if (!hasSound && elapsedMs >= CAPTURE_SILENCE_HINT_MS) {
    // Not an error: a quiet room is legitimate. It reports what capture sees.
    return present('silent', CAPTURE_LISTENING_LABEL, 'No sound picked up yet.');
  }
  if (hasSound && elapsedMs >= CAPTURE_SLOW_CAPTION_MS) {
    // The late-finalizer case: capture is provably fine, captions are not late
    // *because* something broke. No vendor is named — routing stays invisible.
    return present(
      'waiting',
      CAPTURE_LISTENING_LABEL,
      'Sound is coming through. Captions are still on the way.'
    );
  }
  return present('listening', CAPTURE_LISTENING_LABEL, CAPTURE_FIRST_CAPTION_HINT);
}
