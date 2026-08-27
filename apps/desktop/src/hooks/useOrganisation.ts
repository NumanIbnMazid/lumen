import { invoke } from '@tauri-apps/api/core';
import { useCallback, useEffect, useState } from 'react';

/**
 * Folders and tags for the meeting library (LUM-0258).
 *
 * Kept as one hook because the two are almost always needed together — the
 * filter bar shows both, and the detail page assigns both — and splitting them
 * would mean two loads and two loading states for one piece of UI.
 */

export interface Folder {
  id: string;
  name: string;
  createdAt: number;
}

export interface Tag {
  id: string;
  name: string;
  color: string | null;
  createdAt: number;
}

export function useOrganisation() {
  const [folders, setFolders] = useState<Folder[]>([]);
  const [tags, setTags] = useState<Tag[]>([]);
  const [loading, setLoading] = useState(true);

  const reload = useCallback(async () => {
    try {
      const [nextFolders, nextTags] = await Promise.all([
        invoke<Folder[]>('list_folders'),
        invoke<Tag[]>('list_tags'),
      ]);
      setFolders(nextFolders ?? []);
      setTags(nextTags ?? []);
    } catch {
      // A library that cannot list its folders is still a usable library — the
      // filter bar simply offers nothing rather than the page failing to render.
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void reload();
  }, [reload]);

  const createFolder = useCallback(
    async (name: string) => {
      const folder = await invoke<Folder>('create_folder', { name });
      await reload();
      return folder;
    },
    [reload]
  );

  const deleteFolder = useCallback(
    async (id: string) => {
      await invoke<void>('delete_folder', { id });
      await reload();
    },
    [reload]
  );

  const deleteTag = useCallback(
    async (id: string) => {
      await invoke<void>('delete_tag', { id });
      await reload();
    },
    [reload]
  );

  return { folders, tags, loading, reload, createFolder, deleteFolder, deleteTag };
}

/** The tags on one meeting, with add and remove. */
export function useMeetingTags(meetingId: string | null) {
  const [tags, setTags] = useState<Tag[]>([]);

  const reload = useCallback(async () => {
    if (!meetingId) {
      setTags([]);
      return;
    }
    try {
      setTags((await invoke<Tag[]>('tags_for_meeting', { meetingId })) ?? []);
    } catch {
      setTags([]);
    }
  }, [meetingId]);

  useEffect(() => {
    void reload();
  }, [reload]);

  /** Add by name — the backend creates the tag if this is its first use. */
  const addTag = useCallback(
    async (name: string) => {
      if (!meetingId) return;
      await invoke<Tag>('tag_meeting', { meetingId, name });
      await reload();
    },
    [meetingId, reload]
  );

  const removeTag = useCallback(
    async (tagId: string) => {
      if (!meetingId) return;
      await invoke<void>('untag_meeting', { meetingId, tagId });
      await reload();
    },
    [meetingId, reload]
  );

  const setFolder = useCallback(
    async (folderId: string | null) => {
      if (!meetingId) return;
      await invoke<void>('set_meeting_folder', { meetingId, folderId });
    },
    [meetingId]
  );

  return { tags, reload, addTag, removeTag, setFolder };
}
