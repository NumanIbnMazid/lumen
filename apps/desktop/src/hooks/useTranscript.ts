import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useCallback, useEffect, useSyncExternalStore } from 'react';
import { isTauriRuntime } from '../lib/tauriRuntime.js';
import {
  applyPartialUpdate,
  highestCursorMs,
  mergeTranscriptDelta,
  normalizeSegment,
  rowCursorMs,
  segmentsEqual,
} from '../lib/transcriptCursor.js';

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
 * Per-meeting transcript store. Multiple consumers of `useTranscript(meetingId)`
 * across the SessionDetail tabs (Echo, Playback, Notes…) share one snapshot and one
 * set of event subscriptions, so:
 *
 *   1. Tab swaps are instant — the new tab reads the cached snapshot synchronously;
 *      we don't re-issue `get_transcript_segments` against SQLite under the global mutex
 *      every time the user clicks a tab on a long session.
 *   2. Only one safety-net delta poll runs regardless of how many tabs render the
 *      transcript.
 *   3. The Pulse / overlay windows still get isolated stores because they live in
 *      separate webviews.
 */
interface TranscriptStore {
  meetingId: string;
  segments: TranscriptSegment[];
  /** Highest `created_at` / `speaker_updated_at` cursor seen so far. */
  cursorMs: number;
  /** Stable ids we've observed to dedupe events vs poll. */
  seenIds: Set<string>;
  subscribers: Set<() => void>;
  /** `isActive=true` (live) wins; the store keeps the fastest cadence across consumers. */
  activeRefcount: number;
  pollTimer: ReturnType<typeof setInterval> | null;
  pollIntervalMs: number | null;
  unlistens: Array<() => void>;
  /** Latched timestamp of the last cloud sync we already reconciled against. */
  lastCloudSyncRef: number | null;
  /** True once the initial snapshot fetch has returned at least once. */
  primed: boolean;
}

const stores = new Map<string, TranscriptStore>();

const EMPTY_SEGMENTS: TranscriptSegment[] = [];

function emit(store: TranscriptStore): void {
  for (const cb of store.subscribers) cb();
}

function setSegments(
  store: TranscriptStore,
  updater: (prev: TranscriptSegment[]) => TranscriptSegment[]
): void {
  const next = updater(store.segments);
  if (next === store.segments) return;
  store.segments = next;
  emit(store);
}

function applySnapshot(store: TranscriptStore, rows: TranscriptSegment[]): void {
  // Empty-result protection: any non-initial refetch that lands with `rows.length === 0`
  // is treated as a transient race (backend in mid-sync, SQLite materialiser hasn't
  // populated yet, cloud-document not pulled, etc.) and we keep the existing snapshot.
  // The old hook had per-consumer state so a bad refetch only blanked one component;
  // with the shared store, a single empty refetch would wipe the cache for every tab
  // at once and the user would see the transcript briefly flash then vanish into the
  // empty state.
  if (rows.length === 0 && store.primed && store.segments.length > 0) {
    return;
  }
  const normalized = rows.map(normalizeSegment);
  for (const row of normalized) store.seenIds.add(row.id);
  store.cursorMs = Math.max(store.cursorMs, highestCursorMs(normalized));
  setSegments(store, (prev) => {
    if (prev.length !== normalized.length) return normalized;
    for (let i = 0; i < normalized.length; i++) {
      const next = normalized[i];
      const cur = prev[i];
      if (!next || !cur || !segmentsEqual(cur, next)) return normalized;
    }
    return prev;
  });
}

function applyDelta(store: TranscriptStore, rows: TranscriptSegment[]): void {
  if (rows.length === 0) return;
  const normalized = rows.map(normalizeSegment);
  let nextCursor = store.cursorMs;
  for (const row of normalized) {
    const c = rowCursorMs(row);
    if (c > nextCursor) nextCursor = c;
    store.seenIds.add(row.id);
  }
  store.cursorMs = nextCursor;
  setSegments(store, (prev) => mergeTranscriptDelta(prev, normalized));
}

function fetchSnapshot(store: TranscriptStore): Promise<void> {
  const meetingId = store.meetingId;
  return invoke<TranscriptSegment[]>('get_transcript_segments', {
    meeting_id: meetingId,
    meetingId,
  })
    .then((rows) => {
      if (stores.get(meetingId) !== store) return;
      applySnapshot(store, rows);
      store.primed = true;
    })
    .catch(() => {
      // Backend errors here are non-fatal (e.g. transient mutex contention); the next
      // poll / event will resync. `useTranscript` consumers see an empty list briefly
      // instead of throwing.
    });
}

