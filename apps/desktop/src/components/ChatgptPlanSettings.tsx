import { invoke } from '@tauri-apps/api/core';
import { useEffect, useRef, useState } from 'react';
import { notifyChatgptPlanChanged, useChatgptPlan } from '../hooks/useChatgptPlan.js';
import type { Settings } from '../hooks/useSettings.js';
import type { ModelChoice } from '../lib/personalAiModels.js';
import { type UserFacingError, describeUnknownError } from '../lib/userFacingError.js';
import { ErrorNotice } from './ErrorNotice.js';

type Props = {
  settings: Settings;
  onChange: <K extends keyof Settings>(key: K, value: Settings[K]) => void;
};

export function ChatgptPlanSettings({ settings, onChange }: Props) {
  const connection = useChatgptPlan(true);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<UserFacingError | null>(null);
  const [models, setModels] = useState<ModelChoice[]>([]);
  const [modelLoading, setModelLoading] = useState(false);
  const generation = useRef(0);
  const status = connection.status;
  const activeId = status?.activeAccountId;
  const connected = connection.connected;

  // An account's catalog is never reused after switching or disconnecting.
  // biome-ignore lint/correctness/useExhaustiveDependencies: the account identity invalidates catalog requests.
  useEffect(() => {
    generation.current++;
    setModels([]);
    setModelLoading(false);
    return () => {
      generation.current++;
    };
  }, [activeId, connected]);

  async function act(command: string, args?: Record<string, unknown>) {
    setBusy(true);
    setError(null);
    try {
      await invoke(command, args);
      await connection.refresh();
    } catch (reason) {
      setError(describeUnknownError(reason, { command }));
    } finally {
      setBusy(false);
      notifyChatgptPlanChanged();
    }
  }

  async function refreshModels() {
    const current = ++generation.current;
    setModelLoading(true);
    setModels([]);
    setError(null);
    try {
      const value = await invoke<ModelChoice[]>('list_chatgpt_plan_models', {
        expectedAccountId: activeId,
      });
      if (current === generation.current) setModels(value);
    } catch (reason) {
      if (current === generation.current)
        setError(describeUnknownError(reason, { command: 'list_chatgpt_plan_models' }));
    } finally {
      if (current === generation.current) setModelLoading(false);
    }
  }

  const displayError = error || connection.error;
  const selected = models.find((model) => model.id === settings.chatgptPlanModel);
  const efforts = selected?.efforts ?? [];
  const savedEffort = settings.chatgptPlanEffort || 'default';
  const unverifiedEffort = savedEffort !== 'default' && !efforts.includes(savedEffort);
  const buttonClass =
    'rounded-lg border px-3 py-2 text-sm lumen-interactive-hover disabled:opacity-50';
  const border = { borderColor: 'var(--lumen-glass-border)' };
  return (
    <div className="space-y-4">
      <p className="text-sm" style={{ color: 'var(--lumen-text-secondary)' }}>
        Connect your ChatGPT account to use eligible plan models for chat and recaps. This is
        separate from an OpenAI API key. Your ChatGPT plan, app usage limits and credits apply.
        Lumen sends your prompt and only the recording context you select; it does not read your
        ChatGPT conversations or another app’s login tokens.
      </p>
      {connection.loading && (
        <output className="block text-sm">Checking ChatGPT connection…</output>
      )}
      {status && !status.available && (
        <output className="block text-sm">
          ChatGPT plan sign-in is unavailable because protected credential storage is not available
          on this device. OpenAI API-key access remains a separate option.
        </output>
      )}
      {status?.available && (
        <>
          {!!status.accounts.length && (
            <div className="space-y-1.5">
              <label htmlFor="chatgpt-plan-account" className="block text-sm font-medium">
                ChatGPT account
              </label>
              <select
                id="chatgpt-plan-account"
                className="glass-input w-full rounded-lg px-3 py-2 text-sm"
                value={activeId ?? ''}
                disabled={busy || status.pending}
                onChange={(event) =>
                  void act('select_chatgpt_plan_account', { accountId: event.currentTarget.value })
                }
              >
                <option value="" disabled>
                  Choose an account
                </option>
                {status.accounts.map((account) => (
                  <option key={account.id} value={account.id}>
                    {account.label}
                    {account.signedIn ? '' : ' · signed out'}
                  </option>
                ))}
              </select>
            </div>
          )}
          <output className="block text-sm">
            {status.pending
              ? 'Complete sign-in in your browser. No meeting text is sent during sign-in.'
              : connected
                ? `Connected: ${connection.account?.label}`
                : connection.account?.signedIn
                  ? 'Signed in. ChatGPT plan permission is not enabled for this connection.'
                  : 'Not connected. Continue with ChatGPT to sign in.'}
          </output>
          <div className="flex flex-wrap gap-2">
            {!status.pending && (
              <button
                type="button"
                className={buttonClass}
                style={border}
                disabled={busy}
                onClick={() =>
                  void act('start_chatgpt_plan_sign_in', { accountId: activeId ?? null })
                }
              >
                {busy ? 'Opening sign-in…' : 'Continue with ChatGPT'}
              </button>
            )}
            {!status.pending && !!status.accounts.length && (
              <button
                type="button"
                className={buttonClass}
                style={border}
                disabled={busy}
                onClick={() => void act('start_chatgpt_plan_sign_in', { accountId: null })}
              >
                Add another account
              </button>
            )}
            {status.pending && (
              <button
                type="button"
                className={buttonClass}
                style={border}
                disabled={busy}
                onClick={() => void act('cancel_chatgpt_plan_sign_in')}
              >
                Cancel sign-in
              </button>
            )}
            {!status.pending && connection.account?.signedIn && (
              <button
                type="button"
                className={buttonClass}
                style={border}
                disabled={busy}
                onClick={() => void act('disconnect_chatgpt_plan_account', { accountId: activeId })}
              >
                Sign out
              </button>
            )}
          </div>
        </>
      )}
      {status?.notice && <output className="block text-sm">{status.notice}</output>}
      {displayError && (
        <ErrorNotice error={displayError} onRetry={() => void connection.refresh()} />
      )}
      <div className="space-y-1.5">
        <label htmlFor="chatgpt-plan-model" className="block text-sm font-medium">
          ChatGPT plan model
        </label>
        <select
          id="chatgpt-plan-model"
          className="glass-input w-full rounded-lg px-3 py-2 text-sm"
          value={settings.chatgptPlanModel ?? ''}
          disabled={!connected || modelLoading || !models.length}
          onChange={(event) => {
            onChange('chatgptPlanModel', event.currentTarget.value);
            onChange('chatgptPlanEffort', 'default');
          }}
        >
          <option value="">Choose a model from this account</option>
          {settings.chatgptPlanModel && !selected && (
            <option value={settings.chatgptPlanModel}>Saved selection · refresh to verify</option>
          )}
          {models.map((model) => (
            <option key={model.id} value={model.id}>
              {model.label}
            </option>
          ))}
        </select>
        <button
          type="button"
          className={buttonClass}
          style={border}
          disabled={!connected || modelLoading || busy || status?.pending}
          onClick={() => void refreshModels()}
        >
          {modelLoading ? 'Refreshing models…' : 'Refresh account models'}
        </button>
        <p className="text-xs" style={{ color: 'var(--lumen-text-secondary)' }}>
          {models.length
            ? `${models.length} models listed by this account. Availability and quota are checked when you send.`
            : 'Sign in, then refresh to load the models available to this account. A saved selection does not establish access.'}
        </p>
      </div>
      <div className="space-y-1.5">
        <label htmlFor="chatgpt-plan-effort" className="block text-sm font-medium">
          Reasoning effort
        </label>
        <select
          id="chatgpt-plan-effort"
          className="glass-input w-full rounded-lg px-3 py-2 text-sm"
          value={savedEffort}
          disabled={!connected || modelLoading}
          onChange={(event) => onChange('chatgptPlanEffort', event.currentTarget.value)}
        >
          <option value="default">Provider default</option>
          {unverifiedEffort && (
            <option value={savedEffort}>Saved effort · {savedEffort} (unverified)</option>
          )}
          {settings.chatgptPlanEffort &&
            settings.chatgptPlanEffort !== 'default' &&
            !efforts.includes(settings.chatgptPlanEffort) && (
              <option value={settings.chatgptPlanEffort}>Saved effort · refresh to verify</option>
            )}
          {efforts.map((effort) => (
            <option key={effort} value={effort}>
              {effort}
            </option>
          ))}
        </select>
        <p className="text-xs" style={{ color: 'var(--lumen-text-secondary)' }}>
          Only documented effort choices for the selected account model are offered. API Max is not
          Codex Ultra.
        </p>
      </div>
      <p className="text-xs" style={{ color: 'var(--lumen-text-secondary)' }}>
        This connection uses the official ChatGPT plan preview. Higher effort may take longer and
        use more quota. Stop cancels Lumen’s request but cannot guarantee a server-side usage cap.
        Manage app access and limits in ChatGPT Settings → Usage.
      </p>
    </div>
  );
}
