import { invoke } from '@tauri-apps/api/core';
import { open } from '@tauri-apps/plugin-dialog';
import { useCallback, useEffect, useState } from 'react';
import { reportAppError } from '../lib/globalErrorHandlers.js';
import type { UserFacingError } from '../lib/userFacingError.js';
import { ErrorNotice } from './ErrorNotice.js';

export type BackupDestinationId = 'local' | 'cloud';
export interface BackupDestination {
  destination: string;
  enabled: boolean;
  automatic: boolean;
  includeAudio: boolean;
  includeTranscript: boolean;
  includeSummary: boolean;
  includeNotes: boolean;
  readableContentAcknowledged: boolean;
  maxBytes: number | null;
}
export interface PersonalBackupConfig {
  local: BackupDestination;
  cloud: BackupDestination;
}
export interface BackupDestinationStatus {
  id: BackupDestinationId;
  savedCount: number;
  failedCount: number;
  partialCount: number;
  lastSavedAt: number | null;
  lastSavedPath: string | null;
  lastError: string | null;
  paused: boolean;
  pauseReason: 'limit' | 'free-space' | 'unavailable' | 'measurement' | null;
  notice: string | null;
}
export interface PersonalBackupStatus {
  config: PersonalBackupConfig;
  running: boolean;
  destinations: BackupDestinationStatus[];
  savedCount: number;
  failedCount: number;
  lastSavedAt: number | null;
  lastSavedPath: string | null;
  lastError: string | null;
}
interface Usage {
  bytes: number;
  complete: boolean;
  error: string | null;
}
export interface BackupStorage {
  appData: Usage;
  recordings: Usage;
  destinations: {
    id: BackupDestinationId;
    usage: Usage;
    freeBytes: number | null;
    maxBytes: number | null;
  }[];
}
interface CleanupPreview {
  destinationId: BackupDestinationId;
  revisions: { path: string; bytes: number; title: string; token: string }[];
  complete: boolean;
  notice: string;
  deletionAvailable: boolean;
  token: string | null;
}
interface CleanupResult {
  removedCount: number;
  freedBytes: number;
  remainingCount: number;
  notice: string;
}
interface RestorePreview {
  title: string;
  createdAt: number;
  durationMs: number;
  segmentCount: number;
  noteCount: number;
  hasSummary: boolean;
  completionState: string | null;
  summaryNotice: string | null;
  audioStatus: 'included' | 'not_requested' | 'unavailable';
  token: string;
}
const GiB = 1024 ** 3;
const destinationIds: BackupDestinationId[] = ['local', 'cloud'];
const names = { local: 'Local backup', cloud: 'Cloud-client folder' };
const buttonClass =
  'rounded-lg border px-3 py-2 text-sm lumen-interactive-hover disabled:opacity-50 focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2';
const buttonStyle = {
  borderColor: 'var(--lumen-glass-border)',
  color: 'var(--lumen-text-primary)',
};
const secondary = { color: 'var(--lumen-text-secondary)' };
const pauseMessages = {
  limit: 'Backup paused at your size limit. Increase the limit or review older copies, then retry.',
  'free-space':
    'Backup paused because the destination has too little free space. Free space on that drive, then retry.',
  unavailable:
    'Backup paused because the folder is unavailable. Reconnect the drive or choose an available folder, then retry.',
  measurement:
    'Backup paused because storage could not be fully measured. Check folder access and refresh storage before retrying.',
};
function bytes(value: number) {
  if (value >= GiB) return `${(value / GiB).toFixed(1)} GiB`;
  if (value >= 1024 ** 2) return `${(value / 1024 ** 2).toFixed(1)} MiB`;
  if (value >= 1024) return `${(value / 1024).toFixed(1)} KiB`;
  return `${value} B`;
}
function measured(usage: Usage) {
  return usage.complete ? bytes(usage.bytes) : `Not fully measured (${bytes(usage.bytes)} counted)`;
}
function hasContent(config: BackupDestination) {
  return (
    config.includeTranscript || config.includeSummary || config.includeNotes || config.includeAudio
  );
}
function validLimit(config: BackupDestination) {
  return config.maxBytes === null || (Number.isSafeInteger(config.maxBytes) && config.maxBytes > 0);
}

