import { invoke } from '@tauri-apps/api/core';
import { open } from '@tauri-apps/plugin-dialog';
import { useEffect, useState } from 'react';
import { reportAppError } from '../lib/globalErrorHandlers.js';
import type { UserFacingError } from '../lib/userFacingError.js';
import { ErrorNotice } from './ErrorNotice.js';

export interface PersonalBackupConfig {
  destination: string;
  automatic: boolean;
  includeAudio: boolean;
  readableContentAcknowledged: boolean;
}
export interface PersonalBackupStatus {
  config: PersonalBackupConfig;
  running: boolean;
  savedCount: number;
  failedCount: number;
  lastSavedAt: number | null;
  lastSavedPath: string | null;
  lastError: string | null;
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
const buttonClass =
  'rounded-lg border px-3 py-2 text-sm lumen-interactive-hover disabled:opacity-50 focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2';
const buttonStyle = {
  borderColor: 'var(--lumen-glass-border)',
  color: 'var(--lumen-text-primary)',
};

/** Local portable backups; the selected folder's storage client owns remote upload. */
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

  useEffect(() => {
    let active = true;
    if (reload > 0) setStatusError(null);
    const refresh = async (initial: boolean) => {
      try {
        const next = await invoke<PersonalBackupStatus>('get_personal_backup_status');
        if (!active) return;
        setStatus(next);
        setStatusError(null);
        if (initial) {
          setDraft(next.config);
          setError(null);
        }
      } catch (e) {
        if (active) setStatusError(reportAppError(e, { command: 'get_personal_backup_status' }));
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
    setBackupError(
      status?.lastError
        ? reportAppError(status.lastError, { command: 'run_personal_backup' })
        : null
    );
  }, [status?.lastError]);

  async function run(label: string, command: string, action: () => Promise<void>) {
    setBusy(label);
    setError(null);
    setNotice(null);
    try {
      await action();
    } catch (e) {
      setError(reportAppError(e, { command }));
    } finally {
      setBusy(null);
    }
  }

  const disabled = busy !== null;
  const savedConsent = Boolean(
    status?.config.destination && status.config.readableContentAcknowledged
  );
  const unsaved = JSON.stringify(draft) !== JSON.stringify(status?.config ?? null);

  return (
    <section className="space-y-4" aria-labelledby="personal-backup-heading">
      <div>
        <h3
          id="personal-backup-heading"
          className="font-semibold"
          style={{ color: 'var(--lumen-text-primary)' }}
        >
          Personal backup
        </h3>
        <p className="mt-1 text-sm" style={{ color: 'var(--lumen-text-secondary)' }}>
          Save portable copies to your own folder, including a folder managed by Google Drive,
          OneDrive or Dropbox. Restore a copy here on another device.
        </p>
      </div>
      <p className="text-sm" style={{ color: 'var(--lumen-text-secondary)' }}>
        These files are readable, not encrypted backups. They can contain audio, transcripts,
        summaries, notes and speaker names. API keys, account tokens and voice signatures are
        excluded. Your database stays on this device.
      </p>
      {error && (
        <ErrorNotice
          key={error.reference}
          error={error}
          onRetry={!status ? () => setReload((n) => n + 1) : undefined}
          retryLabel="Retry loading backup settings"
        />
      )}
      {statusError && (
        <ErrorNotice
          key={statusError.reference}
          error={statusError}
          title="Could not load backup settings"
          onRetry={() => setReload((n) => n + 1)}
          retryLabel="Retry loading backup settings"
        />
      )}
      {!status && !error && !statusError && <output>Loading personal backup settings…</output>}
      {draft && status && (
        <>
          <div className="space-y-2">
            <label htmlFor="personal-backup-folder" className="text-sm font-medium">
              Backup folder
            </label>
            <div className="flex flex-wrap gap-2">
              <input
                id="personal-backup-folder"
                readOnly
                value={draft.destination}
                placeholder="No folder selected"
                className="glass-input min-w-0 flex-1 rounded-lg px-3 py-2 text-sm"
              />
              <button
                type="button"
                className={buttonClass}
                style={buttonStyle}
                disabled={disabled}
                onClick={() =>
                  void run('Choosing folder', 'choose_backup_folder', async () => {
                    const path = await open({
                      directory: true,
                      multiple: false,
                      title: 'Choose your personal backup folder',
                    });
                    if (typeof path === 'string')
                      setDraft({
                        ...draft,
                        destination: path,
                        automatic: false,
                        readableContentAcknowledged: false,
                      });
                  })
                }
              >
                Choose folder
              </button>
            </div>
          </div>
          <label className="flex items-start gap-2 text-sm">
            <input
              type="checkbox"
              checked={draft.readableContentAcknowledged}
              disabled={disabled}
              onChange={(e) =>
                setDraft({
                  ...draft,
                  readableContentAcknowledged: e.target.checked,
                  automatic: e.target.checked && draft.automatic,
                })
              }
            />
            <span>
              I understand that readable copies will be saved to this folder and may be uploaded by
              my storage app.
            </span>
          </label>
          <label className="flex items-start gap-2 text-sm">
            <input
              type="checkbox"
              checked={draft.includeAudio}
              disabled={disabled}
              onChange={(e) => setDraft({ ...draft, includeAudio: e.target.checked })}
            />
            <span>Include available audio (WAV, up to 512 MiB per recording)</span>
          </label>
          <label className="flex items-start gap-2 text-sm">
            <input
              type="checkbox"
              checked={draft.automatic}
              disabled={disabled || !draft.readableContentAcknowledged || !draft.destination}
              onChange={(e) => setDraft({ ...draft, automatic: e.target.checked })}
            />
            <span>Automatically back up completed recordings and later edits</span>
          </label>
          <p className="text-xs" style={{ color: 'var(--lumen-text-secondary)' }}>
            Automatic backup checks every minute, including existing recordings. Each change creates
            a separate revision. Restored copies are excluded from automatic backup. Old revisions
            are kept until you remove them from your backup folder.
          </p>
          <div className="flex flex-wrap gap-2">
            <button
              type="button"
              className={buttonClass}
              style={buttonStyle}
              disabled={
                disabled ||
                !unsaved ||
                (draft.automatic && (!draft.destination || !draft.readableContentAcknowledged))
              }
              onClick={() =>
                void run('Saving settings', 'set_personal_backup_config', async () => {
                  const next = await invoke<PersonalBackupStatus>('set_personal_backup_config', {
                    config: draft,
                  });
                  setStatus(next);
                  setDraft(next.config);
                  setNotice('Backup settings saved.');
                })
              }
            >
              Save backup settings
            </button>
            <button
              type="button"
              className={buttonClass}
              style={buttonStyle}
              disabled={disabled || status.running || !savedConsent || unsaved}
              onClick={() =>
                void run('Saving recordings', 'run_personal_backup', async () => {
                  setStatus(await invoke<PersonalBackupStatus>('run_personal_backup'));
                })
              }
            >
              {status.failedCount > 0 ? 'Retry backup now' : 'Back up now'}
            </button>
            <button
              type="button"
              className={buttonClass}
              style={buttonStyle}
              disabled={disabled || !status.config.destination}
              onClick={() =>
                void run('Opening folder', 'open_personal_backup_folder', async () => {
                  await invoke('open_personal_backup_folder');
                })
              }
            >
              Open backup folder
            </button>
          </div>
          <div
            className="space-y-1 text-sm"
            aria-live="polite"
            style={{ color: 'var(--lumen-text-secondary)' }}
          >
            <p>
              {busy
                ? `${busy}…`
                : status.running
                  ? 'Saving recordings to your backup folder…'
                  : `${status.savedCount} recordings saved to this backup folder.`}
            </p>
            {status.lastSavedAt !== null && (
              <p>Last local save: {new Date(status.lastSavedAt).toLocaleString()}</p>
            )}
            {status.failedCount > 0 && <p>{status.failedCount} recordings need a retry.</p>}
            {backupError && <ErrorNotice key={backupError.reference} error={backupError} />}
            <p>Your storage app handles upload. Lumen cannot verify cloud delivery.</p>
            {notice && <output>{notice}</output>}
          </div>
        </>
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
