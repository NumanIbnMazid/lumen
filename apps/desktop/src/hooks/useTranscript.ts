import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useEffect, useState } from 'react';

export interface TranscriptSegment {
  id: string;
  meeting_id: string;
  start_ms: number;
  end_ms: number;
  text: string;
  language: string;
  /** Set after diarization (post-recording). Null while live. */
  speaker_id?: string | null;
}

interface UseTranscriptReturn {
  segments: TranscriptSegment[];
  clear: () => void;
}

export function useTranscript(meetingId: string | null): UseTranscriptReturn {
  const [segments, setSegments] = useState<TranscriptSegment[]>([]);

  useEffect(() => {
    if (!meetingId) {
      setSegments([]);
      return;
    }

    // Track effect lifecycle. If the cleanup fires before listen() resolves,
    // we set `cancelled = true` so the resolved unlisten is invoked
    // immediately instead of being stored — preventing duplicate listeners
    // under React StrictMode (which runs effects twice in dev).
    let cancelled = false;
    let unlisten: (() => void) | null = null;
    const seenIds = new Set<string>();

    invoke<TranscriptSegment[]>('get_transcript_segments', { meetingId })
      .then((rows) => {
        if (cancelled) return;
        for (const r of rows) seenIds.add(r.id);
        setSegments(rows);
      })
      .catch(() => {});

    listen<TranscriptSegment>('transcript-segment', (event) => {
      if (cancelled || event.payload.meeting_id !== meetingId) return;
      if (seenIds.has(event.payload.id)) return;
      seenIds.add(event.payload.id);
      setSegments((prev) => [...prev, event.payload]);
    }).then((fn) => {
      if (cancelled) {
        fn();
      } else {
        unlisten = fn;
      }
    });

    return () => {
      cancelled = true;
      unlisten?.();
      unlisten = null;
    };
  }, [meetingId]);

  return {
    segments,
    clear: () => setSegments([]),
  };
}