function pollDelta(store: TranscriptStore): void {
  if (typeof document !== 'undefined' && document.visibilityState !== 'visible') return;
  const meetingId = store.meetingId;
  invoke<TranscriptSegment[]>('get_transcript_segments_since', {
    meeting_id: meetingId,
    meetingId,
    cursor_ms: store.cursorMs,
    cursorMs: store.cursorMs,
  })
    .then((rows) => {
      if (stores.get(meetingId) !== store) return;
      applyDelta(store, rows);
    })
    .catch(() => {});
}

function applyPartial(store: TranscriptStore, payload: TranscriptSegment): void {
  const partialId = `partial:${store.meetingId}`;
  if (payload.meeting_id !== store.meetingId) return;
  setSegments(store, (prev) => applyPartialUpdate(prev, payload, partialId));
}

function setPollInterval(store: TranscriptStore, ms: number | null): void {
  if (store.pollIntervalMs === ms) return;
  store.pollIntervalMs = ms;
  if (store.pollTimer) {
    clearInterval(store.pollTimer);
    store.pollTimer = null;
  }
  if (ms != null && typeof document !== 'undefined' && document.visibilityState === 'visible') {
    store.pollTimer = setInterval(() => pollDelta(store), ms);
  }
}

function recomputePollInterval(store: TranscriptStore): void {
  if (store.subscribers.size === 0) {
    setPollInterval(store, null);
    return;
  }
  // While live (`activeRefcount > 0`) the in-memory live buffer pushes every
  // final segment via the `transcript-segment` event channel, and partials
  // are not persisted, so the poll has nothing useful to fetch in steady
  // state. We keep a slow safety-net poll while recording to recover from
  // a dropped event on Windows WebView2 under heavy load. 800 ms is a
  // middle ground: short enough that the user does not stare at a frozen
  // transcript for two seconds when a single event drops, long enough to
  // avoid pointless re-renders when the event channel is healthy.
  setPollInterval(store, store.activeRefcount > 0 ? 800 : 5000);
}

function subscribeEvents(store: TranscriptStore): void {
  if (!isTauriRuntime()) return;
  const meetingId = store.meetingId;
  const partialId = `partial:${meetingId}`;

  listen<TranscriptSegment>('transcript-segment', (event) => {
    if (stores.get(meetingId) !== store) return;
    const payload = normalizeSegment(event.payload);
    if (payload.meeting_id !== meetingId) return;
    if (store.seenIds.has(payload.id)) return;
    store.seenIds.add(payload.id);
    const cursor = rowCursorMs(payload);
    if (cursor > store.cursorMs) store.cursorMs = cursor;
    setSegments(store, (prev) => [...prev.filter((s) => s.id !== partialId), payload]);
  }).then((fn) => {
    if (stores.get(meetingId) !== store) {
      fn();
      return;
    }
    store.unlistens.push(fn);
  });

  listen<TranscriptSegment>('transcript-partial', (event) => {
    if (stores.get(meetingId) !== store) return;
    const payload = normalizeSegment(event.payload);
    if (payload.meeting_id !== meetingId) return;
    // Apply directly — no microtask / rAF indirection. Speechmatics partials
    // arrive every ~150 ms and each one is its own JS task, so there is no
    // burst to coalesce in practice. Scheduling them through rAF (the prior
    // implementation) made the live transcript visibly lag whenever the
    // active webview was not the one being painted, because background
    // WebView2 throttles rAF to ~1 Hz.
    applyPartial(store, payload);
  }).then((fn) => {
    if (stores.get(meetingId) !== store) {
      fn();
      return;
    }
    store.unlistens.push(fn);
  });

  listen<string>('speaker-updated', ({ payload }) => {
    if (stores.get(meetingId) !== store) return;
    if (payload !== meetingId) return;
    pollDelta(store);
  }).then((fn) => {
    if (stores.get(meetingId) !== store) {
      fn();
      return;
    }
    store.unlistens.push(fn);
  });

  listen<{ meetingIds: string[] }>('transcript-documents-updated', ({ payload }) => {
    if (stores.get(meetingId) !== store) return;
    if (!payload.meetingIds.includes(meetingId)) return;
    void fetchSnapshot(store);
  }).then((fn) => {
    if (stores.get(meetingId) !== store) {
      fn();
      return;
    }
    store.unlistens.push(fn);
  });
}

function setupDocumentListeners(store: TranscriptStore): () => void {
  if (typeof document === 'undefined') return () => {};
  // We don't refetch the full snapshot on every focus/visibility event — those are
  // noisy on Windows (every tab click bumps focus) and a racing empty result would
  // wipe the cached transcript for all consumers. Instead we just pause / resume
  // the delta poll. Real "data changed" signals come through `transcript-segment`,
  // `transcript-documents-updated`, and the cloud-sync stamp.
  //
  // Visible-with-empty-store IS a reasonable refetch trigger — that only fires
  // once after returning from a hidden state where we somehow never primed.
  const onVisible = () => {
    if (document.visibilityState === 'visible') {
      if (!store.primed) void fetchSnapshot(store);
      recomputePollInterval(store);
    } else {
      setPollInterval(store, null);
    }
  };
  document.addEventListener('visibilitychange', onVisible);
  return () => {
    document.removeEventListener('visibilitychange', onVisible);
  };
}

