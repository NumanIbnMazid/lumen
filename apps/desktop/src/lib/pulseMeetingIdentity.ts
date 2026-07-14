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
