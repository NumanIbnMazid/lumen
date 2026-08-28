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

/** Sentinel select value that opens the "name a new folder" affordance. */
const NEW_FOLDER = '__new__';

export function MeetingOrganisation({ meetingId, currentFolderId = null }: Props) {
  const { folders, createFolder, reload: reloadLibrary } = useOrganisation();
  const { tags, addTag, removeTag, setFolder } = useMeetingTags(meetingId);
  const [draft, setDraft] = useState('');
  const [folderId, setFolderId] = useState<string>(currentFolderId ?? '');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [newFolderName, setNewFolderName] = useState('');
  const [creatingFolder, setCreatingFolder] = useState(false);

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
    if (next === NEW_FOLDER) {
      setCreatingFolder(true);
      return;
    }
    setFolderId(next);
    try {
      await setFolder(next === '' ? null : next);
    } catch {
      setError('Could not move this meeting.');
    }
  };

  const submitNewFolder = async (event: FormEvent) => {
    event.preventDefault();
    const name = newFolderName.trim();
    if (!name || busy) return;
    setBusy(true);
    setError(null);
    try {
      const folder = await createFolder(name);
      setNewFolderName('');
      setCreatingFolder(false);
      await chooseFolder(folder.id);
    } catch {
      setError('That folder name cannot be used.');
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="flex flex-wrap items-center gap-2 text-xs">
      {/* The select is always here, even with zero folders, because it is also
          the only place a first folder can be created — a picker that stays
          hidden until a folder already exists can never produce one. */}
      <label
        className="inline-flex items-center gap-2"
        style={{ color: 'var(--lumen-text-tertiary)' }}
      >
        Folder
        <select
          value={creatingFolder ? NEW_FOLDER : folderId}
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
          <option value={NEW_FOLDER}>+ New folder…</option>
        </select>
      </label>

      {creatingFolder ? (
        <form onSubmit={submitNewFolder} className="inline-flex items-center gap-1">
          <input
            // biome-ignore lint/a11y/noAutofocus: user chose "New folder…", focus is expected
            autoFocus
            value={newFolderName}
            onChange={(e) => setNewFolderName(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Escape') {
                setCreatingFolder(false);
                setNewFolderName('');
              }
            }}
            placeholder="Folder name"
            aria-label="New folder name"
            maxLength={60}
            className="glass-input w-28 rounded-lg px-2 py-1 text-xs outline-none focus:glass-input-focus"
            style={{ color: 'var(--lumen-text-primary)' }}
          />
          <button
            type="submit"
            disabled={busy || !newFolderName.trim()}
            className="rounded-lg px-2 py-1 font-medium lumen-interactive-hover disabled:opacity-40"
            style={{ color: 'var(--lumen-text-secondary)' }}
          >
            Create
          </button>
          <button
            type="button"
            onClick={() => {
              setCreatingFolder(false);
              setNewFolderName('');
            }}
            className="rounded-lg px-2 py-1 font-medium lumen-interactive-hover"
            style={{ color: 'var(--lumen-text-muted)' }}
          >
            Cancel
          </button>
        </form>
      ) : null}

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
