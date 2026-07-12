/** Row shown in sync conflict resolution UI (mirrors IPC list payloads). */
export type SyncConflictRow = {
  id: number;
  /** NULL for non-transcript conflicts (e.g. voice_profile), keyed by (tableName, rowKey). */
  meetingId: string | null;
  tableName: string;
  localVersion: number;
  remoteVersion: number;
  observedAt: number;
  meetingTitle?: string | null;
  /** The conflicting row's key within tableName (LUM-0084). */
  rowKey?: string;
  /** Friendly label for a non-meeting entity (e.g. the voice profile's name). */
  entityTitle?: string | null;
};

/** Human table name for a conflict (e.g. transcript_document → "Transcript"). */
export function humanConflictTable(tableName: string): string {
  if (tableName === 'transcript_document') return 'Transcript';
  if (tableName === 'voice_profile') return 'Voice profile';
  return tableName.replace(/_/g, ' ');
}

/**
 * A stable grouping/display key for a conflict row. Transcript conflicts group by
 * meeting; non-meeting conflicts (voice_profile) group by (tableName, rowKey) so a
 * NULL meetingId never collapses distinct entities into one bucket (LUM-0085).
 */
export function conflictGroupKey(row: SyncConflictRow): string {
  return row.meetingId ?? `${row.tableName}:${row.rowKey ?? row.id}`;
}

/** Human label for a conflict row — meeting title, or the entity/table for non-meeting rows. */
export function conflictRowLabel(
  row: SyncConflictRow,
  fallbackMeetingTitle: (id: string) => string
): string {
  if (row.meetingId) return row.meetingTitle?.trim() || fallbackMeetingTitle(row.meetingId);
  const entity = row.entityTitle?.trim();
  return entity
    ? `${humanConflictTable(row.tableName)}: ${entity}`
    : humanConflictTable(row.tableName);
}
