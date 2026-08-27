import { type FormEvent, useState } from 'react';
import { type Folder, useMeetingTags, useOrganisation } from '../hooks/useOrganisation.js';

/**
 * File one meeting: put it in a folder, and tag it (LUM-0258).
 *
 * This is where tags come from. There is deliberately no separate "manage tags"
 * screen to visit first — typing a name here creates the tag if it is new and
 * reuses it if it is not, because a filing system nobody fills in is the normal
 * way these features die.
 */

interface Props {
  meetingId: string | null;
  /** The folder this meeting is currently in, if the caller knows it. */
  currentFolderId?: string | null;
}

export function MeetingOrganisation({ meetingId, currentFolderId = null }: Props) {
  const { folders, reload: reloadLibrary } = useOrganisation();
  const { tags, addTag, removeTag, setFolder } = useMeetingTags(meetingId);
  const [draft, setDraft] = useState('');
  const [folderId, setFolderId] = useState<string>(currentFolderId ?? '');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  if (!meetingId) return null;

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    const name = draft.trim();
    if (!name || busy) return;
    setBusy(true);
    setError(null);
    try {
      await addTag(name);
      setDraft('');
      // The filter bar reads the library-wide list, so a brand-new tag has to
      // reach it or it cannot be filtered by until the next reload.
      await reloadLibrary();
    } catch {
      setError('That tag name cannot be used.');
    } finally {
      setBusy(false);
    }
  };

  const chooseFolder = async (next: string) => {
    setFolderId(next);
    try {
      await setFolder(next === '' ? null : next);
    } catch {
      setError('Could not move this meeting.');
    }
  };

  return (
    <div className="flex flex-wrap items-center gap-2 text-xs">
      {folders.length > 0 && (
        <label
          className="inline-flex items-center gap-2"
          style={{ color: 'var(--lumen-text-tertiary)' }}
        >
          Folder
          <select
            value={folderId}
            onChange={(e) => void chooseFolder(e.target.value)}
            aria-label="Folder"
            className="glass-input rounded-lg px-2 py-1 text-xs outline-none focus:glass-input-focus"
            style={{ color: 'var(--lumen-text-primary)' }}
          >
            <option value="">No folder</option>
            {folders.map((folder: Folder) => (
              <option key={folder.id} value={folder.id}>
                {folder.name}
              </option>
            ))}
          </select>
        </label>
      )}

      {tags.map((tag) => (
        <span
          key={tag.id}
          className="inline-flex items-center gap-1 rounded-full px-2 py-0.5"
          style={{
            background: 'var(--lumen-glass-border)',
            color: 'var(--lumen-text-secondary)',
          }}
        >
          {tag.name}
          <button
            type="button"
            onClick={() => void removeTag(tag.id)}
            aria-label={`Remove tag ${tag.name}`}
            style={{ color: 'var(--lumen-text-muted)' }}
          >
            ×
          </button>
        </span>
      ))}

      <form onSubmit={submit} className="inline-flex items-center gap-1">
        <input
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
          placeholder="Add a tag"
          aria-label="Add a tag"
          maxLength={60}
          className="glass-input w-28 rounded-lg px-2 py-1 text-xs outline-none focus:glass-input-focus"
          style={{ color: 'var(--lumen-text-primary)' }}
        />
        {draft.trim() ? (
          <button
            type="submit"
            disabled={busy}
            className="rounded-lg px-2 py-1 font-medium lumen-interactive-hover disabled:opacity-40"
            style={{ color: 'var(--lumen-text-secondary)' }}
          >
            Add
          </button>
        ) : null}
      </form>

      {error ? <output style={{ color: 'var(--lumen-text-muted)' }}>{error}</output> : null}
    </div>
  );
}
