/**
 * Persists summary/diarization "in progress" so the UI stays accurate when the Summary
 * tab unmounts, the session page unmounts, or Tauri events are missed while navigating.
 */

export type StoredPipelinePhase = 'diarizing' | 'summarizing';

export type PipelineStoredState = {
  phase: StoredPipelinePhase;
  /** ms since Unix epoch — compare to `SummaryPayload.createdAt` */
  startedAt: number;
};

const MAX_AGE_MS = 30 * 60 * 1000;
const key = (meetingId: string) => `lumen:meeting-summary-pipeline:${meetingId}`;
const CREATED_AT_SKEW_MS = 60_000;

function parse(raw: string | null): PipelineStoredState | null {
  if (!raw) return null;
  try {
    const o = JSON.parse(raw) as { phase?: unknown; startedAt?: unknown };
    const phase = o.phase === 'diarizing' || o.phase === 'summarizing' ? o.phase : undefined;
    const startedAt = typeof o.startedAt === 'number' ? o.startedAt : Number.NaN;
    if (!phase || !Number.isFinite(startedAt)) return null;
    if (Date.now() - startedAt > MAX_AGE_MS) return null;
    return { phase, startedAt };
  } catch {
    return null;
  }
}

export function readPipelineState(meetingId: string): PipelineStoredState | null {
  const st = parse(sessionStorage.getItem(key(meetingId)));
  if (!st) {
    try {
      sessionStorage.removeItem(key(meetingId));
    } catch {
      /* ignore */
    }
    return null;
  }
  return st;
}

export function writePipelineState(
  meetingId: string,
  phase: StoredPipelinePhase,
  startedAt: number
): void {
  try {
    sessionStorage.setItem(key(meetingId), JSON.stringify({ phase, startedAt }));
  } catch {
    /* quota / privacy mode */
  }
}

export function clearPipelineState(meetingId: string): void {
  try {
    sessionStorage.removeItem(key(meetingId));
  } catch {
    /* ignore */
  }
}

/**
 * Summary row arrived after pipeline started → generation finished while user was elsewhere.
 */
export function shouldClearPipelineForSummary(
  st: PipelineStoredState,
  summaryCreatedAt: number
): boolean {
  return summaryCreatedAt >= st.startedAt - CREATED_AT_SKEW_MS;
}

/**
 * UI reconciliation helper for a fetched summary row while a pipeline banner is active.
 *
 * `generationBaselineCreatedAt` is `null` for the first ever recap in a session
 * (no prior row existed when generation started). In that case ANY fetched row
 * for the meeting whose `createdAt` falls in the active pipeline window is the
 * newly completed recap and must clear the banner. Previously the first-ever
 * path stayed false forever, so a missed
 * `summary-complete` event could leave "Generating…" visible even while the
 * recap content had rendered, until the 185s recovery timeout.
 */
export function shouldClearPipelineForFetchedSummary(
  st: PipelineStoredState | null,
  summaryCreatedAt: number | null | undefined,
  generationBaselineCreatedAt: number | null
): boolean {
  if (!st || typeof summaryCreatedAt !== 'number' || !Number.isFinite(summaryCreatedAt)) {
    return false;
  }
  if (generationBaselineCreatedAt == null)
    return shouldClearPipelineForSummary(st, summaryCreatedAt);
  return (
    summaryCreatedAt > generationBaselineCreatedAt &&
    shouldClearPipelineForSummary(st, summaryCreatedAt)
  );
}
