import { invoke } from '@tauri-apps/api/core';
import { useCallback, useEffect, useMemo, useState } from 'react';

import { invokeWithFeedback } from '../lib/invokeWithFeedback.js';

/** Mirror of `ipc::voiceprint_sync::VoiceprintSyncState` (serde camelCase). */
interface VoiceprintSyncState {
  consentText: string;
  consentVersion: string;
  consented: boolean;
  grantedAtMs: number | null;
  consentedAppVersion: string | null;
  selfProfileId: string | null;
  profiles: Array<{ id: string; name: string; isSelf: boolean }>;
  egressArmed: boolean;
  pendingWipes: number;
  escrowSet: boolean;
}

/** Inline `**bold**` spans without any HTML injection surface. */
function Bold({ text }: { text: string }) {
  const parts = text.split('**');
  return (
    <>
      {parts.map((part, i) =>
        i % 2 === 1 ? (
          // biome-ignore lint/suspicious/noArrayIndexKey: static copy, order is identity
          <strong key={i} style={{ color: 'var(--lumen-text-primary)' }}>
            {part}
          </strong>
        ) : (
          // biome-ignore lint/suspicious/noArrayIndexKey: static copy, order is identity
          <span key={i}>{part}</span>
        )
      )}
    </>
  );
}

/**
 * Renders the pinned consent copy VERBATIM (LUM-0079 / D1 §2). The source
 * string is authoritative and version-pinned in Rust; this component only adds
 * presentation: `**` → bold, `- ` blocks → lists, and the final `☐ …`
 * statement becomes the label of the REAL (never pre-ticked) checkbox.
 */
function ConsentCopy({
  text,
  checked,
  onToggle,
}: {
  text: string;
  checked: boolean;
  onToggle: (next: boolean) => void;
}) {
  const blocks = useMemo(() => text.split('\n\n'), [text]);
  return (
    <div className="space-y-3 text-sm" style={{ color: 'var(--lumen-text-secondary)' }}>
      {blocks.map((block, blockIndex) => {
        const key = `consent-block-${blockIndex}`;
        if (block.startsWith('☐ ')) {
          const statement = block.slice(2).replaceAll('\n', ' ');
          return (
            <label key={key} className="flex items-start gap-2.5 pt-1">
              <input
                type="checkbox"
                checked={checked}
                onChange={(e) => onToggle(e.target.checked)}
                aria-label="Explicit consent to create and sync an encrypted voiceprint"
                className="mt-0.5 h-4 w-4 shrink-0"
              />
              <span className="font-medium">
                <Bold text={statement} />
              </span>
            </label>
          );
        }
        if (block.startsWith('- ')) {
          const items = block
            .split('\n- ')
            .map((item, i) => (i === 0 ? item.slice(2) : item).replaceAll('\n', ' '));
          return (
            <ul key={key} className="list-disc space-y-1.5 pl-5">
              {items.map((item, itemIndex) => (
                // biome-ignore lint/suspicious/noArrayIndexKey: static copy, order is identity
                <li key={itemIndex}>
                  <Bold text={item} />
                </li>
              ))}
            </ul>
          );
        }
        return (
          <p key={key} className={blockIndex === 0 ? 'text-base' : ''}>
            <Bold text={block.replaceAll('\n', ' ')} />
          </p>
        );
      })}
    </div>
  );
}

function PassphraseFields({
  passphrase,
  confirm,
  onPassphrase,
  onConfirm,
  busy,
  submitLabel,
  canSubmit,
  onSubmit,
  onCancel,
}: {
  passphrase: string;
  confirm: string;
  onPassphrase: (v: string) => void;
  onConfirm: (v: string) => void;
  busy: boolean;
  submitLabel: string;
  canSubmit: boolean;
  onSubmit: () => void;
  onCancel: () => void;
}) {
  return (
    <div className="space-y-2.5">
      <div className="space-y-1.5">
        <label
          htmlFor="voiceprint-passphrase"
          className="text-xs font-medium"
          style={{ color: 'var(--lumen-text-secondary)' }}
        >
          Recovery passphrase (10+ characters)
        </label>
        <input
          id="voiceprint-passphrase"
          type="password"
          value={passphrase}
          onChange={(e) => onPassphrase(e.target.value)}
          className="w-full rounded-lg px-2 py-1.5 text-sm glass-input"
          autoComplete="new-password"
        />
        <label
          htmlFor="voiceprint-passphrase-confirm"
          className="text-xs font-medium"
          style={{ color: 'var(--lumen-text-secondary)' }}
        >
          Repeat it
        </label>
        <input
          id="voiceprint-passphrase-confirm"
          type="password"
          value={confirm}
          onChange={(e) => onConfirm(e.target.value)}
          className="w-full rounded-lg px-2 py-1.5 text-sm glass-input"
          autoComplete="new-password"
        />
        <p className="text-xs" style={{ color: 'var(--lumen-status-warn-text)' }}>
          Only you know this passphrase. If you lose it, your synced voiceprint cannot be recovered
          — you would simply re-enrol.
        </p>
        {confirm !== '' && passphrase !== confirm && (
          <p className="text-xs" style={{ color: 'var(--lumen-status-warn-text)' }}>
            The passphrases do not match yet.
          </p>
        )}
      </div>
      <div className="flex items-center gap-2">
        <button
          type="button"
          onClick={onSubmit}
          disabled={!canSubmit || busy}
          className="rounded-lg px-3 py-1.5 text-xs font-semibold lumen-interactive-hover disabled:opacity-40"
          style={{
            background: 'color-mix(in srgb, var(--lumen-accent-from) 16%, transparent)',
            color: 'var(--lumen-text-primary)',
          }}
        >
          {submitLabel}
        </button>
        <button
          type="button"
          onClick={onCancel}
          disabled={busy}
          className="rounded-lg px-3 py-1.5 text-xs font-medium lumen-interactive-hover"
          style={{ color: 'var(--lumen-text-muted)' }}
        >
          Back
        </button>
      </div>
    </div>
  );
}

