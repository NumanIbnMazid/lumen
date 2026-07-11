// Data-retention policy (LUM-0041). Single source of truth for the retention
// windows documented in docs/legal/data-retention-and-dsar.md — codified so the
// doc and the code cannot drift. Read-only reporting (`GET /admin/retention-status`)
// consumes this today; the future retention-enforcement jobs will consume the
// same windows. Windows are recommendations pending owner confirmation.

export interface RetentionCategory {
  key: string;
  /** Human label for the operator surface. */
  label: string;
  /** Retention window in days; rows older than this are past-retention. */
  retentionDays: number;
}

export const RETENTION_POLICY: readonly RetentionCategory[] = [
  { key: 'usage_event', label: 'Usage events', retentionDays: 730 },
  { key: 'audit_log', label: 'Audit log', retentionDays: 730 },
  { key: 'api_call_log', label: 'API call log', retentionDays: 90 },
];

const DAY_MS = 86_400_000;

/**
 * The cutoff timestamp (epoch ms): rows created strictly before this are past
 * their retention window as of `nowMs`.
 */
export function retentionCutoffMs(retentionDays: number, nowMs: number): number {
  return nowMs - retentionDays * DAY_MS;
}

/** Whether a row created at `createdAtMs` is past retention as of `nowMs`. */
export function isExpired(retentionDays: number, createdAtMs: number, nowMs: number): boolean {
  return createdAtMs < retentionCutoffMs(retentionDays, nowMs);
}
