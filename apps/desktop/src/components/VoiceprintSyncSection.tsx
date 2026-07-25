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
  const [busy, setBusy] = useState(false);

  const refresh = useCallback(async () => {
    try {
      const next = await invoke<VoiceprintSyncState>('get_voiceprint_sync_state');
      setState(next);
      if (next?.selfProfileId) setSelectedProfile(next.selfProfileId);
    } catch {
      setState(null); // section hides when the backend predates the feature
    }
  }, []);
  useEffect(() => {
    void refresh();
  }, [refresh]);

  const handleEnable = useCallback(() => {
    if (!consentChecked || !selectedProfile || busy) return;
    setBusy(true);
    void invokeWithFeedback<VoiceprintSyncState>('enable_voiceprint_sync', {
      selfProfileId: selectedProfile,
    })
      .then((result) => {
        if (result.ok) {
          setState(result.data);
          setExpanded(false);
          setConsentChecked(false);
        }
      })
      .finally(() => setBusy(false));
  }, [consentChecked, selectedProfile, busy]);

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
          {!state.egressArmed && (
            <p>
              Cloud upload is <strong>not armed yet</strong> — nothing has left this device.
            </p>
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
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={handleEnable}
              disabled={!consentChecked || !selectedProfile || busy}
              className="rounded-lg px-3 py-1.5 text-xs font-semibold lumen-interactive-hover disabled:opacity-40"
              style={{
                background: 'color-mix(in srgb, var(--lumen-accent-from) 16%, transparent)',
                color: 'var(--lumen-text-primary)',
              }}
            >
              {busy ? 'Enabling…' : 'Enable voice sync'}
            </button>
            <button
              type="button"
              onClick={() => {
                setExpanded(false);
                setConsentChecked(false);
              }}
              className="rounded-lg px-3 py-1.5 text-xs font-medium lumen-interactive-hover"
              style={{ color: 'var(--lumen-text-muted)' }}
            >
              Not now
            </button>
          </div>
        </div>
      ) : null}
      {state.pendingWipes > 0 && (
        <output className="block text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
          Your cloud-copy deletion is queued and will complete next time this device is online — it
          is retried until the server confirms.
        </output>
      )}
    </section>
  );
}
