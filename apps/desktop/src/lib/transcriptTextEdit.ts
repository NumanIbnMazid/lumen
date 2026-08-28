import { refreshTranscriptFull } from '../hooks/useTranscript.js';
import { invokeWithFeedback } from './invokeWithFeedback.js';

/**
 * Correct one transcript line's text (LUM-0251 / owner report: live editing
 * of transcript lines). Finalized meetings only — the backend rejects the
 * call outright while the target meeting is still recording, because the
 * live engine keeps rewriting a row's text as later audio arrives.
 *
 * Returns whether the edit was saved. On success this forces a full
 * transcript refetch: the incremental delta poll `useTranscript` normally
 * relies on watches `created_at` / `speaker_updated_at`, neither of which a
 * plain text rewrite touches, so without this the corrected line would stay
 * invisible until something else happened to move that cursor.
 */
export async function editTranscriptLineText(
  meetingId: string,
  startMs: number,
  endMs: number,
  text: string
): Promise<boolean> {
  const result = await invokeWithFeedback<void>('edit_transcript_line_text', {
    meetingId,
    startMs,
    endMs,
    text,
  });
  if (result.ok) refreshTranscriptFull(meetingId);
  return result.ok;
}
