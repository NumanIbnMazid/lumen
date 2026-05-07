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
