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

/**
 * Whether rebinding the preloaded Pulse shell to `nextMeetingId` should return
 * the Details/Captions disclosures to their documented collapsed defaults
 * (LUM-0134).
 *
 * The Pulse webview is built once and only ever hidden, so React state survives
 * every stop/start cycle. Without this reset the disclosure state is scoped to
 * the app launch rather than the recording, which is why one native run opened
 * with the transcript panel expanded and the next two opened collapsed. Only a
 * genuinely different session resets: re-emitting the same id must not collapse
 * a panel the user just opened.
 */
export function shouldResetPulseDisclosure(
  previousMeetingId: string | null,
  nextMeetingId: string | null
): boolean {
  return nextMeetingId !== null && nextMeetingId !== previousMeetingId;
}
