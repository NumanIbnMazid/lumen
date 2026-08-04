/**
 * Resolve the session that the preloaded Pulse window should render.
 *
 * The explicit event id is a fast startup hint, but it survives while the
 * hidden webview is reused. Once the recording singleton reports an active
 * meeting, that value is authoritative; preferring a stale event id made a
 * new session inherit the previous session's sticky Speaker N numbering.
 */
export function resolvePulseMeetingId(
  recordingMeetingId: string | null,
  eventMeetingId: string | null
): string | null {
  return recordingMeetingId ?? eventMeetingId;
}

/** Which of Pulse's two disclosures are open. */
export interface PulseDisclosure {
  /** Full header / waveform / capture summary, rather than the compact transport HUD. */
  showRecordingChrome: boolean;
  /** The live transcript panel. */
  showTranscript: boolean;
}

/**
 * The disclosure state a Pulse session starts in.
 *
 * Typed `Readonly<PulseDisclosure>` rather than `as const` on purpose: `as const`
 * gives the fields the literal types `false` and `true`, `useState` infers those
 * literals, and both toggle buttons then fail to compile because they try to set
 * the other value.
 *
 * Captions ship **expanded** (LUM-0196): the window exists to show a meeting
 * being transcribed, and opening it onto an empty shell put its whole purpose
 * behind a toggle the reader had to find. Details stays collapsed — it is
 * settings and provenance, not the thing being read.
 *
 * This is one constant rather than two literals because the shell is built once
 * and only hidden, so the initial state and the rebind reset are two separate
 * code paths that must agree. When they did not, one native run opened with the
 * transcript panel expanded and the next two opened collapsed (LUM-0134). The
 * constant is what makes that impossible rather than merely unlikely.
 */
export const PULSE_DEFAULT_DISCLOSURE: Readonly<PulseDisclosure> = {
  showRecordingChrome: false,
  showTranscript: true,
};

/**
 * Whether rebinding the preloaded Pulse shell to `nextMeetingId` should return
 * the Details/Captions disclosures to `PULSE_DEFAULT_DISCLOSURE` (LUM-0134).
 *
 * The Pulse webview is built once and only ever hidden, so React state survives
 * every stop/start cycle. Without this reset the disclosure state is scoped to
 * the app launch rather than the recording, which is why one native run opened
 * with the transcript panel expanded and the next two opened collapsed. Only a
 * genuinely different session resets: re-emitting the same id must not undo a
 * disclosure the user just changed.
 */
export function shouldResetPulseDisclosure(
  previousMeetingId: string | null,
  nextMeetingId: string | null
): boolean {
  return nextMeetingId !== null && nextMeetingId !== previousMeetingId;
}
