/** Mirrors Rust `ipc::diagnostics::DiagnosticInfo` (camelCase). */
export interface SyncQueueSnapshot {
  totalRows: number;
  pendingPush: number;
  inFlight: number;
  pendingDelete: number;
  clean: number;
}

/** Mirrors Rust `sync::SyncQueuePeekRow` (camelCase). */
export interface SyncQueuePeekRow {
  tableName: string;
  rowId: string;
  state: string;
}

/** Mirrors Rust `ipc::diagnostics::DiagnosticInfo` (camelCase). */
export interface DiagnosticInfo {
  appVersion: string;
  platform: string;
  arch: string;
  bundleIdentifier: string;
  logDirectory: string | null;
  primaryLogFileHint: string | null;
  syncQueue: SyncQueueSnapshot;
}
