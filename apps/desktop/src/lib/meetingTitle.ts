/** Label when `meeting.title` is unset; matches Rust `insert_meeting` default for new recordings. */
export function fallbackMeetingTitle(meetingId: string): string {
  return `Session-${meetingId}`;
}
