import { invoke } from '@tauri-apps/api/core';
import { useCallback, useEffect, useState } from 'react';

import { invokeWithFeedback } from '../lib/invokeWithFeedback.js';

/** Mirror of `ipc::transcript_backup::TranscriptBackupState` (serde camelCase). */
interface TranscriptBackupState {
  syncConfigured: boolean;
  keyPresent: boolean;
  escrowSet: boolean;
  escrowSetAtMs: number | null;
  recordingsStayOnDevice: boolean;
  minPassphraseChars: number;
}

type Step = 'idle' | 'setup' | 'unlock' | 'reset';

function PassphraseField({
  id,
  label,
  value,
  onChange,
  autoComplete = 'new-password',
}: {
  id: string;
  label: string;
  value: string;
  onChange: (v: string) => void;
  autoComplete?: string;
}) {
  return (
    <div className="space-y-1.5">
      <label
        htmlFor={id}
        className="text-xs font-medium"
        style={{ color: 'var(--lumen-text-secondary)' }}
      >
        {label}
      </label>
      <input
        id={id}
        type="password"
        value={value}
        onChange={(e) => onChange(e.target.value)}
        className="w-full rounded-lg px-2 py-1.5 text-sm glass-input"
        autoComplete={autoComplete}
      />
    </div>
  );
}

/**
 * Settings › Storage & backup › "Transcript backup" (LUM-0269).
 *
 * This section exists because a reinstall restores the meeting list
 * and none of their meetings. Transcripts are sealed with a key only this
 * account holds, so the passphrase set here is the entire difference between a
 * backup that can be restored and one that cannot — which is why the "not set"
 * state is stated plainly rather than left to be inferred from silence.
 */
