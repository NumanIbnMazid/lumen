/** Row shown in sync conflict resolution UI (mirrors IPC list payloads). */
export type SyncConflictRow = {
  id: number;
  meetingId: string;
  tableName: string;
  localVersion: number;
  remoteVersion: number;
  observedAt: number;
  meetingTitle?: string | null;
};
