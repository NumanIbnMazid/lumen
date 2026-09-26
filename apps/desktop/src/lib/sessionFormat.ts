//! Pure display formatters for session lists (duration + relative date). Kept
//! free of Tauri/React imports so they are unit-testable and reusable; re-exported
//! from `hooks/useSessions` for the pages that already import them there.

/** `mm:ss` under an hour, `Hh Mm` at or above one hour; `—` for empty/zero/NaN. */
export function formatDuration(ms: number | null | undefined): string {
  if (!ms) return '—';
  const totalSecs = Math.floor(ms / 1000);
  const mins = Math.floor(totalSecs / 60);
  const secs = totalSecs % 60;
  if (mins >= 60) {
    const hrs = Math.floor(mins / 60);
    return `${hrs}h ${mins % 60}m`;
  }
  return `${mins}:${secs.toString().padStart(2, '0')}`;
}

/** Local midnight for a timestamp — the boundary "Today"/"Yesterday" turn on. */
function startOfLocalDay(ms: number): number {
  const d = new Date(ms);
  return new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
}

/**
 * "Today HH:MM" / "Yesterday HH:MM" / "Mon D" relative to `nowMs`.
 *
 * The day difference is measured between LOCAL CALENDAR days, not as a rolling
 * 24-hour window: a session at 23:50 viewed at 00:10 the next day is one calendar
 * day earlier ("Yesterday"), even though only 20 minutes elapsed. `Math.round`
 * over start-of-day timestamps keeps this correct across DST (a 23h/25h local day
 * still rounds to a one-day difference). `nowMs` is injectable for tests.
 */
export function formatSessionDate(ms: number, nowMs: number = Date.now()): string {
  const d = new Date(ms);
  const diffDays = Math.round((startOfLocalDay(nowMs) - startOfLocalDay(ms)) / 86_400_000);
  if (diffDays === 0)
    return `Today ${d.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}`;
  if (diffDays === 1)
    return `Yesterday ${d.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}`;
  // Include the year once the session is from a different calendar year than "now",
  // so a meeting library spanning years doesn't render an ambiguous bare "Oct 9"
  // (indistinguishable from this year's Oct 9). Same-year dates stay compact.
  const sameYear = d.getFullYear() === new Date(nowMs).getFullYear();
  return d.toLocaleDateString(
    [],
    sameYear
      ? { month: 'short', day: 'numeric' }
      : { month: 'short', day: 'numeric', year: 'numeric' }
  );
}

/** Exact recording/playback position; zero is real, unknown values are not. */
export function formatRecordingClock(ms: number | null | undefined): string {
  if (ms == null || !Number.isFinite(ms) || ms < 0) return '—';
  const seconds = Math.floor(ms / 1000);
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor((seconds % 3600) / 60)
    .toString()
    .padStart(2, '0');
  const tail = (seconds % 60).toString().padStart(2, '0');
  return hours > 0 ? `${hours}:${minutes}:${tail}` : `${minutes}:${tail}`;
}
