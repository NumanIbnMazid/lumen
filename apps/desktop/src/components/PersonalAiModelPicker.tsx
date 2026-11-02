import { invoke } from '@tauri-apps/api/core';
import { useEffect, useId, useRef, useState } from 'react';
import type { Settings } from '../hooks/useSettings.js';
import {
  type ModelChoice,
  legacyOpenAiEffort,
  selectedAi,
  suggestedModels,
  supportedEfforts,
} from '../lib/personalAiModels.js';

type Props = {
  settings: Settings;
  onChange: <K extends keyof Settings>(key: K, value: Settings[K]) => void;
};

export function PersonalAiModelPicker({ settings, onChange }: Props) {
  const selection = selectedAi(settings);
  const id = useId();
  const canRefresh =
    selection.provider === 'openai'
      ? !!settings.openaiApiKey?.trim()
      : !!settings.anthropicApiKey?.trim();
  const [catalog, setCatalog] = useState<ModelChoice[] | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState('');
  const generation = useRef(0);
  // Never reuse an account's catalog after connection or credentials change.
  // biome-ignore lint/correctness/useExhaustiveDependencies: account changes invalidate the catalog, even when their values are not read in the effect.
  useEffect(() => {
    generation.current++;
    setCatalog(null);
    setError('');
    setLoading(false);
    return () => {
      generation.current++;
    };
  }, [
    selection.provider,
    settings.openaiApiKey,
    settings.anthropicApiKey,
    settings.anthropicWorkspaceId,
  ]);
  const refresh = async () => {
    const current = ++generation.current;
    setLoading(true);
    setError('');
    setCatalog(null);
    try {
      const models = await invoke<ModelChoice[]>('list_personal_ai_models', {
        provider: selection.provider,
        apiKey:
          selection.provider === 'openai'
            ? (settings.openaiApiKey ?? '')
            : (settings.anthropicApiKey ?? ''),
        workspace: settings.anthropicWorkspaceId ?? '',
      });
      if (current === generation.current) setCatalog(models);
    } catch {
      if (current === generation.current)
        setError(
          'Could not refresh models. Check your API key, workspace and connection. Suggestions remain available.'
        );
    } finally {
      if (current === generation.current) setLoading(false);
    }
  };
  const choices =
    catalog ?? suggestedModels.filter((choice) => choice.provider === selection.provider);
  const legacyEffort = legacyOpenAiEffort(selection.provider, selection.model);
  const efforts = supportedEfforts(selection.provider, selection.model);
  const modelLabel =
    selection.provider === 'openai'
      ? 'OpenAI model ID'
      : selection.provider === 'anthropic'
        ? 'Anthropic model ID'
        : selection.provider === 'claude-code'
          ? 'Claude Code model ID'
          : 'Assistant model ID';
  return (
    <div className="space-y-3" style={{ color: 'var(--lumen-text-primary)' }}>
      <label className="block text-sm" htmlFor={`${id}-model`}>
        {modelLabel}
      </label>
      <input
        id={`${id}-model`}
        list={`${id}-choices`}
        value={selection.model}
        autoComplete="off"
        spellCheck={false}
        className="glass-input w-full rounded-lg px-3 py-2 text-sm"
        placeholder={
          selection.provider === 'claude-code'
            ? 'CLI default (optional)'
            : 'Search suggestions or enter a model ID'
        }
        onChange={(event) => {
          onChange(selection.modelKey, event.currentTarget.value);
          if (selection.effortKey) onChange(selection.effortKey, 'default');
        }}
      />
      <datalist id={`${id}-choices`}>
        {choices.map((choice) => (
          <option key={choice.id} value={choice.id}>
            {choice.label}
          </option>
        ))}
      </datalist>
      <p className="text-xs" style={{ color: 'var(--lumen-text-secondary)' }}>
        {catalog
          ? `Provider catalog: ${catalog.length} models. Listing does not confirm text/JSON support or inference quota.`
          : 'Suggested models (reviewed November 2026), not verified account access. You may enter another model ID.'}
        {selection.provider === 'claude-code'
          ? ' Selection is requested; the CLI’s account and organization policies determine the effective model and effort.'
          : ' Use a text model supporting this connection’s chat and summary format.'}
      </p>
      {(selection.provider === 'openai' || selection.provider === 'anthropic') && (
        <button
          type="button"
          disabled={loading || !canRefresh}
          className="rounded-lg border px-3 py-2 text-sm lumen-interactive-hover disabled:opacity-50"
          style={{ borderColor: 'var(--lumen-glass-border)' }}
          onClick={() => void refresh()}
        >
          {loading ? 'Refreshing models…' : 'Refresh models'}
        </button>
      )}
      {error && (
        <p role="alert" className="text-sm">
          {error}
        </p>
      )}
      {selection.effortKey && (
        <>
          <label className="block text-sm" htmlFor={`${id}-effort`}>
            Reasoning effort
          </label>
          <select
            id={`${id}-effort`}
            value={selection.effort || (legacyEffort ? 'legacy' : 'default')}
            className="glass-input w-full rounded-lg px-3 py-2 text-sm"
            onChange={(event) => {
              if (selection.effortKey)
                onChange(
                  selection.effortKey,
                  event.currentTarget.value === 'legacy' ? '' : event.currentTarget.value
                );
            }}
          >
            <option value="default">Provider default</option>
            {legacyEffort && <option value="legacy">Previous setting ({legacyEffort})</option>}
            {selection.effort &&
              selection.effort !== 'default' &&
              !efforts.includes(selection.effort) && (
                <option value={selection.effort}>
                  Unsupported saved effort: {selection.effort}
                </option>
              )}
            {efforts.map((effort) => (
              <option key={effort} value={effort}>
                {effort}
              </option>
            ))}
          </select>
          <p className="text-xs" style={{ color: 'var(--lumen-text-secondary)' }}>
            Higher effort may take longer and use more quota. Unknown model capabilities allow
            Provider default only. API Max is not Codex Ultra.
          </p>
        </>
      )}
    </div>
  );
}