export function TranscriptBackupSection() {
  const [state, setState] = useState<TranscriptBackupState | null>(null);
  const [step, setStep] = useState<Step>('idle');
  const [passphrase, setPassphrase] = useState('');
  const [confirm, setConfirm] = useState('');
  const [resetAcknowledged, setResetAcknowledged] = useState(false);
  const [busy, setBusy] = useState(false);

  const clearSecrets = useCallback(() => {
    setPassphrase('');
    setConfirm('');
  }, []);

  const closeForm = useCallback(() => {
    clearSecrets();
    setResetAcknowledged(false);
    setStep('idle');
  }, [clearSecrets]);

  const refresh = useCallback(async () => {
    try {
      setState(await invoke<TranscriptBackupState>('get_transcript_backup_state'));
    } catch {
      // Section hides rather than showing a broken control when the backend
      // predates the feature.
      setState(null);
    }
  }, []);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  const minChars = state?.minPassphraseChars ?? 10;
  const longEnough = passphrase.length >= minChars;
  const matches = passphrase !== '' && passphrase === confirm;

  const run = useCallback(
    (cmd: string, args: Record<string, unknown>) => {
      setBusy(true);
      void invokeWithFeedback<TranscriptBackupState>(cmd, args)
        .then((result) => {
          if (result.ok) {
            setState(result.data);
            closeForm();
          }
        })
        .finally(() => {
          clearSecrets();
          setBusy(false);
        });
    },
    [closeForm, clearSecrets]
  );

  if (!state) return null;

  const { syncConfigured, keyPresent, escrowSet, escrowSetAtMs } = state;

  let headline: string;
  let tone: 'ok' | 'warn';
  if (!syncConfigured) {
    headline = 'Cloud sync is not set up on this device, so nothing is backed up.';
    tone = 'warn';
  } else if (!keyPresent) {
    headline = 'Locked — this device cannot read or back up transcripts yet.';
    tone = 'warn';
  } else if (!escrowSet) {
    headline = 'Backing up, but no recovery passphrase — a new device could not restore these.';
    tone = 'warn';
  } else {
    headline = 'On — your transcripts are backed up and a new device can restore them.';
    tone = 'ok';
  }

  return (
    <section
      id="transcript-backup"
      tabIndex={-1}
      className="glass rounded-2xl p-5 space-y-4 scroll-mt-6"
      aria-label="Transcript backup"
    >
      <div className="flex items-start justify-between gap-3">
        <div>
          <h3 className="text-sm font-semibold" style={{ color: 'var(--lumen-text-primary)' }}>
            Transcript backup
          </h3>
          <p
            className="text-xs"
            style={{
              color: tone === 'warn' ? 'var(--lumen-status-warn-text)' : 'var(--lumen-text-muted)',
            }}
          >
            {headline}
          </p>
        </div>
        {syncConfigured && step === 'idle' ? (
          <button
            type="button"
            onClick={() => setStep(keyPresent ? 'setup' : 'unlock')}
            className="shrink-0 rounded-lg px-3 py-1.5 text-xs font-medium lumen-interactive-hover"
            style={{ color: 'var(--lumen-text-secondary)' }}
          >
            {keyPresent ? (escrowSet ? 'Change passphrase' : 'Set passphrase') : 'Unlock'}
          </button>
        ) : null}
      </div>

      <div className="space-y-1 text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
        <p>
          Transcripts are encrypted on this device before they are uploaded. Lumen&apos;s sync
          service stores them but cannot read them.
        </p>
        {state.recordingsStayOnDevice ? (
          <p>
            <strong style={{ color: 'var(--lumen-text-secondary)' }}>
              Audio recordings are not backed up.
            </strong>{' '}
            They stay on the device that made them. If you reinstall, the transcript comes back and
            the audio does not.
          </p>
        ) : null}
        {escrowSet && escrowSetAtMs ? (
          <p>Recovery passphrase set {new Date(escrowSetAtMs).toLocaleString()}.</p>
        ) : null}
        {keyPresent && !escrowSet ? (
          <p style={{ color: 'var(--lumen-status-warn-text)' }}>
            Set a recovery passphrase now. Without it, these backups can only ever be read by this
            machine.
          </p>
        ) : null}
      </div>

      {syncConfigured && !keyPresent && step === 'idle' ? (
        <div className="space-y-2 text-xs" style={{ color: 'var(--lumen-text-secondary)' }}>
          <p>First time backing up transcripts with this account? Set up a recovery passphrase.</p>
          <button
            type="button"
            onClick={() => setStep('setup')}
            className="rounded-lg px-3 py-1.5 text-xs font-medium lumen-interactive-hover"
            style={{ color: 'var(--lumen-text-secondary)' }}
          >
            Set up backup
          </button>
        </div>
      ) : null}

      {step === 'setup' ? (
        <div className="space-y-2.5">
          {!keyPresent ? (
            <p className="text-xs" style={{ color: 'var(--lumen-text-secondary)' }}>
              If you already set a passphrase on another device, go back and choose Unlock. Setup
              checks for an existing backup before creating a key.
            </p>
          ) : null}
          <PassphraseField
            id="transcript-passphrase"
            label={`Recovery passphrase (${minChars}+ characters)`}
            value={passphrase}
            onChange={setPassphrase}
          />
          <PassphraseField
            id="transcript-passphrase-confirm"
            label="Repeat it"
            value={confirm}
            onChange={setConfirm}
          />
          <p className="text-xs" style={{ color: 'var(--lumen-status-warn-text)' }}>
            Only you know this passphrase. Nobody at Lumen can reset it, and without it your backed
            up transcripts cannot be decrypted on a new machine.
          </p>
          {confirm !== '' && !matches ? (
            <p className="text-xs" style={{ color: 'var(--lumen-status-warn-text)' }}>
              The passphrases do not match yet.
            </p>
          ) : null}
          <div className="flex items-center gap-2">
            <button
              type="button"
              disabled={!longEnough || !matches || busy}
              onClick={() => run('set_transcript_recovery_passphrase', { passphrase })}
              className="rounded-lg px-3 py-1.5 text-xs font-semibold lumen-interactive-hover disabled:opacity-40"
              style={{
                background: 'color-mix(in srgb, var(--lumen-accent-from) 16%, transparent)',
                color: 'var(--lumen-text-primary)',
              }}
            >
              {busy ? 'Saving…' : 'Save recovery passphrase'}
            </button>
            <button
              type="button"
              onClick={closeForm}
              disabled={busy}
              className="rounded-lg px-3 py-1.5 text-xs font-medium lumen-interactive-hover"
              style={{ color: 'var(--lumen-text-muted)' }}
            >
              Back
            </button>
          </div>
        </div>
      ) : null}

      {step === 'unlock' ? (
        <div className="space-y-2.5">
          <p className="text-xs" style={{ color: 'var(--lumen-text-secondary)' }}>
            Enter the recovery passphrase you set on your previous device. Your transcripts download
            and decrypt on their own afterwards.
          </p>
          <PassphraseField
            id="transcript-unlock"
            label="Recovery passphrase"
            value={passphrase}
            onChange={setPassphrase}
            autoComplete="current-password"
          />
          <div className="flex items-center gap-2">
            <button
              type="button"
              disabled={passphrase === '' || busy}
              onClick={() => run('restore_transcript_key', { passphrase })}
              className="rounded-lg px-3 py-1.5 text-xs font-semibold lumen-interactive-hover disabled:opacity-40"
              style={{
                background: 'color-mix(in srgb, var(--lumen-accent-from) 16%, transparent)',
                color: 'var(--lumen-text-primary)',
              }}
            >
              {busy ? 'Unlocking…' : 'Unlock transcripts'}
            </button>
            <button
              type="button"
              onClick={closeForm}
              disabled={busy}
              className="rounded-lg px-3 py-1.5 text-xs font-medium lumen-interactive-hover"
              style={{ color: 'var(--lumen-text-muted)' }}
            >
              Back
            </button>
          </div>
          <button
            type="button"
            onClick={() => {
              clearSecrets();
              setStep('reset');
            }}
            className="text-xs underline lumen-interactive-hover"
            style={{ color: 'var(--lumen-text-muted)' }}
          >
            I have lost my passphrase
          </button>
        </div>
      ) : null}

      {step === 'reset' ? (
        <div className="space-y-2.5">
          <p className="text-xs" style={{ color: 'var(--lumen-status-warn-text)' }}>
            Starting over lets this device back up new transcripts again. It does not recover the
            old ones: anything already backed up under the previous passphrase stays encrypted with
            a key nobody holds, permanently.
          </p>
          <label className="flex items-start gap-2 text-xs">
            <input
              type="checkbox"
              checked={resetAcknowledged}
              onChange={(e) => setResetAcknowledged(e.target.checked)}
            />
            <span style={{ color: 'var(--lumen-text-secondary)' }}>
              I understand my existing backed up transcripts will not be recoverable.
            </span>
          </label>
          <PassphraseField
            id="transcript-reset"
            label={`New recovery passphrase (${minChars}+ characters)`}
            value={passphrase}
            onChange={setPassphrase}
          />
          <PassphraseField
            id="transcript-reset-confirm"
            label="Repeat it"
            value={confirm}
            onChange={setConfirm}
          />
          <div className="flex items-center gap-2">
            <button
              type="button"
              disabled={!resetAcknowledged || !longEnough || !matches || busy}
              onClick={() =>
                run('reset_transcript_key', {
                  passphrase,
                  orphanExistingBackups: true,
                })
              }
              className="rounded-lg px-3 py-1.5 text-xs font-semibold lumen-btn-danger disabled:opacity-40"
            >
              {busy ? 'Starting over…' : 'Start over with a new key'}
            </button>
            <button
              type="button"
              onClick={closeForm}
              disabled={busy}
              className="rounded-lg px-3 py-1.5 text-xs font-medium lumen-interactive-hover"
              style={{ color: 'var(--lumen-text-muted)' }}
            >
              Cancel
            </button>
          </div>
        </div>
      ) : null}
    </section>
  );
}
