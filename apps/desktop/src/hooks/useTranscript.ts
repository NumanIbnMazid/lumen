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
    const normalizeMs = (snakeMs: number | undefined, camelMs: number | undefined): number => {
      const a = Number(snakeMs);
      const b = Number(camelMs);
      const aOk = Number.isFinite(a) && a >= 0;
      const bOk = Number.isFinite(b) && b >= 0;
      if (aOk && bOk) {
        // Post-processing payloads sometimes include one timestamp field as 0; keep the non-zero twin.
        if (a === 0 && b > 0) return b;
        if (b === 0 && a > 0) return a;
        return Math.max(a, b);
      }
      if (aOk) return a;
      if (bOk) return b;
      return 0;
    };
    const normalize = (segment: TranscriptSegment): TranscriptSegment => ({
      ...segment,
      meeting_id: segment.meeting_id ?? segment.meetingId ?? '',
      start_ms: normalizeMs(segment.start_ms, segment.startMs),
      end_ms: normalizeMs(segment.end_ms, segment.endMs),
      speaker_id: segment.speaker_id ?? segment.speakerId ?? null,
      speaker_updated_at: segment.speaker_updated_at ?? segment.speakerUpdatedAt ?? null,
      speaker_update_reason: segment.speaker_update_reason ?? segment.speakerUpdateReason ?? null,
      language: segment.language ?? null,
    });

    const sameSegment = (a: TranscriptSegment, b: TranscriptSegment): boolean =>
      a.id === b.id &&
      a.meeting_id === b.meeting_id &&
      a.start_ms === b.start_ms &&
      a.end_ms === b.end_ms &&
      a.text === b.text &&
      a.language === b.language &&
      (a.speaker_id ?? null) === (b.speaker_id ?? null) &&
      (a.speaker_updated_at ?? null) === (b.speaker_updated_at ?? null) &&
      (a.speaker_update_reason ?? null) === (b.speaker_update_reason ?? null);

    const applySnapshot = (rows: TranscriptSegment[]) => {
      const normalized = rows.map(normalize);
      seenIds.clear();
      for (const row of normalized) seenIds.add(row.id);
      setSegments((prev) => {
        if (prev.length !== normalized.length) return normalized;
        for (let i = 0; i < normalized.length; i++) {
          const next = normalized[i];
          const cur = prev[i];
          if (!next || !cur || !sameSegment(cur, next)) return normalized;
        }
        return prev;
      });
    };

    invoke<TranscriptSegment[]>('get_transcript_segments', { meeting_id: meetingId, meetingId })
      .then((rows) => {
        if (cancelled) return;
        applySnapshot(rows);
      })
      .catch(() => {});

    // Some windows (notably secondary WebviewWindows) can miss live Tauri
    // events intermittently. Polling the DB keeps transcript UI live even when
    // an event was dropped.
    const pollTimer = setInterval(() => {
      invoke<TranscriptSegment[]>('get_transcript_segments', { meeting_id: meetingId, meetingId })
        .then((rows) => {
          if (cancelled) return;
          applySnapshot(rows);
        })
        .catch(() => {});
    }, 350);

    const refetchNow = () => {
      invoke<TranscriptSegment[]>('get_transcript_segments', { meeting_id: meetingId, meetingId })
        .then((rows) => {
          if (cancelled) return;
          applySnapshot(rows);
        })
        .catch(() => {});
    };

    const onVisible = () => {
      if (document.visibilityState === 'visible') refetchNow();
    };
    const onFocus = () => refetchNow();
    document.addEventListener('visibilitychange', onVisible);
    window.addEventListener('focus', onFocus);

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
      refetchNow();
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
      document.removeEventListener('visibilitychange', onVisible);
      window.removeEventListener('focus', onFocus);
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