/**
 * Settings › Cloud Sync › "Sync your voice across your devices" (LUM-0079).
 * Explicit-consent opt-in for encrypted voiceprint sync; turning it off runs
 * the full LUM-0122 withdrawal (local clear + durable remote wipe + fresh key)
 * and is one click — as easy as turning it on (Art. 7(3)).
 */
export function VoiceprintSyncSection() {
  const [state, setState] = useState<VoiceprintSyncState | null>(null);
  const [expanded, setExpanded] = useState(false);
  const [consentChecked, setConsentChecked] = useState(false);
  const [selectedProfile, setSelectedProfile] = useState('');
  /** 'copy' → consent + picker; 'passphrase' → set new; 'restore' → unwrap existing. */
  const [step, setStep] = useState<'copy' | 'passphrase' | 'restore'>('copy');
  const [passphrase, setPassphrase] = useState('');
  const [passphraseConfirm, setPassphraseConfirm] = useState('');
  const [busy, setBusy] = useState(false);

  const clearSecrets = useCallback(() => {
    setPassphrase('');
    setPassphraseConfirm('');
  }, []);

  const refresh = useCallback(async () => {
    try {
      const next = await invoke<VoiceprintSyncState>('get_voiceprint_sync_state');
      setState(next);
      // Never pre-select a profile in the opt-in flow (LUM-0149 rule 3).
      // `withdraw_voiceprint_sync` (sync/voiceprint_wipe.rs:35-53) does NOT
      // clear `app_meta.self_voice_profile_id`, so the marker outlives a
      // withdrawal. Adopting it unconditionally would hand a RE-grant a
      // pre-filled answer to "which voice is you?" — one less deliberate act
      // in an Art. 9(2)(a) explicit-consent flow. Only an ACTIVE consent may
      // seed the picker, where it is displaying a live choice, not defaulting.
      setSelectedProfile(next?.consented && next.selfProfileId ? next.selfProfileId : '');
    } catch {
      setState(null); // section hides when the backend predates the feature
    }
  }, []);
  useEffect(() => {
    void refresh();
  }, [refresh]);

  const passphraseLongEnough = passphrase.length >= 10;
  const passphrasesMatch = passphrase !== '' && passphrase === passphraseConfirm;

  const finishEnable = useCallback(
    (secondCall: { cmd: string; args: Record<string, unknown> }) => {
      setBusy(true);
      void invokeWithFeedback<VoiceprintSyncState>('enable_voiceprint_sync', {
        selfProfileId: selectedProfile,
      })
        .then(async (consent) => {
          if (!consent.ok) return;
          const escrow = await invokeWithFeedback<VoiceprintSyncState>(
            secondCall.cmd,
            secondCall.args
          );
          // Consent stands even if the escrow leg failed; the section will
          // show "recovery passphrase not set" with a retry.
          setState(escrow.ok ? escrow.data : consent.data);
          setExpanded(false);
          setConsentChecked(false);
          setStep('copy');
        })
        .finally(() => {
          clearSecrets();
          setBusy(false);
        });
    },
    [selectedProfile, clearSecrets]
  );

  const handleEnable = useCallback(() => {
    if (!passphraseLongEnough || !passphrasesMatch || busy) return;
    finishEnable({ cmd: 'set_voiceprint_recovery_passphrase', args: { passphrase } });
  }, [passphraseLongEnough, passphrasesMatch, busy, finishEnable, passphrase]);

  const handleRestore = useCallback(() => {
    if (passphrase === '' || busy) return;
    finishEnable({ cmd: 'restore_voiceprint_dek', args: { passphrase } });
  }, [passphrase, busy, finishEnable]);

  const handleRetryEscrow = useCallback(() => {
    if (!passphraseLongEnough || !passphrasesMatch || busy) return;
    setBusy(true);
    void invokeWithFeedback<VoiceprintSyncState>('set_voiceprint_recovery_passphrase', {
      passphrase,
    })
      .then((result) => {
        if (result.ok) {
          setState(result.data);
          setStep('copy');
        }
      })
      .finally(() => {
        clearSecrets();
        setBusy(false);
      });
  }, [passphraseLongEnough, passphrasesMatch, busy, passphrase, clearSecrets]);

  const handleDisable = useCallback(() => {
    if (busy) return;
    setBusy(true);
    void invokeWithFeedback<VoiceprintSyncState>('disable_voiceprint_sync', {})
      .then((result) => {
        if (result.ok) setState(result.data);
      })
      .finally(() => setBusy(false));
  }, [busy]);

  if (!state) return null;

  return (
    <section className="glass rounded-2xl p-5 space-y-4" aria-label="Voiceprint sync">
      <div className="flex items-center justify-between gap-3">
        <div>
          <h3 className="text-sm font-semibold" style={{ color: 'var(--lumen-text-primary)' }}>
            Voice sync
          </h3>
          <p className="text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
            {state.consented
              ? 'On — your encrypted voiceprint can sync to your other devices.'
              : 'Off — your voiceprint never leaves this device.'}
          </p>
        </div>
        {state.consented ? (
          <button
            type="button"
            onClick={handleDisable}
            disabled={busy}
            className="rounded-lg px-3 py-1.5 text-xs font-medium lumen-interactive-hover disabled:opacity-50"
            style={{ color: 'var(--lumen-status-warn-text)' }}
          >
            {busy ? 'Turning off…' : 'Turn off & delete cloud copy'}
          </button>
        ) : expanded ? null : (
          <button
            type="button"
            onClick={() => setExpanded(true)}
            className="rounded-lg px-3 py-1.5 text-xs font-medium lumen-interactive-hover"
            style={{ color: 'var(--lumen-text-secondary)' }}
          >
            Set up voice sync
          </button>
        )}
      </div>

      {state.consented ? (
        <div className="space-y-1 text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
          <p>
            Consented {state.grantedAtMs ? new Date(state.grantedAtMs).toLocaleString() : ''}
            {state.consentedAppVersion ? ` · v${state.consentedAppVersion}` : ''} · copy{' '}
            {state.consentVersion}
          </p>
          <p>
            Your voice:{' '}
            {state.profiles.find((p) => p.isSelf)?.name ?? state.selfProfileId ?? 'not set'}
          </p>
          {!state.escrowSet && (
            <p>
              <strong>Recovery passphrase not set</strong> — without it, a new device cannot restore
              recognition.{' '}
              <button
                type="button"
                className="underline lumen-interactive-hover"
                onClick={() => setStep('passphrase')}
                style={{ color: 'var(--lumen-text-secondary)' }}
              >
                Set it now
              </button>
            </p>
          )}
          {!state.egressArmed && (
            <p>
              Cloud upload is <strong>not armed yet</strong> — nothing has left this device.
            </p>
          )}
          {step === 'passphrase' && (
            <PassphraseFields
              passphrase={passphrase}
              confirm={passphraseConfirm}
              onPassphrase={setPassphrase}
              onConfirm={setPassphraseConfirm}
              busy={busy}
              submitLabel="Save recovery passphrase"
              canSubmit={passphraseLongEnough && passphrasesMatch}
              onSubmit={handleRetryEscrow}
              onCancel={() => {
                clearSecrets();
                setStep('copy');
              }}
            />
          )}
        </div>
      ) : expanded ? (
        <div className="space-y-4">
          <ConsentCopy
            text={state.consentText}
            checked={consentChecked}
            onToggle={setConsentChecked}
          />
          <div className="space-y-1.5">
            <label
              htmlFor="voiceprint-self-profile"
              className="text-xs font-medium"
              style={{ color: 'var(--lumen-text-secondary)' }}
            >
              Which voice profile is you? Only this one can ever sync.
            </label>
            <select
              id="voiceprint-self-profile"
              value={selectedProfile}
              onChange={(e) => setSelectedProfile(e.target.value)}
              className="w-full rounded-lg px-2 py-1.5 text-sm glass-input"
              style={{ color: 'var(--lumen-text-secondary)' }}
            >
              <option value="">Choose your voice profile…</option>
              {state.profiles.map((profile) => (
                <option key={profile.id} value={profile.id}>
                  {profile.name}
                </option>
              ))}
            </select>
            {state.profiles.length === 0 && (
              <p className="text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
                No named voice profiles yet — name your own voice in Speakers first.
              </p>
            )}
          </div>
          {!state.egressArmed && (
            // Told BEFORE the affirmative act, not only after. `egressArmed`
            // is `crypto::voiceprint_key::voiceprint_sync_enabled()` verbatim
            // (ipc/voiceprint_sync.rs:85) — a build flag, not a server state —
            // so consenting today records the consent and uploads nothing.
            // Asking for explicit biometric consent without saying that would
            // make the disclosure incomplete.
            <p className="text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
              <strong>Nothing will upload yet.</strong> Cloud upload is not armed in this build, so
              turning this on records your consent but sends nothing off this device until the
              upload path ships. You can turn it off again at any time.
            </p>
          )}
          {step === 'copy' ? (
            <div className="flex items-center gap-2">
              <button
                type="button"
                onClick={() => setStep('passphrase')}
                disabled={!consentChecked || !selectedProfile || busy}
                className="rounded-lg px-3 py-1.5 text-xs font-semibold lumen-interactive-hover disabled:opacity-40"
                style={{
                  background: 'color-mix(in srgb, var(--lumen-accent-from) 16%, transparent)',
                  color: 'var(--lumen-text-primary)',
                }}
              >
                Continue
              </button>
              <button
                type="button"
                onClick={() => {
                  setExpanded(false);
                  setConsentChecked(false);
                  setStep('copy');
                }}
                className="rounded-lg px-3 py-1.5 text-xs font-medium lumen-interactive-hover"
                style={{ color: 'var(--lumen-text-muted)' }}
              >
                Not now
              </button>
            </div>
          ) : step === 'passphrase' ? (
            <div className="space-y-3">
              <PassphraseFields
                passphrase={passphrase}
                confirm={passphraseConfirm}
                onPassphrase={setPassphrase}
                onConfirm={setPassphraseConfirm}
                busy={busy}
                submitLabel={busy ? 'Enabling…' : 'Enable voice sync'}
                canSubmit={passphraseLongEnough && passphrasesMatch}
                onSubmit={handleEnable}
                onCancel={() => {
                  clearSecrets();
                  setStep('copy');
                }}
              />
              <button
                type="button"
                onClick={() => {
                  clearSecrets();
                  setStep('restore');
                }}
                className="text-xs underline lumen-interactive-hover"
                style={{ color: 'var(--lumen-text-muted)' }}
              >
                Already synced from another device? Restore with your recovery passphrase
              </button>
            </div>
          ) : (
            <div className="space-y-3">
              <div className="space-y-1.5">
                <label
                  htmlFor="voiceprint-restore-passphrase"
                  className="text-xs font-medium"
                  style={{ color: 'var(--lumen-text-secondary)' }}
                >
                  Recovery passphrase from your other device
                </label>
                <input
                  id="voiceprint-restore-passphrase"
                  type="password"
                  value={passphrase}
                  onChange={(e) => setPassphrase(e.target.value)}
                  className="w-full rounded-lg px-2 py-1.5 text-sm glass-input"
                  autoComplete="off"
                />
              </div>
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={handleRestore}
                  disabled={passphrase === '' || busy}
                  className="rounded-lg px-3 py-1.5 text-xs font-semibold lumen-interactive-hover disabled:opacity-40"
                  style={{
                    background: 'color-mix(in srgb, var(--lumen-accent-from) 16%, transparent)',
                    color: 'var(--lumen-text-primary)',
                  }}
                >
                  {busy ? 'Restoring…' : 'Restore voice sync'}
                </button>
                <button
                  type="button"
                  onClick={() => {
                    clearSecrets();
                    setStep('passphrase');
                  }}
                  className="rounded-lg px-3 py-1.5 text-xs font-medium lumen-interactive-hover"
                  style={{ color: 'var(--lumen-text-muted)' }}
                >
                  Back
                </button>
              </div>
            </div>
          )}
        </div>
      ) : null}
      {state.pendingWipes > 0 && (
        // LUM-0155: a queued erasure means the cloud copy is STILL THERE. This
        // was muted grey, which read as a routine progress note; an incomplete
        // erasure after the user asked for deletion is the one state in this
        // panel that must not be quiet about itself.
        <output
          className="block text-xs font-medium"
          style={{ color: 'var(--lumen-status-warn-text)' }}
        >
          Deletion not confirmed yet — your cloud copy has not been erased. It is queued and retried
          every sync until the server confirms; this device must be online.
        </output>
      )}
    </section>
  );
}
