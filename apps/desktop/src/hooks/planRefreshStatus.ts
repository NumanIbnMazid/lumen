/** Minimum time the manual refresh UI stays in the “working” state (ms). */
export const PLAN_REFRESH_MIN_MS = 900;

/** How long success / error banners stay visible after a manual refresh (ms). */
export const PLAN_REFRESH_FEEDBACK_MS = 3200;

export type PlanRefreshPhase = 'idle' | 'running' | 'success' | 'error';

export interface PlanRefreshStatus {
  phase: PlanRefreshPhase;
  message: string | null;
  /** Wall-clock ms when the last manual refresh finished (success or error). */
  finishedAt: number | null;
}

export const PLAN_REFRESH_IDLE: PlanRefreshStatus = {
  phase: 'idle',
  message: null,
  finishedAt: null,
};

export async function withMinDuration(minMs: number, work: () => Promise<void>): Promise<void> {
  const started = Date.now();
  await work();
  const remaining = minMs - (Date.now() - started);
  if (remaining > 0) {
    await new Promise<void>((resolve) => {
      window.setTimeout(resolve, remaining);
    });
  }
}

export function formatPlanRefreshTime(ms: number): string {
  return new Intl.DateTimeFormat(undefined, {
    hour: 'numeric',
    minute: '2-digit',
  }).format(new Date(ms));
}

/** Tauri invoke rejects with a plain string; surface that instead of a generic fallback. */
export function invokeErrorMessage(
  error: unknown,
  fallback = 'Could not refresh your plan. Check your connection and try again.'
): string {
  if (error instanceof Error && error.message.trim()) return error.message.trim();
  if (typeof error === 'string' && error.trim()) return error.trim();
  return fallback;
}
