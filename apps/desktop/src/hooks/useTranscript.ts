import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useEffect, useRef, useState } from 'react';
import {
  applyPartialUpdate,
  highestCursorMs,
  mergeTranscriptDelta,
  normalizeSegment,
  rowCursorMs,
  segmentsEqual,
} from '../lib/transcriptCursor.js';
import { makePartialCoalescer } from '../lib/transcriptPartialCoalescer.js';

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
  /** Server-side `now_ms()` at insert. Used as a cursor for incremental polling. */
  created_at?: number;
  createdAt?: number;
}

interface UseTranscriptReturn {
  segments: TranscriptSegment[];
  clear: () => void;
}

/**
 * `useTranscript(meetingId, options)` — subscribe to a meeting's transcript.
 *
 * The hook listens for `transcript-segment`, `transcript-partial`, and
 * `speaker-updated` events. It also runs an **adaptive** safety-net poll
 * (some windows occasionally miss live Tauri events). The poll interval is
 * tied to whether this meeting is the one currently being recorded:
 *
 *   - `isActive: true`  → poll every 500 ms (Pulse / Echo while live).
 *   - `isActive: false` → poll every 5000 ms (post-meeting batch transcript
 *     can land minutes after recording stops; we still refetch on focus and
 *     visibility, so 5 s is just a long-tail fallback).
 *
 * **Important on long sessions**: the polling path is **incremental** —
 * after the initial snapshot we only fetch rows whose `created_at` or
 * `speaker_updated_at` is greater than the high-water-mark cursor. This
 * avoids the historical "every poll re-reads the entire transcript"
 * pattern, which on Windows starved the global SQLite mutex and froze
 * Speechmatics flushes during long recordings (briefs/0012).
 *
 * Polling is also suspended whenever the page is not visible.
 */
