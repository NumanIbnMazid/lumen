/** Label when `meeting.title` is unset; matches Rust `session_placeholder_title` / `insert_meeting`. */
export function fallbackMeetingTitle(meetingId: string): string {
  const hex = meetingId.replace(/-/g, '').slice(0, 8);
  if (hex.length > 0) return `Session-${hex}`;
  const fallback = meetingId.slice(0, 8);
  return fallback ? `Session-${fallback}` : 'Session';
}
