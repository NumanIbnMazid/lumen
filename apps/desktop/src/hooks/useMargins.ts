import { useCallback, useEffect, useState } from 'react';
import { invokeWithFeedback } from '../lib/invokeWithFeedback.js';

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
      const r = await invokeWithFeedback<NoteRow[]>('list_notes', { meetingId });
      if (r.ok) setNotes(r.data);
      else setNotes([]);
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
      const added = await invokeWithFeedback<NoteRow>('add_note', { meetingId, text, timestampMs });
      if (!added.ok) return null;
      setNotes((prev) => [...prev, added.data]);
      return added.data;
    },
    [meetingId]
  );

  const updateNote = useCallback(async (id: string, text: string) => {
    const r = await invokeWithFeedback<void>('update_note', { id, text });
    if (!r.ok) return;
    setNotes((prev) => prev.map((n) => (n.id === id ? { ...n, text, updatedAt: Date.now() } : n)));
  }, []);

  const deleteNote = useCallback(async (id: string) => {
    const r = await invokeWithFeedback<void>('delete_note', { id });
    if (!r.ok) return;
    setNotes((prev) => prev.filter((n) => n.id !== id));
  }, []);

  return { notes, loading, addNote, updateNote, deleteNote };
}