export function useTranscript(
  meetingId: string | null,
  options?: {
    isActive?: boolean /** Refetch full transcript after a cloud sync tick (cross-device). */;
    cloudLastSyncedAtUnixMs?: number | null;
  }
): UseTranscriptReturn {
  const [segments, setSegments] = useState<TranscriptSegment[]>([]);
  const isActive = options?.isActive ?? false;
  const cloudLastSyncedAtUnixMs = options?.cloudLastSyncedAtUnixMs ?? null;
  // Cursor refs survive React StrictMode double-effect and concurrent
  // polls without resetting the high-water mark.
  const cursorRef = useRef<number>(0);
  const seenIdsRef = useRef<Set<string>>(new Set());

  useEffect(() => {
    if (!meetingId) {
      setSegments([]);
      cursorRef.current = 0;
      seenIdsRef.current = new Set();
      return;
    }

    let cancelled = false;
    let unlisten: (() => void) | null = null;
    let unlistenPartial: (() => void) | null = null;
    let unlistenSpeakerUpdated: (() => void) | null = null;
    let unlistenDocsUpdated: (() => void) | null = null;
    const partialId = `partial:${meetingId}`;

    // Reset cursor on every new meeting id.
    cursorRef.current = 0;
    seenIdsRef.current = new Set();

    const applySnapshot = (rows: TranscriptSegment[]) => {
      const normalized = rows.map(normalizeSegment);
      for (const row of normalized) seenIdsRef.current.add(row.id);
      cursorRef.current = highestCursorMs(normalized);
      setSegments((prev) => {
        if (prev.length !== normalized.length) return normalized;
        for (let i = 0; i < normalized.length; i++) {
          const next = normalized[i];
          const cur = prev[i];
          if (!next || !cur || !segmentsEqual(cur, next)) return normalized;
        }
        return prev;
      });
    };

    const applyDelta = (rows: TranscriptSegment[]) => {
      if (rows.length === 0) return;
      const normalized = rows.map(normalizeSegment);
      // Advance the cursor monotonically from the rows we actually accept.
      // We keep `seenIds` as a secondary guard in case `created_at` ever
      // collides with a partial we already merged via the event channel.
      let nextCursor = cursorRef.current;
      for (const row of normalized) {
        const c = rowCursorMs(row);
        if (c > nextCursor) nextCursor = c;
        seenIdsRef.current.add(row.id);
      }
      cursorRef.current = nextCursor;
      setSegments((prev) => mergeTranscriptDelta(prev, normalized));
    };

    invoke<TranscriptSegment[]>('get_transcript_segments', { meeting_id: meetingId, meetingId })
      .then((rows) => {
        if (cancelled) return;
        applySnapshot(rows);
      })
      .catch(() => {});

    // Safety-net poll — events are the primary path. Delta cursor keeps
    // each poll cheap regardless of transcript length.
    const intervalMs = isActive ? 500 : 5000;
    const pollDelta = () => {
      if (cancelled || document.visibilityState !== 'visible') return;
      invoke<TranscriptSegment[]>('get_transcript_segments_since', {
        meeting_id: meetingId,
        meetingId,
        cursor_ms: cursorRef.current,
        cursorMs: cursorRef.current,
      })
        .then((rows) => {
          if (cancelled) return;
          applyDelta(rows);
        })
        .catch(() => {});
    };
    let pollTimer: ReturnType<typeof setInterval> | null = null;
    const stopPolling = () => {
      if (!pollTimer) return;
      clearInterval(pollTimer);
      pollTimer = null;
    };
    const startPolling = () => {
      if (pollTimer || document.visibilityState !== 'visible') return;
      pollTimer = setInterval(pollDelta, intervalMs);
    };
    startPolling();

    const refetchSnapshotNow = () => {
      invoke<TranscriptSegment[]>('get_transcript_segments', { meeting_id: meetingId, meetingId })
        .then((rows) => {
          if (cancelled) return;
          applySnapshot(rows);
        })
        .catch(() => {});
    };

    // Visibility / focus refetch the full snapshot — these are rare events,
    // and the full read is the simplest way to reconcile after the page
    // was hidden for a while (delta query would still work, but the cost
    // savings don't matter on a one-shot recovery path).
    const onVisible = () => {
      if (document.visibilityState === 'visible') {
        refetchSnapshotNow();
        startPolling();
      } else {
        stopPolling();
      }
    };
    const onFocus = () => refetchSnapshotNow();
    document.addEventListener('visibilitychange', onVisible);
    window.addEventListener('focus', onFocus);

    listen<TranscriptSegment>('transcript-segment', (event) => {
      const payload = normalizeSegment(event.payload);
      if (cancelled || payload.meeting_id !== meetingId) return;
      if (seenIdsRef.current.has(payload.id)) return;
      seenIdsRef.current.add(payload.id);
      const cursor = rowCursorMs(payload);
      if (cursor > cursorRef.current) cursorRef.current = cursor;
      setSegments((prev) => [...prev.filter((s) => s.id !== partialId), payload]);
    }).then((fn) => {
      if (cancelled) {
        fn();
      } else {
        unlisten = fn;
      }
    });

    // Speechmatics partials arrive every ~100–200 ms while a sentence is
    // forming. Without coalescing, each one becomes its own React commit
    // and the last line visibly flickers on Windows WebView2 as the text
    // node is swapped many times per heartbeat. A rAF-batched latest-wins
    // applier collapses every burst into one commit per frame (≤ 60 Hz),
    // which is indistinguishable from "instant" to the user but eliminates
    // the redraw storm.
    // `applyPartialUpdate` attributes the partial to the most recent
    // labelled segment when Speechmatics's partial channel arrives
    // without diarization (it usually does), so the in-flight text
    // grows under the current speaker's bubble instead of flashing up
    // as a generic "Speaker" sentence. See `inheritSpeakerForPartial`
    // in `lib/transcriptCursor.ts` for the rationale.
    const applyPartial = (payload: TranscriptSegment) => {
      if (payload.meeting_id !== meetingId) return;
      setSegments((prev) => applyPartialUpdate(prev, payload, partialId));
    };
    const partialCoalescer = makePartialCoalescer<TranscriptSegment>({ apply: applyPartial });

    listen<TranscriptSegment>('transcript-partial', (event) => {
      const payload = normalizeSegment(event.payload);
      if (cancelled || payload.meeting_id !== meetingId) return;
      if (seenIdsRef.current.has(payload.id)) return;
      partialCoalescer.enqueue(payload);
    }).then((fn) => {
      if (cancelled) {
        fn();
      } else {
        unlistenPartial = fn;
      }
    });

    listen<string>('speaker-updated', ({ payload }) => {
      if (cancelled || payload !== meetingId) return;
      // Speaker changes patch existing rows; a delta poll catches them
      // because the backend includes rows whose `speaker_updated_at`
      // advanced. No full snapshot needed.
      pollDelta();
    }).then((fn) => {
      if (cancelled) {
        fn();
      } else {
        unlistenSpeakerUpdated = fn;
      }
    });

    listen<{ meetingIds: string[] }>('transcript-documents-updated', ({ payload }) => {
      if (cancelled || !meetingId) return;
      if (!payload.meetingIds.includes(meetingId)) return;
      refetchSnapshotNow();
    }).then((fn) => {
      if (cancelled) {
        fn();
      } else {
        unlistenDocsUpdated = fn;
      }
    });

    return () => {
      cancelled = true;
      stopPolling();
      document.removeEventListener('visibilitychange', onVisible);
      window.removeEventListener('focus', onFocus);
      partialCoalescer.cancel();
      unlisten?.();
      unlistenPartial?.();
      unlistenSpeakerUpdated?.();
      unlistenDocsUpdated?.();
      unlisten = null;
      unlistenPartial = null;
      unlistenSpeakerUpdated = null;
      unlistenDocsUpdated = null;
    };
  }, [meetingId, isActive]);

  // Cross-device: remote `transcript_document` pulls rebuild segments with historical
  // `created_at` values. Delta polling (`get_transcript_segments_since`) can miss them when
  // the local cursor already advanced — refetch the full snapshot after each successful sync.
  const lastCloudSyncRef = useRef<number | null>(null);
  useEffect(() => {
    if (!meetingId || isActive) return;
    const at = cloudLastSyncedAtUnixMs;
    if (at == null || at <= 0) return;
    if (lastCloudSyncRef.current === at) return;
    lastCloudSyncRef.current = at;
    let cancelled = false;
    invoke<TranscriptSegment[]>('get_transcript_segments', { meeting_id: meetingId, meetingId })
      .then((rows) => {
        if (cancelled) return;
        const normalized = rows.map(normalizeSegment);
        for (const row of normalized) seenIdsRef.current.add(row.id);
        cursorRef.current = highestCursorMs(normalized);
        setSegments((prev) => {
          if (prev.length !== normalized.length) return normalized;
          for (let i = 0; i < normalized.length; i++) {
            const next = normalized[i];
            const cur = prev[i];
            if (!next || !cur || !segmentsEqual(cur, next)) return normalized;
          }
          return prev;
        });
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [meetingId, isActive, cloudLastSyncedAtUnixMs]);

  return {
    segments,
    clear: () => {
      setSegments([]);
      cursorRef.current = 0;
      seenIdsRef.current = new Set();
    },
  };
}
