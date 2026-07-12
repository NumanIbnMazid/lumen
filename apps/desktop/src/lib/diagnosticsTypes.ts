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
  /** Resolved max push batches per sync tick (env `LUMEN_CLOUD_SYNC_MAX_PUSH_ROUNDS`, default 10). */
  maxPushRoundsPerTick: number;
}

/** Mirrors Rust `sync::SyncUserStatus`. */
export type SyncUserStatus =
  | 'disabled'
  | 'signed_out'
  | 'offline'
  | 'syncing'
  | 'pending'
  | 'synced'
  | 'conflict'
  | 'unavailable';

export type AuthHealth = 'signed_in' | 'refresh_failing' | 'signed_out' | 'disabled';
export type RemoteHealth = 'reachable' | 'ping_failed' | 'disabled';
export type QueueHealth = 'clean' | 'pending' | 'conflict' | 'error_reading_queue';

export interface RecentPushFailure {
  tableName: string;
  rowId: string;
  displayTitle: string | null;
  lastErrorClipped: string;
  attempts: number;
  firstFailedAtUnixMs: number;
}

/** Mirrors Rust `sync::UnresolvedSyncConflictRow` (camelCase). */
export interface UnresolvedSyncConflictRow {
  id: number;
  /** NULL for non-transcript conflicts (e.g. voice_profile) — keyed by (tableName, rowKey). */
  meetingId: string | null;
  meetingTitle: string | null;
  tableName: string;
  /** The conflicting row's key within tableName (LUM-0084). */
  rowKey: string;
  /** Friendly label for a non-meeting entity (e.g. the voice profile's name). */
  entityTitle: string | null;
  localVersion: number;
  remoteVersion: number;
  observedAt: number;
}

/**
 * High-level sync state for the UI. Mirrors Rust `sync::SyncStatusSummary` (camelCase).
 */
export interface SyncStatusSummary {
  status: SyncUserStatus;
  authHealth: AuthHealth;
  remoteHealth: RemoteHealth;
  queueHealth: QueueHealth;
  pendingChanges: number;
  lastSyncedAtUnixMs: number | null;
  lastPushedAtUnixMs: number | null;
  lastPulledAtUnixMs: number | null;
  signedIn: boolean;
  userEmail: string | null;
  message: string | null;
  recentPushError: string | null;
  recentPushFailures: RecentPushFailure[];
  conflictCount: number;
  cloudSyncPaused: boolean;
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
  lastAuthDiagnostic: string | null;
  blobStorageBackend: string;
  syncQueue: SyncQueueSnapshot;
  cloudSync: CloudSyncDiagnostics;
  speakerEngine: SpeakerEngineDiagnostics;
}

/** Speaker-engine config + on-disk model presence (LUM-0022). */
export interface SpeakerEngineDiagnostics {
  embeddingModelTag: string;
  embeddingModelPresent: boolean;
  embeddingModelPath: string | null;
  segmentationModelPresent: boolean;
  compiledMatchThreshold: number;
  compiledMaxDistinctThreshold: number;
}
