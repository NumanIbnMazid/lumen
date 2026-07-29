/**
 * What a screen reader is told about **live capture** while a recording runs
 * (LUM-0164, WCAG 4.1.3 Status Messages).
 *
 * ## The defect this closes
 *
 * A live app observation across an entire real recording found **zero**
 * `aria-live` regions on any capture surface: the first two appeared only at the
 * instant recording stopped. So a screen-reader user was told nothing when
 * capture started, nothing when captions were refused, and nothing when the
 * stream recovered — for the whole meeting. Three separate causes, all fixed
 * together (full write-up in `docs/project/handoffs/session10/W44-live-capture-a11y.md`):
 *
 * 1. `liveTranscriptAnnouncer.ts` stays silent until transcript *evidence*
 *    exists. Measured over 179 real sessions the median wait to the first
 *    committed line is **7.1 s** (p90 17.1 s, max 98.4 s), and when captions
 *    never arrive at all — a refused plan, a dead vendor — it is silent for the
 *    entire meeting. That was the observed run.
 * 2. `PulseCaptureProgress` returned `null` while inactive, so its live region
 *    was *inserted already containing* its first message. A live region must be
 *    in the accessibility tree before its content changes or the change is not
 *    observed as an update.
 * 3. That component announced its truncated visual copy rather than the sentence
 *    it had composed for speech.
 *
 * ## Why the unit is a state transition and not transcript content
 *
 * Measured on the owner's real corpus — 90,423 committed-line inter-arrival
 * samples across 185 live meetings (`session8/W38-a11y-interaction.md` §1):
 * a naive `aria-live` on the transcript container produces **95.5
 * announcements/min at p50 and 145 in the worst measured minute**, 90.7% of them
 * ≤3 words, because `groupIntoSentences` merges a median of 10.8 vendor segments
 * into one rendered row and every merge is a text mutation the region reports.
 * At 200 wpm that queue needs more speech-seconds than the meeting has elapsed
 * seconds in 86 of 141 meetings, and it is the **same** polite queue a capture
 * failure would have to wait behind. Flooding here is worse than silence.
 *
 * This module emits **3 announcements for a healthy meeting**, independent of
 * meeting length and of how finely the vendor segments.
 *
 * ## Honesty rules
 *
 * - It announces **capture**, never a promise about captions. `status ===
 *   'recording'` is a backend-confirmed fact (the same one the timer renders);
 *   "captions are on the way" is not, and only `captureProgressState` may say it.
 * - It never announces transcript content and never names a speaker — LUM-0161
 *   measures short-row attribution at 0–20% correct.
 * - Only a refusal is `assertive`. A capture failure discovered after the
 *   meeting cannot be undone; an ordinary "still waiting" can.
 *
 * Pure and hook-free so every branch is testable without mounting Pulse, which
 * owns Tauri listeners and OS-window resizes — the same split as
 * {@link ./captureProgress.ts}.
 */

import type { CaptureProgressKind } from './captureProgress.js';

/**
 * Floor between two announcements, below which a transition is coalesced away.
 *
 * Chosen against the state machine's own thresholds rather than by feel: the
 * shortest gap between two *legitimate* transitions is `listening` at 0 s →
 * `silent` at {@link ./captureProgress.ts CAPTURE_SILENCE_HINT_MS} = 6 s. A 5 s
 * floor therefore cannot suppress a real state change; it only absorbs input
 * that is flapping.
 */
export const CAPTURE_ANNOUNCE_MIN_GAP_MS = 5_000;

/** Announcements in one session after which {@link CAPTURE_ANNOUNCE_BACKOFF_GAP_MS} takes over. */
export const CAPTURE_ANNOUNCE_BACKOFF_AFTER = 6;

/**
 * The floor after backoff. Edge-triggering plus a fixed floor is still unbounded
 * if the *input* flaps — `blocked` clearing and re-arming, or
 * `entitlement.minutesRemaining` oscillating around 0 in `Pulse.tsx`. A monotone
 * backoff is self-limiting and, unlike a hard ceiling, never goes silent.
 */
export const CAPTURE_ANNOUNCE_BACKOFF_GAP_MS = 30_000;

export interface CaptureAnnouncerState {
  /**
   * Kind most recently **announced** — deliberately not the most recently
   * computed one. A transition suppressed by the gap leaves this untouched, so
   * the next evaluation re-checks and emits whatever is current by then. That is
   * what makes the rule coalesce to the latest rather than queue intermediates.
   */
  announcedKind: CaptureProgressKind | null;
  /** `nowMs` of the last emitted announcement; -1 before any. */
  lastAnnouncedAtMs: number;
  /** Emitted this session. Drives the backoff. */
  count: number;
  /** True once this session's opening line has been emitted. */
  opened: boolean;
}

export const INITIAL_CAPTURE_ANNOUNCER_STATE: CaptureAnnouncerState = {
  announcedKind: null,
  lastAnnouncedAtMs: -1,
  count: 0,
  opened: false,
};

