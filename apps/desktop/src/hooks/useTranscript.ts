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
  /**
   * Combined view of finals + the latest partial (backward-compatible with
   * the original hook shape). Most consumers should prefer `finalSegments`
   * for any memoised derivation (sentence grouping, speaker order, span
   * computation), because the partial-only path changes ~3 times per
   * second on live audio and re-running an O(N) memo over the full
   * transcript at that cadence is the dominant frontend cost on long
   * meetings.
   */
  segments: TranscriptSegment[];
  /**
   * Persisted / finalised segments only — stable reference that only
   * changes when a `transcript-segment` event arrives, a delta poll lands,
   * or a fresh snapshot replaces the cache. Heavy `useMemo`s should depend
   * on this array, NOT on `segments`.
   */
  finalSegments: TranscriptSegment[];
  /**
   * The latest in-flight partial for this meeting, or `null`. Updates ~3×
   * per second while live captions are streaming.
   */
  partialSegment: TranscriptSegment | null;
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
 *
 * Internally the store tracks finals and the partial as separate arrays so React
 * consumers can memoise heavy derivations (sentence grouping, span calculation,
 * etc.) on the stable `finalSegments` reference instead of recomputing them on
 * every partial event ~3× per second. The legacy `segments` view is a cached
 * `[...finalSegments, partialSegment]` rebuilt whenever either input changes.
 */
interface TranscriptStore {
  meetingId: string;
  /** Stable persisted segments. Only mutates when a final lands. */
  finalSegments: TranscriptSegment[];
  /** The in-flight partial, or null when no partial is active. */
  partialSegment: TranscriptSegment | null;
  /** Cached `[...finalSegments, partialSegment]` for backward compat. */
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

/**
 * Rebuild the cached combined view after `finalSegments` and/or
 * `partialSegment` change. The combined view is what legacy consumers
 * receive via `segments`; recomputing it here once per state change lets
 * derived data (e.g. `groupIntoSentences(finalSegments)`) use the stable
 * finals reference for memoisation while older callers still see a unified
 * array.
 */
function rebuildCombined(store: TranscriptStore): void {
  store.segments = store.partialSegment
    ? [...store.finalSegments, store.partialSegment]
    : store.finalSegments;
}

function setFinals(
  store: TranscriptStore,
  updater: (prev: TranscriptSegment[]) => TranscriptSegment[]
): void {
  const next = updater(store.finalSegments);
  if (next === store.finalSegments) return;
  store.finalSegments = next;
  rebuildCombined(store);
  emit(store);
}

function setPartial(store: TranscriptStore, payload: TranscriptSegment | null): void {
  if (store.partialSegment === payload) return;
  // Cheap structural skip: identical id + text + bounds + speaker means
  // Speechmatics re-emitted the same partial (happens on heartbeat-style
  // duplicate frames). Avoid an emit + the re-render it would force.
  if (
    payload &&
    store.partialSegment &&
    store.partialSegment.id === payload.id &&
    store.partialSegment.text === payload.text &&
    store.partialSegment.start_ms === payload.start_ms &&
    store.partialSegment.end_ms === payload.end_ms &&
    (store.partialSegment.speaker_id ?? null) === (payload.speaker_id ?? null)
  ) {
    return;
  }
  store.partialSegment = payload;
  rebuildCombined(store);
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
  if (rows.length === 0 && store.primed && store.finalSegments.length > 0) {
    return;
  }
  const normalized = rows.map(normalizeSegment);
  for (const row of normalized) store.seenIds.add(row.id);
  store.cursorMs = Math.max(store.cursorMs, highestCursorMs(normalized));
  // Snapshots come from disk/cloud — they never include the live partial.
  setFinals(store, (prev) => {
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
  // Delta polls return persisted rows only — none of them are the in-flight
  // partial, so merge directly into `finalSegments`.
  setFinals(store, (prev) => mergeTranscriptDelta(prev, normalized));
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
  // The partial sits on top of `finalSegments` for rendering; we route it
  // through `applyPartialUpdate` so the inherited-speaker attribution path
  // (avoid a speaker bubble flicker when the partial arrives without a
  // speaker_id) keeps working. Pass `finalSegments` as the "prior" array so
  // the speaker is inherited from the last final, never from a stale
  // partial value.
  const sentinel = applyPartialUpdate(store.finalSegments, payload, partialId)
    .filter((s) => s.id === partialId)
    .at(0);
  setPartial(store, sentinel ?? null);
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

  listen<TranscriptSegment>('transcript-segment', (event) => {
    if (stores.get(meetingId) !== store) return;
    const payload = normalizeSegment(event.payload);
    if (payload.meeting_id !== meetingId) return;
    if (store.seenIds.has(payload.id)) return;
    store.seenIds.add(payload.id);
    const cursor = rowCursorMs(payload);
    if (cursor > store.cursorMs) store.cursorMs = cursor;
    // Append the new final to `finalSegments`, then clear the partial — the
    // next partial event (typically ~330 ms later) will repopulate the
    // in-flight tail for the next utterance.
    setFinals(store, (prev) => [...prev, payload]);
    setPartial(store, null);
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
    finalSegments: [],
    partialSegment: null,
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

  const getSegmentsSnapshot = useCallback((): TranscriptSegment[] => {
    if (!meetingId) return EMPTY_SEGMENTS;
    const snap = stores.get(meetingId)?.segments;
    return snap ?? EMPTY_SEGMENTS;
  }, [meetingId]);

  const getFinalsSnapshot = useCallback((): TranscriptSegment[] => {
    if (!meetingId) return EMPTY_SEGMENTS;
    const snap = stores.get(meetingId)?.finalSegments;
    return snap ?? EMPTY_SEGMENTS;
  }, [meetingId]);

  const getPartialSnapshot = useCallback((): TranscriptSegment | null => {
    if (!meetingId) return null;
    return stores.get(meetingId)?.partialSegment ?? null;
  }, [meetingId]);

  const segments = useSyncExternalStore(subscribe, getSegmentsSnapshot, getSegmentsSnapshot);
  const finalSegments = useSyncExternalStore(subscribe, getFinalsSnapshot, getFinalsSnapshot);
  const partialSegment = useSyncExternalStore(subscribe, getPartialSnapshot, getPartialSnapshot);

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
    store.finalSegments = [];
    store.partialSegment = null;
    store.segments = [];
    store.cursorMs = 0;
    store.seenIds = new Set();
    emit(store);
  }, [meetingId]);

  return { segments, finalSegments, partialSegment, clear };
}
