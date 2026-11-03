import { invoke } from '@tauri-apps/api/core';
import { useCallback, useEffect, useState } from 'react';
import { reportAppError } from '../lib/globalErrorHandlers.js';
import type { UserFacingError } from '../lib/userFacingError.js';
import { ErrorNotice } from './ErrorNotice.js';
import { Section } from './ui/index.js';

/**
 * The custom vocabulary library (LUM-0251).
 *
 * Product names, colleagues, acronyms and internal jargon are otherwise guessed
 * from acoustics every meeting, and each wrong guess also poisons the recap
 * built on top of it.
 *
 * Two things this deliberately says out loud, because both are easy to get
 * wrong silently:
 *
 * - **Terms are sent to the transcription provider.** That is a real disclosure
 *   of colleague and customer names, so it is stated rather than buried.
 * - **Adding a term does not fix words already transcribed.** It changes what
 *   the recogniser expects next, not what it already heard.
 */
export interface VocabularyTerm {
  term: string;
  sounds_like: string[];
}

interface SaveResult {
  stored: number;
  rejected: number;
}

export function VocabularyLibrary() {
  const [terms, setTerms] = useState<VocabularyTerm[]>([]);
  const [draft, setDraft] = useState('');
  const [soundsLike, setSoundsLike] = useState('');
  const [status, setStatus] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [loadError, setLoadError] = useState<UserFacingError | null>(null);
  const [saveError, setSaveError] = useState<UserFacingError | null>(null);

  const reload = useCallback(async () => {
    setLoading(true);
    try {
      const loaded = await invoke<VocabularyTerm[]>('get_custom_vocabulary');
      setTerms(loaded ?? []);
      setLoadError(null);
      setStatus(null);
    } catch (error) {
      setLoadError(reportAppError(error, { command: 'get_custom_vocabulary' }));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void reload();
  }, [reload]);

  const persist = useCallback(async (next: VocabularyTerm[]) => {
    setSaving(true);
    setSaveError(null);
    let result: SaveResult;
    try {
      result = await invoke<SaveResult>('save_custom_vocabulary', { terms: next });
    } catch (error) {
      setSaveError(reportAppError(error, { command: 'save_custom_vocabulary' }));
      setStatus('Could not confirm the save. Your draft is still available.');
      setSaving(false);
      return false;
    }
    try {
      const loaded = await invoke<VocabularyTerm[]>('get_custom_vocabulary');
      setTerms(loaded ?? []);
      setLoadError(null);
      setStatus(
        result.rejected > 0
          ? `Saved ${result.stored}. ${result.rejected} could not be used — a term needs at least two characters and must not repeat one you already have.`
          : `Saved ${result.stored} ${result.stored === 1 ? 'term' : 'terms'}.`
      );
    } catch (error) {
      setLoadError(reportAppError(error, { command: 'get_custom_vocabulary' }));
      setStatus(
        `Saved ${result.stored} terms, but the updated list could not be loaded. Refresh the list before making more changes.`
      );
    } finally {
      setSaving(false);
    }
    return true;
  }, []);

  const addTerm = useCallback(async () => {
    const term = draft.trim();
    if (!term || loading || saving || loadError) return;
    const pronunciations = soundsLike
      .split(',')
      .map((s) => s.trim())
      .filter(Boolean);
    const ok = await persist([...terms, { term, sounds_like: pronunciations }]);
    if (ok) {
      setDraft('');
      setSoundsLike('');
    }
  }, [draft, soundsLike, terms, persist, loading, saving, loadError]);

  const removeTerm = useCallback(
    async (target: string) => {
      await persist(terms.filter((t) => t.term !== target));
    },
    [terms, persist]
  );

  return (
    <Section
      title="Custom vocabulary"
      description="Names, acronyms and jargon this meeting's transcription should expect. Terms are sent to your transcription provider, and only change what is heard from now on — they cannot correct words already transcribed."
    >
      <div className="flex flex-wrap items-end gap-2">
        <label className="flex flex-col gap-1 text-xs">
          <span style={{ color: 'var(--lumen-text-secondary)' }}>Term</span>
          <input
            value={draft}
            onChange={(e) => setDraft(e.target.value.slice(0, 64))}
            onKeyDown={(e) => {
              if (e.key === 'Enter') void addTerm();
            }}
            placeholder="Northwind Traders"
            aria-label="Vocabulary term"
            className="rounded-lg px-2 py-1 text-sm"
            style={{
              background: 'var(--lumen-glass-fill)',
              color: 'var(--lumen-text-primary)',
            }}
          />
        </label>
        <label className="flex flex-col gap-1 text-xs">
          <span style={{ color: 'var(--lumen-text-secondary)' }}>
            Sounds like <span style={{ opacity: 0.7 }}>(optional, comma separated)</span>
          </span>
          <input
            value={soundsLike}
            onChange={(e) => setSoundsLike(e.target.value.slice(0, 200))}
            onKeyDown={(e) => {
              if (e.key === 'Enter') void addTerm();
            }}
            placeholder="north wind traders"
            aria-label="Sounds like"
            className="rounded-lg px-2 py-1 text-sm"
            style={{
              background: 'var(--lumen-glass-fill)',
              color: 'var(--lumen-text-primary)',
            }}
          />
        </label>
        <button
          type="button"
          onClick={() => void addTerm()}
          disabled={!draft.trim() || loading || saving || !!loadError}
          className="rounded-lg px-3 py-1 text-xs font-medium lumen-interactive-hover disabled:opacity-40"
          style={{ color: 'var(--lumen-text-primary)' }}
        >
          Add term
        </button>
      </div>

      {saveError && <ErrorNotice key={saveError.reference} error={saveError} />}
      {loadError && (
        <ErrorNotice
          key={loadError.reference}
          error={loadError}
          title="Could not load vocabulary"
          onRetry={() => void reload()}
          retryLabel="Refresh vocabulary"
          busy={loading || saving}
        />
      )}
      {status ? (
        <output className="block text-xs" style={{ color: 'var(--lumen-text-secondary)' }}>
          {status}
        </output>
      ) : null}

      {loading || loadError ? null : terms.length === 0 ? (
        <p className="text-xs" style={{ color: 'var(--lumen-text-tertiary)' }}>
          No terms yet. Words you add here are the ones transcription most often gets wrong —
          product names, colleagues, and internal acronyms.
        </p>
      ) : (
        <ul className="flex flex-wrap gap-2" aria-label="Vocabulary terms">
          {terms.map((entry) => (
            <li
              key={entry.term}
              className="flex items-center gap-2 rounded-lg px-2 py-1 text-xs"
              style={{
                background: 'var(--lumen-glass-fill)',
                color: 'var(--lumen-text-primary)',
              }}
            >
              <span>{entry.term}</span>
              {entry.sounds_like.length > 0 ? (
                <span style={{ color: 'var(--lumen-text-tertiary)' }}>
                  ≈ {entry.sounds_like.join(', ')}
                </span>
              ) : null}
              <button
                type="button"
                onClick={() => void removeTerm(entry.term)}
                disabled={loading || saving || !!loadError}
                aria-label={`Remove ${entry.term}`}
                style={{ color: 'var(--lumen-text-secondary)' }}
              >
                ×
              </button>
            </li>
          ))}
        </ul>
      )}
    </Section>
  );
}
