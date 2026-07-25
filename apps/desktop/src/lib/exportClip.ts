import { save } from '@tauri-apps/plugin-dialog';
import { safeTitleSlug } from '../components/ExportMenu.js';
import { invokeWithFeedback } from './invokeWithFeedback.js';

/**
 * Clip export flow (LUM-0120, clips C1): save dialog → `export_clip` command.
 * Placement-agnostic — any transcript/highlight surface calls this with a
 * cited range; the backend pads ±2 s and audits via `export_log`.
 * Returns the written path, or null when the user cancels the dialog.
 */
export async function exportClipForRange(
  meetingId: string,
  sessionTitle: string,
  startMs: number,
  endMs: number
): Promise<string | null> {
  const slug = safeTitleSlug(sessionTitle);
  const startS = Math.max(0, Math.floor(startMs / 1000));
  const mm = String(Math.floor(startS / 60)).padStart(2, '0');
  const ss = String(startS % 60).padStart(2, '0');
  const outputPath = await save({
    defaultPath: `${slug}-clip-${mm}m${ss}s.wav`,
    filters: [{ name: 'WAV audio', extensions: ['wav'] }],
  });
  if (!outputPath) return null;
  const result = await invokeWithFeedback('export_clip', { meetingId, startMs, endMs, outputPath });
  return result.ok ? outputPath : null;
}

/**
 * Full-recording export flow: save dialog → `export_audio` command. The
 * backend decrypts the whole recording, writes it to the chosen path, and
 * audits via `export_log` (`kind = 'audio'`).
 * Returns the written path, or null when the user cancels the dialog.
 */
export async function exportFullAudio(
  meetingId: string,
  sessionTitle: string
): Promise<string | null> {
  const slug = safeTitleSlug(sessionTitle);
  const outputPath = await save({
    defaultPath: `${slug}-audio.wav`,
    filters: [{ name: 'WAV audio', extensions: ['wav'] }],
  });
  if (!outputPath) return null;
  const result = await invokeWithFeedback('export_audio', { meetingId, outputPath });
  return result.ok ? outputPath : null;
}