function getOrCreateStore(meetingId: string): TranscriptStore {
  const existing = stores.get(meetingId);
  if (existing) return existing;
  const store: TranscriptStore = {
    meetingId,
    segments: [],
    cursorMs: 0,
    seenIds: new Set(),
    subscribers: new Set(),
    activeRefcount: 0,
    pollTimer: null,
    pollIntervalMs: null,
    unlistens: [],
    lastCloudSyncRef: null,
    primed: false,
  };
  stores.set(meetingId, store);
  // Kick off initial fetch + event subscriptions immediately so the first subscriber
  // sees recent data (or at worst, an empty list that fills on the next tick).
  void fetchSnapshot(store);
  subscribeEvents(store);
  const detach = setupDocumentListeners(store);
  store.unlistens.push(detach);
  return store;
}

function disposeIfIdle(store: TranscriptStore): void {
  if (store.subscribers.size > 0) return;
  setPollInterval(store, null);
  for (const fn of store.unlistens) {
    try {
      fn();
    } catch {
      /* listener already detached */
    }
  }
  store.unlistens = [];
  stores.delete(store.meetingId);
}

/**
 * Subscribe to a meeting's transcript with shared cache + event listeners.
 *
 * Multiple tabs in the SessionDetail page (Transcript, Audio Playback, …) call this
 * hook with the same meeting id; they all share one fetch, one set of Tauri event
 * listeners, and one delta poll. Switching tabs no longer issues a fresh
 * `get_transcript_segments` against SQLite — the cached snapshot is returned
 * synchronously while the live event channel keeps it warm.
 */
export function useTranscript(
  meetingId: string | null,
  options?: {
    isActive?: boolean;
    /** Refetch full transcript after a cloud sync tick (cross-device). */
    cloudLastSyncedAtUnixMs?: number | null;
  }
): UseTranscriptReturn {
  const isActive = options?.isActive ?? false;
  const cloudLastSyncedAtUnixMs = options?.cloudLastSyncedAtUnixMs ?? null;

  // `subscribe` must be stable per (meetingId, isActive) so `useSyncExternalStore`
  // does not unsubscribe/resubscribe on every parent render — which would defeat
  // the whole shared-store optimisation and dirty the segments array constantly.
  const subscribe = useCallback(
    (cb: () => void): (() => void) => {
      if (!meetingId) return () => {};
      const store = getOrCreateStore(meetingId);
      store.subscribers.add(cb);
      if (isActive) store.activeRefcount += 1;
      recomputePollInterval(store);
      return () => {
        store.subscribers.delete(cb);
        if (isActive && store.activeRefcount > 0) store.activeRefcount -= 1;
        recomputePollInterval(store);
        if (store.subscribers.size === 0) {
          // Keep the store warm for ~5s so rapid tab swaps still hit the cache; if no
          // subscriber rejoins by then, dispose it. Segments are bounded per-meeting.
          setTimeout(() => disposeIfIdle(store), 5000);
        }
      };
    },
    [meetingId, isActive]
  );

  const getSnapshot = useCallback((): TranscriptSegment[] => {
    if (!meetingId) return EMPTY_SEGMENTS;
    const snap = stores.get(meetingId)?.segments;
    return snap ?? EMPTY_SEGMENTS;
  }, [meetingId]);

  const segments = useSyncExternalStore(subscribe, getSnapshot, getSnapshot);

  // Cross-device cloud sync refresh — refetch the full transcript when the
  // background sync tick stamps a newer `cloudLastSyncedAtUnixMs`.
  useEffect(() => {
    if (!meetingId || !cloudLastSyncedAtUnixMs || cloudLastSyncedAtUnixMs <= 0) return;
    const store = stores.get(meetingId);
    if (!store) return;
    if (store.lastCloudSyncRef === cloudLastSyncedAtUnixMs) return;
    store.lastCloudSyncRef = cloudLastSyncedAtUnixMs;
    void fetchSnapshot(store);
  }, [meetingId, cloudLastSyncedAtUnixMs]);

  const clear = useCallback(() => {
    if (!meetingId) return;
    const store = stores.get(meetingId);
    if (!store) return;
    store.segments = [];
    store.cursorMs = 0;
    store.seenIds = new Set();
    emit(store);
  }, [meetingId]);

  return { segments, clear };
}
