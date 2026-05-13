/** Mirrors Rust `sync::SyncQueueSnapshot` (camelCase). */
export interface SyncQueueSnapshot {
  totalRows: number;
  pendingPush: number;
  inFlight: number;
  pendingDelete: number;
  clean: number;
  /** Distinct `last_error` samples from `pending_push` rows (Turso upsert failures). */
  pendingPushErrorSamples: string[];
}

/** Mirrors Rust `sync::SyncQueuePeekRow` (camelCase). */
export interface SyncQueuePeekRow {
  tableName: string;
  rowId: string;
  state: string;
}

/** Mirrors Rust `ipc::diagnostics::CloudSyncDiagnostics` (camelCase). */
export interface CloudSyncDiagnostics {
  urlConfigured: boolean;
  /** True when Turso can obtain a bearer (env token, valid Supabase JWT, or stored refresh). */
  authTokenConfigured: boolean;
  /** True when the resolved sync user id is non-empty (Supabase session or `LUMEN_CLOUD_SYNC_USER_ID`). */
  actorUserIdConfigured: boolean;
  supabaseUrlConfigured: boolean;
  supabaseSignedIn: boolean;
  lastRemotePingSucceeded: boolean | null;
  /** User-safe Turso ping failure or missing-bearer hint (no secrets). */
  lastTursoPingDiagnostic: string | null;
  /** True while a full sync tick (remote ping, push, pull) is running. */
  syncTickActive: boolean;
  /** Wall-clock Unix ms when the last sync tick finished, if any tick has completed. */
  lastSyncTickCompletedAtUnixMs: number | null;
  /** How long the last tick took (ms), when known. */
  lastSyncTickDurationMs: number | null;
  /** Resolved max push batches per sync tick (env `LUMEN_CLOUD_SYNC_MAX_PUSH_ROUNDS`, default 40). */
  maxPushRoundsPerTick: number;
}

/** Mirrors Rust `sync::supabase_auth::SupabaseAuthStatus` (camelCase). */
export interface SupabaseAuthStatus {
  signedIn: boolean;
  userId: string | null;
  userEmail: string | null;
  supabaseUrlConfigured: boolean;
}

/** Mirrors Rust `ipc::diagnostics::DiagnosticInfo` (camelCase). */
export interface DiagnosticInfo {
  appVersion: string;
  platform: string;
  arch: string;
  bundleIdentifier: string;
  logDirectory: string | null;
  primaryLogFileHint: string | null;
  /** Last OAuth loopback failure detail for support (no secrets). */
  lastAuthDiagnostic: string | null;
  /** Future large-payload storage; `none` until wired. */
  blobStorageBackend: string;
  syncQueue: SyncQueueSnapshot;
  cloudSync: CloudSyncDiagnostics;
}