export interface CaptureAnnouncerInput {
  /** Current kind from {@link ./captureProgress.ts captureProgressState}. */
  kind: CaptureProgressKind;
  /**
   * The refusal sentence for `blocked`, already in the user's words — it comes
   * from `userMessageForQuotaReason`, the same function the banner and the
   * post-meeting recap use, so the three surfaces cannot drift apart. Ignored
   * for every other kind.
   */
  detail?: string | undefined;
  /** `Date.now()`-scale clock, injected so this stays pure and testable. */
  nowMs: number;
}

export interface CaptureAnnouncerResult {
  /** Text to place in the live region, or null to leave both regions untouched. */
  message: string | null;
  /** Route to the `assertive` region rather than the `polite` one. */
  assertive: boolean;
  state: CaptureAnnouncerState;
}

const SILENT = (state: CaptureAnnouncerState): CaptureAnnouncerResult => ({
  message: null,
  assertive: false,
  state,
});

/**
 * The spoken sentence for a state. Deliberately **not** reused from
 * `captureProgressState`'s `label`/`detail`: that copy is written for a fixed
 * 28 px truncating row, which is the wrong register for speech.
 */
function baseMessage(kind: CaptureProgressKind, detail: string): string {
  switch (kind) {
    case 'blocked':
      // Never "captions off" alone — the reason and the remedy are the whole
      // point, and they are the backend's words, not ours.
      return detail ? `Live captions are off. ${detail}` : 'Live captions are off.';
    case 'paused':
      return 'Recording paused. Audio capture is on hold.';
    case 'captioning':
      return 'Captions are coming through.';
    case 'silent':
      // Not an error. A quiet room is legitimate; this reports what capture sees.
      return 'No sound picked up yet.';
    case 'waiting':
      return 'Sound is coming through. Captions are still on the way.';
    case 'listening':
      return 'Waiting for the first captions.';
    case 'inactive':
      // "Stopped" is a fact. "Saved" would not be — persistence is a separate
      // step this module cannot observe.
      return 'Recording stopped.';
  }
}

/**
 * Lead-in derived from the previous *announced* kind, so a recovery is heard as
 * a recovery rather than as a bare new state.
 */
function prefixFor(kind: CaptureProgressKind, state: CaptureAnnouncerState): string {
  if (kind === 'inactive' || kind === 'paused') return '';
  // The line that did not exist before: capture is confirmed running, with no
  // claim about captions attached to it.
  if (!state.opened) return 'Recording started. ';
  if (state.announcedKind === 'blocked') return 'Live captions resumed. ';
  if (state.announcedKind === 'paused') return 'Recording resumed. ';
  return '';
}

/**
 * Decide what, if anything, to announce about live capture.
 *
 * Call on every render of the capture surface; it returns a message only at a
 * genuine transition, so calling it at 10 Hz costs nothing.
 *
 * Precedence: nothing changed → stopped → first line → refusal → the gap.
 */
export function nextCaptureAnnouncement(
  input: CaptureAnnouncerInput,
  state: CaptureAnnouncerState
): CaptureAnnouncerResult {
  const { kind, nowMs } = input;
  const detail = input.detail?.trim() ?? '';

  // Rule 1 — edge-triggered. `captureProgressState` is recomputed ~1 Hz; a
  // level-triggered region would re-announce the same state every second.
  if (kind === state.announcedKind) return SILENT(state);

  if (kind === 'inactive') {
    // Nothing was ever announced, so nothing ended — a fresh shell binding to an
    // idle session must not say "Recording stopped".
    if (!state.opened) return SILENT(state);
    // Exempt from the gap on purpose: `closeRecordingChrome()` hides the Pulse
    // window moments after stop, so a delayed line would never be spoken.
    return {
      message: baseMessage('inactive', ''),
      assertive: false,
      // A new session starts from zero.
      state: INITIAL_CAPTURE_ANNOUNCER_STATE,
    };
  }

  // Rules 2 and 3 — a floor between announcements that backs off once a session
  // has produced several. The first line of a session has nothing to collide
  // with, and a refusal interrupts by design; both still respect the backoff, so
  // flapping input cannot bypass the ceiling through the exemption.
  const gapMs =
    state.count >= CAPTURE_ANNOUNCE_BACKOFF_AFTER
      ? CAPTURE_ANNOUNCE_BACKOFF_GAP_MS
      : !state.opened || kind === 'blocked'
        ? 0
        : CAPTURE_ANNOUNCE_MIN_GAP_MS;

  if (state.lastAnnouncedAtMs >= 0 && nowMs - state.lastAnnouncedAtMs < gapMs) {
    // Deliberately does NOT advance `announcedKind`: the next evaluation
    // re-checks and emits whatever is current by then. Coalesce to the latest,
    // never queue the intermediates.
    return SILENT(state);
  }

  return {
    message: `${prefixFor(kind, state)}${baseMessage(kind, detail)}`,
    assertive: kind === 'blocked',
    state: {
      announcedKind: kind,
      lastAnnouncedAtMs: nowMs,
      count: state.count + 1,
      opened: true,
    },
  };
}