/** A folder write never establishes delivery by a separate cloud client. */
export function PersonalBackupSettings({ onRestored }: { onRestored?: (id: string) => void }) {
  const [status, setStatus] = useState<PersonalBackupStatus | null>(null);
  const [draft, setDraft] = useState<PersonalBackupConfig | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<UserFacingError | null>(null);
  const [statusError, setStatusError] = useState<UserFacingError | null>(null);
  const [backupError, setBackupError] = useState<UserFacingError | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [preview, setPreview] = useState<RestorePreview | null>(null);
  const [restorePath, setRestorePath] = useState('');
  const [confirmed, setConfirmed] = useState(false);
  const [reload, setReload] = useState(0);
  const [storage, setStorage] = useState<BackupStorage | null>(null);
  const [storageError, setStorageError] = useState<UserFacingError | null>(null);
  const [storageLoading, setStorageLoading] = useState(false);
  const [storageReload, setStorageReload] = useState(0);
  const [cleanup, setCleanup] = useState<CleanupPreview | null>(null);
  const [cleanupSelected, setCleanupSelected] = useState<string[]>([]);
  const [cleanupConfirmed, setCleanupConfirmed] = useState(false);
  const [cloudDeletionAcknowledged, setCloudDeletionAcknowledged] = useState(false);
  const resetCleanup = useCallback(() => {
    setCleanup(null);
    setCleanupSelected([]);
    setCleanupConfirmed(false);
    setCloudDeletionAcknowledged(false);
  }, []);

  useEffect(() => {
    let active = true;
    if (reload > 0) setStatusError(null);
    const refresh = async (initial: boolean) => {
      try {
        const next = await invoke<PersonalBackupStatus>('get_personal_backup_status');
        if (!active) return;
        setStatus(next);
        setStatusError(null);
        setDraft((current) => current ?? next.config);
        if (initial) setError(null);
      } catch (reason) {
        if (active)
          setStatusError(reportAppError(reason, { command: 'get_personal_backup_status' }));
      }
    };
    void refresh(true);
    const timer = window.setInterval(() => void refresh(false), 10_000);
    return () => {
      active = false;
      window.clearInterval(timer);
    };
  }, [reload]);

  useEffect(() => {
    let active = true;
    if (storageReload > 0) resetCleanup();
    setStorageLoading(true);
    setStorageError(null);
    void invoke<BackupStorage>('get_personal_backup_storage')
      .then((value) => {
        if (active) setStorage(value);
      })
      .catch((reason) => {
        if (active) {
          setStorage(null);
          setStorageError(reportAppError(reason, { command: 'get_personal_backup_storage' }));
        }
      })
      .finally(() => {
        if (active) setStorageLoading(false);
      });
    return () => {
      active = false;
    };
  }, [storageReload, resetCleanup]);

  const backgroundFailure =
    status?.lastError || status?.destinations.find((item) => item.lastError)?.lastError;
  useEffect(() => {
    setBackupError(
      backgroundFailure
        ? reportAppError(backgroundFailure, { command: 'run_personal_backup' })
        : null
    );
  }, [backgroundFailure]);

  async function run(label: string, command: string, action: () => Promise<void>) {
    setBusy(label);
    setError(null);
    setNotice(null);
    try {
      await action();
    } catch (reason) {
      setError(reportAppError(reason, { command }));
    } finally {
      setBusy(null);
    }
  }
  const disabled = busy !== null;
  const editingDisabled = disabled || !!status?.running;
  const unsaved = JSON.stringify(draft) !== JSON.stringify(status?.config ?? null);
  const valid =
    draft &&
    destinationIds.every((id) => {
      const item = draft[id];
      return (
        validLimit(item) &&
        (!item.enabled ||
          (item.destination && item.readableContentAcknowledged && hasContent(item)))
      );
    });
  function update(id: BackupDestinationId, change: Partial<BackupDestination>) {
    setDraft((current) =>
      current ? { ...current, [id]: { ...current[id], ...change } } : current
    );
    resetCleanup();
  }

  return (
    <section className="space-y-5" aria-labelledby="personal-backup-heading">
      <header className="space-y-2">
        <h3
          id="personal-backup-heading"
          className="font-semibold"
          style={{ color: 'var(--lumen-text-primary)' }}
        >
          Personal backup
        </h3>
        <p className="text-sm" style={secondary}>
          Choose what to copy and where. Local backup and a cloud-client folder are independent and
          start off. Audio starts off too.
        </p>
        <p className="text-sm" style={secondary}>
          Copies are readable, not encrypted backups. Selected content can include speaker names.
          API keys, account tokens and voice signatures are excluded. Your database stays on this
          device.
        </p>
      </header>
      {error && <ErrorNotice error={error} />}
      {statusError && (
        <ErrorNotice
          error={statusError}
          title="Could not load backup settings"
          onRetry={() => setReload((n) => n + 1)}
          retryLabel="Retry loading backup settings"
        />
      )}
      {!status && !statusError && <output>Loading personal backup settings…</output>}
      {draft && status && (
        <>
          <div className="grid gap-4 xl:grid-cols-2">
            {destinationIds.map((id) => {
              const item = draft[id];
              const saved = status.config[id];
              const result = status.destinations.find((entry) => entry.id === id);
              const space = storage?.destinations.find((entry) => entry.id === id);
              const canRun =
                saved.enabled && saved.destination && saved.readableContentAcknowledged && !unsaved;
              return (
                <fieldset
                  key={id}
                  className="glass min-w-0 space-y-3 rounded-xl p-4"
                  aria-label={names[id]}
                >
                  <legend className="px-1 font-medium">{names[id]}</legend>
                  <p className="text-sm" style={secondary}>
                    {id === 'local'
                      ? 'A folder on this computer or an attached drive.'
                      : 'Choose a local folder managed by Google Drive, OneDrive, Dropbox or another sync app. That app must be installed and signed in separately.'}
                  </p>
                  {id === 'cloud' && (
                    <p className="text-xs" style={secondary}>
                      Direct cloud sign-in is not available here. Lumen cannot verify cloud
                      delivery, account access or remote free space.
                    </p>
                  )}
                  <label htmlFor={`backup-folder-${id}`} className="block text-sm font-medium">
                    Backup folder
                  </label>
                  <div className="flex flex-wrap gap-2">
                    <input
                      id={`backup-folder-${id}`}
                      className="glass-input min-w-0 flex-1 rounded-lg px-3 py-2 text-sm"
                      readOnly
                      value={item.destination}
                      placeholder="No folder selected"
                    />
                    <button
                      type="button"
                      className={buttonClass}
                      style={buttonStyle}
                      disabled={editingDisabled}
                      onClick={() =>
                        void run('Choosing folder', 'choose_backup_folder', async () => {
                          const path = await open({
                            directory: true,
                            multiple: false,
                            title: `Choose ${names[id].toLowerCase()} folder`,
                          });
                          if (typeof path === 'string')
                            update(id, {
                              destination: path,
                              enabled: false,
                              automatic: false,
                              readableContentAcknowledged: false,
                            });
                        })
                      }
                    >
                      Choose folder
                    </button>
                  </div>
                  <fieldset className="space-y-2" disabled={editingDisabled}>
                    <legend className="mb-2 text-sm font-medium">Content to include</legend>
                    <div className="flex flex-wrap gap-x-4 gap-y-2">
                      {(
                        [
                          ['includeTranscript', 'Transcript'],
                          ['includeSummary', 'Recap'],
                          ['includeNotes', 'Notes'],
                        ] as const
                      ).map(([key, label]) => (
                        <label key={key} className="flex items-center gap-2 text-sm">
                          <input
                            type="checkbox"
                            checked={item[key]}
                            onChange={(event) => update(id, { [key]: event.target.checked })}
                          />
                          {label}
                        </label>
                      ))}
                    </div>
                    <label className="flex items-start gap-2 text-sm">
                      <input
                        type="checkbox"
                        checked={item.includeAudio}
                        onChange={(event) => update(id, { includeAudio: event.target.checked })}
                      />
                      <span>Include audio</span>
                    </label>
                    <p className="text-xs" style={secondary}>
                      Audio creates large readable WAV files, up to 512 MiB per recording. Later
                      revisions can copy the audio again and use more disk space.
                      {id === 'cloud'
                        ? ' Your sync app may upload every copy and use cloud storage too.'
                        : ''}
                    </p>
                    {!hasContent(item) && (
                      <p role="alert" className="text-sm">
                        Select at least one kind of content before enabling backup.
                      </p>
                    )}
                  </fieldset>
                  <label className="flex items-start gap-2 text-sm">
                    <input
                      type="checkbox"
                      checked={item.readableContentAcknowledged}
                      disabled={editingDisabled}
                      onChange={(event) =>
                        update(id, {
                          readableContentAcknowledged: event.target.checked,
                          enabled: event.target.checked && item.enabled,
                          automatic: event.target.checked && item.automatic,
                        })
                      }
                    />
                    <span>
                      {id === 'cloud'
                        ? 'I allow selected readable content to be saved here and uploaded by my cloud sync app.'
                        : 'I allow selected readable content to be copied to this local folder.'}
                    </span>
                  </label>
                  <label className="flex items-center gap-2 text-sm font-medium">
                    <input
                      type="checkbox"
                      checked={item.enabled}
                      disabled={
                        editingDisabled ||
                        !item.destination ||
                        !item.readableContentAcknowledged ||
                        !hasContent(item)
                      }
                      onChange={(event) =>
                        update(id, {
                          enabled: event.target.checked,
                          automatic: event.target.checked && item.automatic,
                        })
                      }
                    />
                    Enable {id === 'local' ? 'local backup' : 'cloud-folder backup'}
                  </label>
                  <label className="flex items-center gap-2 text-sm">
                    <input
                      type="checkbox"
                      checked={item.automatic}
                      disabled={editingDisabled || !item.enabled}
                      onChange={(event) => update(id, { automatic: event.target.checked })}
                    />
                    Automatically back up completed recordings and edits
                  </label>
                  <div className="space-y-1">
                    <label htmlFor={`backup-limit-${id}`} className="block text-sm font-medium">
                      Backup size limit (GiB)
                    </label>
                    <input
                      id={`backup-limit-${id}`}
                      type="number"
                      min="0"
                      step="any"
                      className="glass-input w-full rounded-lg px-3 py-2 text-sm"
                      placeholder="No limit"
                      value={item.maxBytes === null ? '' : item.maxBytes / GiB}
                      disabled={editingDisabled}
                      onChange={(event) =>
                        update(id, {
                          maxBytes:
                            event.target.value === ''
                              ? null
                              : Math.round(Number(event.target.value) * GiB),
                        })
                      }
                    />
                    <p className="text-xs" style={secondary}>
                      Leave blank for no size cap. Backup pauses at the limit; it never deletes your
                      originals to make room.
                    </p>
                    {!validLimit(item) && (
                      <p role="alert" className="text-sm">
                        Enter a positive size limit, or leave it blank.
                      </p>
                    )}
                  </div>
                  {space && (
                    <div className="text-sm" style={secondary}>
                      <p>Backup files: {measured(space.usage)}</p>
                      <p>
                        Free on this drive:{' '}
                        {space.freeBytes === null ? 'Not measured' : bytes(space.freeBytes)}
                        {id === 'cloud' ? ' (local capacity, not cloud quota)' : ''}
                      </p>
                    </div>
                  )}
                  <div className="flex flex-wrap gap-2">
                    <button
                      type="button"
                      className={buttonClass}
                      style={buttonStyle}
                      disabled={disabled || status.running || !canRun}
                      onClick={() =>
                        void run('Saving selected content', 'run_personal_backup', async () => {
                          setStatus(
                            await invoke<PersonalBackupStatus>('run_personal_backup', {
                              destinationId: id,
                            })
                          );
                          setStorageReload((n) => n + 1);
                          resetCleanup();
                        })
                      }
                    >
                      {result &&
                      (result.failedCount > 0 || result.partialCount > 0 || result.paused)
                        ? 'Retry backup now'
                        : 'Back up now'}
                    </button>
                    <button
                      type="button"
                      className={buttonClass}
                      style={buttonStyle}
                      disabled={disabled || !saved.destination || unsaved}
                      onClick={() =>
                        void run('Opening folder', 'open_personal_backup_folder', async () => {
                          await invoke('open_personal_backup_folder', { destinationId: id });
                        })
                      }
                    >
                      Open folder
                    </button>
                    <button
                      type="button"
                      className={buttonClass}
                      style={buttonStyle}
                      disabled={disabled || status.running || !saved.destination || unsaved}
                      onClick={() =>
                        void run(
                          'Reviewing older copies',
                          'preview_personal_backup_cleanup',
                          async () => {
                            resetCleanup();
                            setCleanup(
                              await invoke<CleanupPreview>('preview_personal_backup_cleanup', {
                                destinationId: id,
                              })
                            );
                          }
                        )
                      }
                    >
                      Review older copies
                    </button>
                  </div>
                  <div className="space-y-1 text-sm" aria-live="polite" style={secondary}>
                    <p>
                      {!saved.enabled
                        ? 'Backup is off for this destination.'
                        : status.running
                          ? 'Backup is running. Wait for it to finish before changing settings.'
                          : `${result?.savedCount ?? 0} ${result?.savedCount === 1 ? 'recording has' : 'recordings have'} a saved local copy.`}
                    </p>
                    {result?.lastSavedAt != null && (
                      <p>Last local save: {new Date(result.lastSavedAt).toLocaleString()}</p>
                    )}
                    {!!result?.partialCount && (
                      <output className="block text-sm">
                        {result.partialCount}{' '}
                        {result.partialCount === 1 ? 'recording has' : 'recordings have'} saved text
                        but missing audio. Check the original audio and available space, then retry.
                        {result.partialCount === 1
                          ? ' This is a partial backup.'
                          : ' These are partial backups.'}
                      </output>
                    )}
                    {!!result?.failedCount && (
                      <p>
                        {result.failedCount}{' '}
                        {result.failedCount === 1 ? 'recording needs' : 'recordings need'} a retry.
                      </p>
                    )}
                    {result?.paused && (
                      <output className="block text-sm">
                        {result.pauseReason
                          ? pauseMessages[result.pauseReason]
                          : 'Backup paused. Check the folder and available space, then retry.'}
                      </output>
                    )}
                  </div>
                </fieldset>
              );
            })}
          </div>
          <div className="space-y-2 text-xs" style={secondary}>
            <p>
              New folders use recording dates and titles, for example:{' '}
              <span className="break-all">
                Lumen/Recordings/2026/11/2026-11-04 — Planning [short ID]/dated revision/
              </span>
              . Existing backup folders stay unchanged.
            </p>
            <p>
              Automatic backup checks bounded batches every minute. Back up now handles up to 25
              recordings per destination; run it again to continue a larger library. Old revisions
              remain until removed. Restored recordings are excluded from automatic backup.
            </p>
          </div>
          <button
            type="button"
            className={buttonClass}
            style={buttonStyle}
            disabled={editingDisabled || !unsaved || !valid}
            onClick={() =>
              void run('Saving settings', 'set_personal_backup_config', async () => {
                const next = await invoke<PersonalBackupStatus>('set_personal_backup_config', {
                  config: draft,
                });
                setStatus(next);
                setDraft(next.config);
                resetCleanup();
                setStorageReload((n) => n + 1);
                setNotice('Backup settings saved.');
              })
            }
          >
            Save backup settings
          </button>
          {backupError && <ErrorNotice error={backupError} />}
          {notice && <output className="block text-sm">{notice}</output>}
        </>
      )}
      <section
        className="space-y-3 border-t pt-4"
        style={{ borderColor: 'var(--lumen-glass-border)' }}
        aria-label="Storage usage"
      >
        <h4 className="text-sm font-medium">Storage usage</h4>
        <p className="text-xs" style={secondary}>
          Measured on this device. Application data and recording folders can overlap; these figures
          should not be added together. Cloud storage usage is not measured.
        </p>
        {storageLoading && <output>Measuring storage…</output>}
        {storageError && <ErrorNotice error={storageError} title="Could not measure storage" />}
        {storage && (
          <dl className="grid grid-cols-2 gap-2 text-sm">
            <dt>Application data</dt>
            <dd>{measured(storage.appData)}</dd>
            <dt>Recording files</dt>
            <dd>{measured(storage.recordings)}</dd>
          </dl>
        )}
        <button
          type="button"
          className={buttonClass}
          style={buttonStyle}
          disabled={storageLoading || disabled}
          onClick={() => setStorageReload((n) => n + 1)}
        >
          Refresh storage usage
        </button>
        <p className="text-xs" style={secondary}>
          To remove original recordings, use the library’s Trash controls. Backup limits do not
          erase recordings.
        </p>
      </section>
      {cleanup && (
        <section className="glass space-y-3 rounded-xl p-4" aria-label="Older backup copies">
          <h4 className="text-sm font-medium">Older copies · {names[cleanup.destinationId]}</h4>
          <p className="text-sm">
            {cleanup.revisions.length} superseded{' '}
            {cleanup.revisions.length === 1 ? 'copy' : 'copies'} found ·{' '}
            {bytes(cleanup.revisions.reduce((total, item) => total + item.bytes, 0))}
          </p>
          {!cleanup.complete && (
            <output className="block text-sm">
              This scan is incomplete. Refresh the review before removing any copies.
            </output>
          )}
          <p className="text-sm" style={secondary}>
            Only verified older backups created by this installation can be removed here. The newest
            copy of each included content type and your original recordings are kept. This review
            expires after 10 minutes.
          </p>
          {!cleanup.deletionAvailable && (
            <p className="text-sm" style={secondary}>
              Removal is unavailable for this review. Nothing has been deleted. Unrecognized or
              older-format backups are not eligible. On Windows, cleanup is read-only; Lumen does
              not remove backup copies.
            </p>
          )}
          {cleanup.revisions.length > 0 && (
            <ul className="max-h-64 space-y-3 overflow-auto text-xs">
              {cleanup.revisions.map((item) => (
                <li key={item.token}>
                  <label className="flex items-start gap-2">
                    <input
                      type="checkbox"
                      disabled={disabled || !cleanup.complete || !cleanup.deletionAvailable}
                      checked={cleanupSelected.includes(item.token)}
                      onChange={(event) => {
                        setCleanupSelected((current) =>
                          event.target.checked
                            ? [...current, item.token]
                            : current.filter((token) => token !== item.token)
                        );
                        setCleanupConfirmed(false);
                        setCloudDeletionAcknowledged(false);
                      }}
                    />
                    <span className="min-w-0 break-all">
                      <span className="font-medium">{item.title}</span> · {bytes(item.bytes)}
                      <br />
                      {item.path}
                    </span>
                  </label>
                </li>
              ))}
            </ul>
          )}
          {cleanup.deletionAvailable && cleanup.complete && cleanup.token && (
            <>
              <p className="text-sm">
                {cleanupSelected.length} {cleanupSelected.length === 1 ? 'copy' : 'copies'} selected{' '}
                ·{' '}
                {bytes(
                  cleanup.revisions
                    .filter((item) => cleanupSelected.includes(item.token))
                    .reduce((total, item) => total + item.bytes, 0)
                )}{' '}
                logical file bytes
              </p>
              <label className="flex items-start gap-2 text-sm">
                <input
                  type="checkbox"
                  checked={cleanupConfirmed}
                  disabled={disabled || cleanupSelected.length === 0}
                  onChange={(event) => setCleanupConfirmed(event.target.checked)}
                />
                <span>
                  Permanently remove only the selected older backup copies. This cannot be undone in
                  Lumen.
                </span>
              </label>
              {cleanup.destinationId === 'cloud' && (
                <label className="flex items-start gap-2 text-sm">
                  <input
                    type="checkbox"
                    checked={cloudDeletionAcknowledged}
                    disabled={disabled || cleanupSelected.length === 0}
                    onChange={(event) => setCloudDeletionAcknowledged(event.target.checked)}
                  />
                  <span>
                    I understand my cloud sync app may also delete these copies from the cloud and
                    other devices.
                  </span>
                </label>
              )}
              <button
                type="button"
                className={`${buttonClass} lumen-btn-danger`}
                disabled={
                  disabled ||
                  !!status?.running ||
                  unsaved ||
                  cleanupSelected.length === 0 ||
                  !cleanupConfirmed ||
                  (cleanup.destinationId === 'cloud' && !cloudDeletionAcknowledged)
                }
                onClick={() =>
                  void run(
                    'Removing selected older copies',
                    'cleanup_personal_backups',
                    async () => {
                      try {
                        const result = await invoke<CleanupResult>('cleanup_personal_backups', {
                          destinationId: cleanup.destinationId,
                          token: cleanup.token,
                          revisionTokens: cleanupSelected,
                          confirmed: cleanupConfirmed,
                          cloudDeletionAcknowledged,
                        });
                        setNotice(
                          `Removed ${result.removedCount} older backup ${result.removedCount === 1 ? 'copy' : 'copies'}; ${bytes(result.freedBytes)} logical file bytes removed.${result.remainingCount > 0 ? ` ${result.remainingCount} selected ${result.remainingCount === 1 ? 'copy could' : 'copies could'} not be fully removed. Open folder and inspect any Cleanup pending folders. These leftovers may need manual attention; another cleanup review will not finish them.` : ''} Actual free disk space and cloud storage may update separately.`
                        );
                        setStorageReload((n) => n + 1);
                      } finally {
                        resetCleanup();
                      }
                    }
                  )
                }
              >
                Remove selected older copies
              </button>
            </>
          )}
          <button
            type="button"
            className={buttonClass}
            style={buttonStyle}
            disabled={disabled}
            onClick={resetCleanup}
          >
            Cancel review
          </button>
        </section>
      )}
      <div className="space-y-3 border-t pt-4" style={{ borderColor: 'var(--lumen-glass-border)' }}>
        <h4 className="text-sm font-medium">Restore a recording</h4>
        <p className="text-sm" style={{ color: 'var(--lumen-text-secondary)' }}>
          Choose a completed revision folder containing manifest.json. Restore adds a new recording;
          it does not replace existing recordings or merge voice libraries. Download the whole
          folder first. If you use managed cloud sync, its existing settings may later include
          restored recordings, including after signing in.
        </p>
        <button
          type="button"
          className={buttonClass}
          style={buttonStyle}
          disabled={disabled}
          onClick={() =>
            void run('Checking backup', 'preview_personal_backup', async () => {
              const path = await open({
                directory: true,
                multiple: false,
                title: 'Choose a completed backup revision',
              });
              if (typeof path !== 'string') return;
              setPreview(null);
              setConfirmed(false);
              const next = await invoke<RestorePreview>('preview_personal_backup', { path });
              setRestorePath(path);
              setPreview(next);
            })
          }
        >
          Choose backup to restore
        </button>
        {preview && (
          <div className="glass space-y-3 rounded-xl p-4">
            <p className="font-medium">{preview.title}</p>
            {preview.completionState === 'incomplete' && (
              <p role="alert" className="text-sm">
                Capture incomplete: some meeting content may be missing.
              </p>
            )}
            {preview.summaryNotice && (
              <p className="text-sm">Summary notice: {preview.summaryNotice}</p>
            )}
            <p className="text-sm">
              {preview.segmentCount} transcript segments · {preview.noteCount} notes ·{' '}
              {preview.hasSummary ? 'Summary included' : 'No summary'}
            </p>
            <p className="text-sm">
              {preview.audioStatus === 'included'
                ? 'Audio will be encrypted on this device after restore.'
                : 'Audio was not included. Playback will be unavailable.'}
            </p>
            <label className="flex items-start gap-2 text-sm">
              <input
                type="checkbox"
                checked={confirmed}
                disabled={disabled}
                onChange={(e) => setConfirmed(e.target.checked)}
              />
              <span>Restore this backup as a new local recording.</span>
            </label>
            <button
              type="button"
              className={buttonClass}
              style={buttonStyle}
              disabled={disabled || !confirmed}
              onClick={() =>
                void run('Restoring recording', 'restore_personal_backup', async () => {
                  const id = await invoke<string>('restore_personal_backup', {
                    path: restorePath,
                    token: preview.token,
                    confirmed: true,
                  });
                  setPreview(null);
                  setConfirmed(false);
                  setNotice('Recording restored as a new local copy.');
                  onRestored?.(id);
                })
              }
            >
              Restore as a new recording
            </button>
          </div>
        )}
      </div>
    </section>
  );
}
