import { invoke } from '@tauri-apps/api/core';
import { useCallback, useEffect, useState } from 'react';

export interface NoteRow {
  id: string;
  meetingId: string;
  timestampMs: number;
  transcriptSegmentId: string | null;
  text: string;
  createdAt: number;
  updatedAt: number;
}

export function useMargins(meetingId: string | undefined | null) {
  const [notes, setNotes] = useState<NoteRow[]>([]);
  const [loading, setLoading] = useState(true);

  const load = useCallback(async () => {
    if (!meetingId) {
      setLoading(false);
      return;
    }
    setLoading(true);
    try {
      const rows = await invoke<NoteRow[]>('list_notes', { meetingId });
      setNotes(rows);
    } catch {
      // ignore
    } finally {
      setLoading(false);
    }
  }, [meetingId]);

  useEffect(() => {
    void load();
  }, [load]);

  const addNote = useCallback(
    async (text: string, timestampMs: number): Promise<NoteRow | null> => {
      if (!meetingId) return null;
      try {
        const note = await invoke<NoteRow>('add_note', { meetingId, text, timestampMs });
        setNotes((prev) => [...prev, note]);
        return note;
      } catch {
        return null;
      }
    },
    [meetingId]
  );

  const updateNote = useCallback(async (id: string, text: string) => {
    try {
      await invoke('update_note', { id, text });
      setNotes((prev) =>
        prev.map((n) => (n.id === id ? { ...n, text, updatedAt: Date.now() } : n))
      );
    } catch {
      // ignore
    }
  }, []);

  const deleteNote = useCallback(async (id: string) => {
    try {
      await invoke('delete_note', { id });
      setNotes((prev) => prev.filter((n) => n.id !== id));
    } catch {
      // ignore
    }
  }, []);

  return { notes, loading, addNote, updateNote, deleteNote };
}
