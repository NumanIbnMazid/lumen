import { invoke } from '@tauri-apps/api/core';
import { useCallback, useEffect, useState } from 'react';

/**
 * Add a mis-transcribed word to the vocabulary straight from the transcript
 * (LUM-0251).
 *
 * This is the half of the feature that makes the other half worth having. A
 * settings page nobody fills in stays empty; a library grows when the moment you
 * notice a wrong word is also the moment you can fix it.
 *
 * It deliberately does **not** claim to correct the transcript. Adding a term
 * changes what the recogniser expects from here on — it cannot go back and
 * re-hear what was already said, and saying otherwise would be a lie the reader
 * would discover later.
 */

/** Terms are single names or short phrases, not pasted paragraphs. */
const MAX_SELECTION_CHARS = 64;

export function selectionIsUsableAsTerm(raw: string): boolean {
  const collapsed = raw.trim().replace(/\s+/g, ' ');
  if (collapsed.length < 2 || collapsed.length > MAX_SELECTION_CHARS) return false;
  // A selection with no letter or digit biases nothing.
  return /[\p{L}\p{N}]/u.test(collapsed);
}

export function normalizeSelection(raw: string): string {
  return raw.trim().replace(/\s+/g, ' ');
}

export function AddSelectionToVocabulary() {
  const [selection, setSelection] = useState('');
  const [note, setNote] = useState<string | null>(null);

  useEffect(() => {
    const onSelectionChange = () => {
      const text = window.getSelection()?.toString() ?? '';
      setSelection(selectionIsUsableAsTerm(text) ? normalizeSelection(text) : '');
      setNote(null);
    };
    document.addEventListener('selectionchange', onSelectionChange);
    return () => document.removeEventListener('selectionchange', onSelectionChange);
  }, []);

  const add = useCallback(async () => {
    if (!selection) return;
    try {
      const added = await invoke<boolean>('add_custom_vocabulary_term', { term: selection });
      setNote(
        added
          ? `Added “${selection}”. It will be expected from the next recording on — this does not change words already transcribed.`
          : `“${selection}” is already in your vocabulary.`
      );
    } catch {
      setNote('Could not add that term.');
    }
  }, [selection]);

  if (!selection && !note) return null;

  return (
    <div className="flex flex-wrap items-center gap-2 text-xs">
      {selection ? (
        <button
          type="button"
          onClick={() => void add()}
          aria-label={`Add ${selection} to vocabulary`}
          className="rounded-lg px-2 py-1 font-medium lumen-interactive-hover"
          style={{ color: 'var(--lumen-text-primary)' }}
        >
          Add “{selection}” to vocabulary
        </button>
      ) : null}
      {note ? (
        <output className="block" style={{ color: 'var(--lumen-text-secondary)' }}>
          {note}
        </output>
      ) : null}
    </div>
  );
}
