import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useEffect, useState } from 'react';

export interface TranscriptSegment {
  id: string;
  meeting_id: string;
  meetingId?: string;
  start_ms: number;
  startMs?: number;
  end_ms: number;
  endMs?: number;
  text: string;
  language: string | null;
  /** Set after diarization (post-recording). Null while live. */
  speaker_id?: string | null;
  speakerId?: string | null;
  speaker_updated_at?: number | null;
  speakerUpdatedAt?: number | null;
  speaker_update_reason?: string | null;
  speakerUpdateReason?: string | null;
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
    let unlistenPartial: (() => void) | null = null;
    let unlistenSpeakerUpdated: (() => void) | null = null;
    const seenIds = new Set<string>();
    const partialId = `partial:${meetingId}`;
    const normalize = (segment: TranscriptSegment): TranscriptSegment => ({
      ...segment,
      meeting_id: segment.meeting_id ?? segment.meetingId ?? '',
      start_ms: segment.start_ms ?? segment.startMs ?? 0,
      end_ms: segment.end_ms ?? segment.endMs ?? 0,
      speaker_id: segment.speaker_id ?? segment.speakerId ?? null,
      speaker_updated_at: segment.speaker_updated_at ?? segment.speakerUpdatedAt ?? null,
      speaker_update_reason: segment.speaker_update_reason ?? segment.speakerUpdateReason ?? null,
      language: segment.language ?? null,
    });

    invoke<TranscriptSegment[]>('get_transcript_segments', { meeting_id: meetingId, meetingId })
      .then((rows) => {
        if (cancelled) return;
        const normalized = rows.map(normalize);
        for (const r of normalized) seenIds.add(r.id);
        setSegments(normalized);
      })
      .catch(() => {});

    // Some windows (notably secondary WebviewWindows) can miss live Tauri
    // events intermittently. Polling the DB keeps transcript UI live even when
    // an event was dropped.
    const pollTimer = setInterval(() => {
      invoke<TranscriptSegment[]>('get_transcript_segments', { meeting_id: meetingId, meetingId })
        .then((rows) => {
          if (cancelled) return;
          const normalized = rows.map(normalize);
          const additions = normalized.filter((r) => !seenIds.has(r.id));
          if (additions.length === 0) return;
          for (const row of additions) seenIds.add(row.id);
          setSegments((prev) => [...prev, ...additions]);
        })
        .catch(() => {});
    }, 350);

    listen<TranscriptSegment>('transcript-segment', (event) => {
      const payload = normalize(event.payload);
      if (cancelled || payload.meeting_id !== meetingId) return;
      if (seenIds.has(payload.id)) return;
      seenIds.add(payload.id);
      setSegments((prev) => [...prev.filter((s) => s.id !== partialId), payload]);
    }).then((fn) => {
      if (cancelled) {
        fn();
      } else {
        unlisten = fn;
      }
    });

    listen<TranscriptSegment>('transcript-partial', (event) => {
      const payload = normalize(event.payload);
      if (cancelled || payload.meeting_id !== meetingId) return;
      setSegments((prev) => {
        const stable = prev.filter((s) => s.id !== partialId);
        return [...stable, { ...payload, id: partialId }];
      });
    }).then((fn) => {
      if (cancelled) {
        fn();
      } else {
        unlistenPartial = fn;
      }
    });

    listen<string>('speaker-updated', ({ payload }) => {
      if (cancelled || payload !== meetingId) return;
      invoke<TranscriptSegment[]>('get_transcript_segments', { meeting_id: meetingId, meetingId })
        .then((rows) => {
          if (cancelled) return;
          const normalized = rows.map(normalize);
          seenIds.clear();
          for (const row of normalized) seenIds.add(row.id);
          setSegments(normalized);
        })
        .catch(() => {});
    }).then((fn) => {
      if (cancelled) {
        fn();
      } else {
        unlistenSpeakerUpdated = fn;
      }
    });

    return () => {
      cancelled = true;
      clearInterval(pollTimer);
      unlisten?.();
      unlistenPartial?.();
      unlistenSpeakerUpdated?.();
      unlisten = null;
      unlistenPartial = null;
      unlistenSpeakerUpdated = null;
    };
  }, [meetingId]);

  return {
    segments,
    clear: () => setSegments([]),
  };
}
