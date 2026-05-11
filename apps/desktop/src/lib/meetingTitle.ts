/**
 * Label when `meeting.title` is unset in the UI (legacy rows). New sessions get a dated title from
 * Rust at insert time; this stays UUID-based so we can still show something without the DB title.
 */
export function fallbackMeetingTitle(meetingId: string): string {
  const hex = meetingId.replace(/-/g, '').slice(0, 8);
  if (hex.length > 0) return `Session-${hex}`;
  const fallback = meetingId.slice(0, 8);
  return fallback ? `Session-${fallback}` : 'Session';
}
