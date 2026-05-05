import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useEffect, useRef, useState } from 'react';

export interface TranscriptSegment {
  id: string;
  meeting_id: string;
  start_ms: number;
  end_ms: number;
  text: string;
  language: string;
}

interface UseTranscriptReturn {
  segments: TranscriptSegment[];
  clear: () => void;
}

export function useTranscript(meetingId: string | null): UseTranscriptReturn {
  const [segments, setSegments] = useState<TranscriptSegment[]>([]);
  const unlistenRef = useRef<(() => void) | null>(null);

  useEffect(() => {
    if (!meetingId) {
      setSegments([]);
      return;
    }

    // Load any already-saved segments (e.g. after a re-render).
    invoke<TranscriptSegment[]>('get_transcript_segments', { meetingId })
      .then((rows) => setSegments(rows))
      .catch(() => {});

    // Stream new segments via Tauri event.
    listen<TranscriptSegment>('transcript-segment', (event) => {
      if (event.payload.meeting_id === meetingId) {
        setSegments((prev) => [...prev, event.payload]);
      }
    }).then((unlisten) => {
      unlistenRef.current = unlisten;
    });

    return () => {
      unlistenRef.current?.();
      unlistenRef.current = null;
    };
  }, [meetingId]);

  return {
    segments,
    clear: () => setSegments([]),
  };
}
