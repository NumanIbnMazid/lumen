import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useCallback, useEffect, useMemo, useSyncExternalStore } from 'react';
import { isTauriRuntime } from '../lib/tauriRuntime.js';
import {
  explicitPartialSpeakerId,
  highestCursorMs,
  mergeTranscriptDelta,
  normalizeSegment,
  rowCursorMs,
  segmentsEqual,
  shouldClearPartialForFinal,
} from '../lib/transcriptCursor.js';
import { backendTurnKey } from '../lib/transcriptTurns.js';

export interface TranscriptPresentation {
  turn_key: string;
  source_id: string;
  source_order: number;
  source_bytes: number;
  byte_start: number;
  byte_end: number;
}

export interface TranscriptSegment {
  presentation?: TranscriptPresentation | null;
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
  /** Backend-owned speaking turn, revised only by an evidence-backed repair. */
  turn_key?: string | null;
  turnKey?: string | null;
  /** Server-side `now_ms()` at insert. Used as a cursor for incremental polling. */
  created_at?: number;
  createdAt?: number;
  /** Rust-side emit timestamp for latency probes (`performance.timeOrigin` aligned). */
  server_emitted_at_ms?: number;
  serverEmittedAtMs?: number;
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
/**
 * Combined snapshot object exposed via `useSyncExternalStore`. Tracking finals
 * and the partial together in a single referentially-stable container means
 * one `useSyncExternalStore` subscription per consumer (down from three), so a
 * partial event fires **one** React notification per consumer window instead
 * of nine across the three live-transcript surfaces.
 *
 * The object reference flips ONLY when `finals` or `partial` actually change,
 * which keeps React's bail-out fast path live and avoids any per-event array
 * rebuild (the prior `segments` field allocated a fresh `[...finals, partial]`
 * array on every partial — O(N) per ~330 ms on long meetings).
 */
interface TranscriptCombinedSnapshot {
  finals: TranscriptSegment[];
  partial: TranscriptSegment | null;
}

/** Imperative subscriber for partial text updates — bypasses React reconciliation. */
export type PartialTextListener = (text: string, speakerId: string | null) => void;

interface TranscriptStore {
  meetingId: string;
  /** Stable persisted segments. Only mutates when a final lands. */
  finalSegments: TranscriptSegment[];
  /** The in-flight partial, or null when no partial is active. */
  partialSegment: TranscriptSegment | null;
  /**
   * Partial reference *frozen at the last structural change* (id / speaker
   * change, partial appearing or disappearing). Returned by
   * `useTranscriptPartial` so React-side consumers do not re-render on every
   * text update — they only re-render when the row's identity changes. Text
   * updates between structural changes drive the DOM via imperative
   * subscribers (see `partialTextListeners`).
   */
  partialStructureSnapshot: TranscriptSegment | null;
  /** O(1) snapshot ref — see {@link TranscriptCombinedSnapshot}. */
  combinedSnapshot: TranscriptCombinedSnapshot;
  /**
   * Speaker id of the most recent labelled final. Cached so partial events
   * can attribute inherited speakers in O(1) without walking finalSegments
   * backwards every ~150 ms.
   */
  lastLabelledSpeakerId: string | null;
  /** Highest `created_at` / `speaker_updated_at` cursor seen so far. */
  cursorMs: number;
  /**
   * Highest row cursor a completed read (snapshot or delta) returned. Pushed
   * events never advance it — they are why `cursorMs` cannot be the live
   * poll's cursor: a newer final lifts `cursorMs` past a row whose speaker the
   * engine set a moment earlier, and a read from `cursorMs` then skips that
   * change for good (LUM-0295).
   */
  readCursorMs: number;
  /** Stable ids we've observed to dedupe events vs poll. */
  seenIds: Set<string>;
  subscribers: Set<() => void>;
  /**
   * `useTranscriptPartial` React subscribers — fired only on **structural**
   * partial changes (id / speaker change, appear / disappear), NOT on text
   * growth within the same in-flight utterance. Text growth flows through
   * `partialTextListeners` directly to the DOM.
   */
  partialSubscribers: Set<() => void>;
  /** Final-only listeners — stable prefix components subscribe here. */
  finalsSubscribers: Set<() => void>;
  /**
   * Imperative subscribers for partial text updates. Fired on **every**
   * partial event (including text-only growth) with the new text and
   * speaker. Consumers patch the DOM directly without going through React,
   * cutting per-partial overhead from a full render cycle to a single
   * `textContent` write.
   */
  partialTextListeners: Set<PartialTextListener>;
  /** `isActive=true` (live) wins; the store keeps the fastest cadence across consumers. */
  activeRefcount: number;
  pollTimer: ReturnType<typeof setInterval> | null;
  /** The interval `pollTimer` runs at; `null` while no timer runs (idle or hidden). */
  pollIntervalMs: number | null;
  unlistens: Array<() => void>;
  /** Latched timestamp of the last cloud sync we already reconciled against. */
  lastCloudSyncRef: number | null;
  /** True once the initial snapshot fetch has returned at least once. */
  primed: boolean;
  /** Listener registration barrier for listener-before-snapshot startup. */
  subscriptionsReady: Promise<boolean> | null;
  /** True only after every event channel in one registration attempt succeeds. */
  subscriptionsEstablished: boolean;
  /** Bounded retry timer plus resolver, cancelled when the store is disposed. */
  subscriptionRetryTimer: ReturnType<typeof setTimeout> | null;
  resolveSubscriptionRetry: (() => void) | null;
  /** Deduplicates initial/visibility snapshot requests behind the listener barrier. */
  initialSnapshot: Promise<void> | null;
  /** Latest partial waiting for the next animation frame (coalesced). */
  pendingPartial: TranscriptSegment | null;
  partialRafId: number | null;
}

/**
 * Identifies the *structural* identity of a partial — same value across text
 * growth within a single in-flight utterance, different when the partial id
 * or the diarised speaker changes (which is when the tail row needs to mount
 * / unmount / restructure).
 */
function partialStructureKey(p: TranscriptSegment | null): string | null {
  if (!p) return null;
  const text = (p.text ?? '').trim();
  if (!text) return null;
  const sid = p.speaker_id ?? p.speakerId ?? '';
  const turnKey = backendTurnKey(p) ?? '';
  return `${p.id}|${turnKey}|${sid}`;
}

const stores = new Map<string, TranscriptStore>();

const EMPTY_SEGMENTS: TranscriptSegment[] = [];
const EMPTY_COMBINED: TranscriptCombinedSnapshot = { finals: EMPTY_SEGMENTS, partial: null };
const TRANSCRIPT_LISTENER_MAX_ATTEMPTS = 3;
const TRANSCRIPT_LISTENER_RETRY_MS = 25;

function emitAll(store: TranscriptStore): void {
  for (const cb of store.finalsSubscribers) cb();
  for (const cb of store.partialSubscribers) cb();
  for (const cb of store.subscribers) cb();
}

function emitFinals(store: TranscriptStore): void {
  for (const cb of store.finalsSubscribers) cb();
  // Partial subscribers only care about structural partial identity — not finals.
  for (const cb of store.subscribers) cb();
}

/** One React wave when a live final lands and the in-flight partial is cleared. */
function emitLiveFinalCommit(store: TranscriptStore): void {
  for (const cb of store.finalsSubscribers) cb();
  for (const cb of store.partialSubscribers) cb();
  for (const cb of store.subscribers) cb();
}

/**
 * Append a persisted final from `transcript-segment` and clear the partial in
 * one store mutation. Separate `setFinals` + `setPartial(null)` calls used to
 * notify subscribers twice — prefix grew on pass 1, tail vanished on pass 2,
 * which flashed the Pulse caption pane on WebView2.
 */
function appendLiveFinalSegment(store: TranscriptStore, payload: TranscriptSegment): void {
  if (store.seenIds.has(payload.id)) {
    // A row we already have, sent again. Almost always a replay — the backend
    // recognises an identical final and hands back the row it already
    // committed — and dropping it is what keeps a retried socket from printing
    // the line twice.
    //
    // One case is not a replay. When a vendor splits a word across two finals,
    // the backend joins the second half onto the first half's row and re-emits
    // that row, longer. Dropping it there loses the rest of the word for the
    // whole of live capture; it would reappear only on the next full read. So
    // a row that came back *longer* replaces the one we hold, and anything
    // else is still ignored.
    const index = store.finalSegments.findIndex((seg) => seg.id === payload.id);
    const held = index >= 0 ? store.finalSegments[index] : undefined;
    // A delayed original final must not restore a parent already partitioned
    // by a newer atomic snapshot. Text length alone is not freshness.
    if (held && rowCursorMs(held) > rowCursorMs(payload)) return;
    const grew =
      held !== undefined &&
      typeof payload.text === 'string' &&
      typeof held.text === 'string' &&
      payload.text.length > held.text.length &&
      payload.text.startsWith(held.text);
    if (!grew || index < 0) return;
    const next = store.finalSegments.slice();
    next[index] = payload;
    store.finalSegments = next;
    const grownCursor = rowCursorMs(payload);
    if (grownCursor > store.cursorMs) store.cursorMs = grownCursor;
    bumpCombinedSnapshot(store);
    emitLiveFinalCommit(store);
    return;
  }
  store.seenIds.add(payload.id);
  const cursor = rowCursorMs(payload);
  if (cursor > store.cursorMs) store.cursorMs = cursor;

  store.finalSegments = mergeTranscriptDelta(store.finalSegments, [payload]);
  refreshLastLabelledSpeaker(store);
  const partial = store.partialSegment;
  const pendingPartial = store.pendingPartial;
  // A keyed final may replace only the hypothesis for that same backend turn.
  // This protects a newer partial if an older final is replayed or delayed. A
  // keyless partial is the deliberately ambiguous ElevenLabs/legacy lane and
  // still clears when its first final arrives because it cannot be correlated.
  const clearsPartial = shouldClearPartialForFinal(partial, payload);
  const clearsPendingPartial = shouldClearPartialForFinal(pendingPartial, payload);
  if (clearsPendingPartial) {
    cancelPendingPartial(store);
  }
  if (clearsPartial) {
    store.partialSegment = null;
    store.partialStructureSnapshot = null;
  }
  bumpCombinedSnapshot(store);

  if (clearsPartial) {
    // The keyed final reuses the in-flight row's id and often its exact text.
    // Clearing the imperative DOM here creates a blank that React will not
    // repaint: the final transition correctly preserves the same key/text, so
    // the tail layout effect has no changed dependency. Publish the immutable
    // final value through the same fast channel and let the structural commit
    // move ownership from partial to final atomically.
    const finalSpeakerId = payload.speaker_id ?? payload.speakerId ?? null;
    for (const cb of store.partialTextListeners) cb(payload.text ?? '', finalSpeakerId);
  }
  emitLiveFinalCommit(store);
}

function storeHasSubscribers(store: TranscriptStore): boolean {
  return (
    store.subscribers.size > 0 ||
    store.partialSubscribers.size > 0 ||
    store.finalsSubscribers.size > 0 ||
    store.partialTextListeners.size > 0
  );
}

/**
 * Rebuild the O(1) combined snapshot ref. Replaces the prior
 * `[...finalSegments, partialSegment]` allocation which was O(N) per partial.
 */
function bumpCombinedSnapshot(store: TranscriptStore): void {
  store.combinedSnapshot = {
    finals: store.finalSegments,
    partial: store.partialSegment,
  };
}

/**
 * Walk finals backwards to find the most recent labelled speaker. Called
 * lazily after `setFinals` so partials in the hot path don't pay this cost.
 */
function refreshLastLabelledSpeaker(store: TranscriptStore): void {
  for (let i = store.finalSegments.length - 1; i >= 0; i--) {
    const row = store.finalSegments[i];
    if (!row) continue;
    const sid = row.speaker_id ?? row.speakerId ?? null;
    if (sid) {
      store.lastLabelledSpeakerId = sid;
      return;
    }
  }
  store.lastLabelledSpeakerId = null;
}

function setFinals(
  store: TranscriptStore,
  updater: (prev: TranscriptSegment[]) => TranscriptSegment[]
): void {
  const next = updater(store.finalSegments);
  if (next === store.finalSegments) return;
  store.finalSegments = next;
  refreshLastLabelledSpeaker(store);
  bumpCombinedSnapshot(store);
  emitFinals(store);
}

function setPartial(store: TranscriptStore, payload: TranscriptSegment | null): void {
  if (store.partialSegment === payload) return;
  const prev = store.partialSegment;
  // Cheap structural skip: identical id + text + bounds + speaker means
  // Speechmatics re-emitted the same partial (happens on heartbeat-style
  // duplicate frames). Avoid an emit + the re-render it would force.
  if (
    payload &&
    prev &&
    prev.id === payload.id &&
    prev.text === payload.text &&
    prev.start_ms === payload.start_ms &&
    prev.end_ms === payload.end_ms &&
    backendTurnKey(prev) === backendTurnKey(payload) &&
    (prev.speaker_id ?? null) === (payload.speaker_id ?? null)
  ) {
    return;
  }
  store.partialSegment = payload;
  bumpCombinedSnapshot(store);

  // Imperative text listeners get *every* text update — no React work, no
  // reconciliation. They patch the DOM directly so the in-flight tail row
  // updates as fast as Speechmatics streams partials.
  const nextSpeakerId = payload?.speaker_id ?? payload?.speakerId ?? null;
  for (const cb of store.partialTextListeners) {
    cb(payload?.text ?? '', nextSpeakerId);
  }

  // Legacy `useTranscript` consumers (e.g. `TranscriptOverlay`) need every
  // partial update for their inline merged rendering. Fire them always.
  for (const cb of store.subscribers) cb();

  // `useTranscriptPartial` consumers (the main caption tail) only need to
  // re-render when the partial's *structural* identity changes. Text growth
  // inside an in-flight utterance is handled by the imperative listeners
  // above — re-rendering the React subtree at the partial cadence (~5-10 Hz
  // on fast speech) was the dominant remaining frontend cost after the round-1
  // O(N) fixes.
  const newKey = partialStructureKey(payload);
  const oldKey = partialStructureKey(store.partialStructureSnapshot);
  if (newKey !== oldKey) {
    store.partialStructureSnapshot = payload;
    for (const cb of store.partialSubscribers) cb();
  }
}

/**
 * How far below {@link TranscriptStore.readCursorMs} the live poll reads. The
 * backend stamps a speaker change from the same wall clock as a new row, just
 * before taking the write lock, so a change can land a moment after a read
 * that already returned newer rows. Two seconds covers that with room to spare
 * and costs only the rows of those seconds, which merge as no-ops.
 */
const LIVE_READ_OVERLAP_MS = 2_000;

function noteCompletedRead(store: TranscriptStore, rows: TranscriptSegment[]): void {
  const highest = highestCursorMs(rows);
  if (highest > store.readCursorMs) store.readCursorMs = highest;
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
  // Significant-drop protection: if the store already has a substantial transcript
  // and the incoming snapshot has far fewer rows (< 50%), treat it as a transient
  // backend race (e.g. `transcript-documents-updated` fired mid-rebuild, cloud sync
  // partial, etc.) and keep the richer snapshot. This prevents the "No transcript
  // available" flicker that users see when the backend briefly returns a partial
  // result during batch transcript persistence.
  const existingCount = store.finalSegments.length;
  if (store.primed && existingCount > 5 && rows.length < existingCount * 0.5) {
    return;
  }
  const normalized = rows.map(normalizeSegment);
  noteCompletedRead(store, normalized);
  const snapshotIds = new Set(normalized.map((row) => row.id));
  const existingById = new Map(store.finalSegments.map((row) => [row.id, row]));
  const reconciled = normalized.map((snapshotRow) => {
    const existing = existingById.get(snapshotRow.id);
    // A live final or delta can land after the snapshot request starts but
    // before its response returns. For a row present in both views, retain the
    // one with the newer monotonic cursor. Equal-cursor snapshot rows may still
    // carry the requested speaker-heal and therefore remain authoritative.
    return existing && rowCursorMs(existing) > rowCursorMs(snapshotRow) ? existing : snapshotRow;
  });
  // Transcript finals are append-only. Preserve any event-delivered row that
  // the in-flight snapshot did not yet contain; otherwise an empty or lagging
  // initial response can erase a line already painted from the event channel.
  for (const existing of store.finalSegments) {
    if (!snapshotIds.has(existing.id)) reconciled.push(existing);
  }
  // A lagging snapshot may omit children already delivered by a repair. Keep
  // them adjacent to their retained parent rather than at the transcript end.
  reconciled.sort((a, b) => a.start_ms - b.start_ms);
  for (const row of reconciled) store.seenIds.add(row.id);
  store.cursorMs = Math.max(store.cursorMs, highestCursorMs(reconciled));
  // Snapshots come from disk/cloud — they never include the live partial.
  setFinals(store, (prev) => {
    // A `speaker-heal` mid-recording refetches the whole transcript to pick up
    // a repair that landed behind the incremental cursor. Handing every row
    // back as a fresh object made the entire caption list reconcile for a
    // change to one row (LUM-0191). Keep the previous object for every row the
    // snapshot did not actually change, so downstream memos and rows that are
    // unaffected stay put.
    const byId = new Map(prev.map((row) => [row.id, row]));
    let changed = prev.length !== reconciled.length;
    const merged = reconciled.map((next, index) => {
      const previous = byId.get(next.id);
      if (previous && segmentsEqual(previous, next)) {
        if (prev[index] !== previous) changed = true;
        return previous;
      }
      changed = true;
      return next;
    });
    return changed ? merged : prev;
  });
}

function applyDelta(store: TranscriptStore, rows: TranscriptSegment[]): void {
  if (rows.length === 0) return;
  const normalized = rows.map(normalizeSegment);
  noteCompletedRead(store, normalized);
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
      // Reconcile every successful response by immutable row id and monotonic
      // row cursor. Request start/completion order is not data freshness: a
      // later-started empty, partial, or stale response must not invalidate an
      // older-started response that carries a newer canonical speaker heal.
      applySnapshot(store, rows);
      store.primed = true;
    })
    .catch(() => {
      // Backend errors here are non-fatal (e.g. transient mutex contention); the next
      // poll / event will resync. `useTranscript` consumers see an empty list briefly
      // instead of throwing.
    });
}

function ensureInitialSnapshot(store: TranscriptStore): Promise<void> {
  if (store.primed) return Promise.resolve();
  if (store.initialSnapshot) return store.initialSnapshot;
  const request = fetchSnapshot(store).finally(() => {
    if (stores.get(store.meetingId) === store && store.initialSnapshot === request) {
      store.initialSnapshot = null;
    }
  });
  store.initialSnapshot = request;
  return request;
}

function pollDelta(store: TranscriptStore): void {
  if (typeof document !== 'undefined' && document.visibilityState !== 'visible') return;
  const meetingId = store.meetingId;
  // Live, the engine names rows that are already on screen, usually after
  // newer finals have arrived. Reading from just below the last completed
  // read picks those changes up on this poll instead of on the next full
  // refresh (LUM-0295: first names had waited 25 s for one).
  const cursor =
    store.activeRefcount > 0
      ? Math.max(0, store.readCursorMs - LIVE_READ_OVERLAP_MS)
      : store.cursorMs;
  invoke<TranscriptSegment[]>('get_transcript_segments_since', {
    meeting_id: meetingId,
    meetingId,
    cursor_ms: cursor,
    cursorMs: cursor,
  })
    .then((rows) => {
      if (stores.get(meetingId) !== store) return;
      applyDelta(store, rows);
    })
    .catch(() => {});
}

function flushPendingPartial(store: TranscriptStore): void {
  const payload = store.pendingPartial;
  store.pendingPartial = null;
  store.partialRafId = null;
  if (payload) applyPartial(store, payload);
}

function schedulePartialUpdate(store: TranscriptStore, payload: TranscriptSegment): void {
  store.pendingPartial = payload;
  if (typeof document !== 'undefined' && document.visibilityState === 'visible') {
    flushPendingPartial(store);
    return;
  }
  if (store.partialRafId != null) return;
  if (typeof requestAnimationFrame !== 'function') {
    flushPendingPartial(store);
    return;
  }
  store.partialRafId = requestAnimationFrame(() => {
    flushPendingPartial(store);
  });
}

function cancelPendingPartial(store: TranscriptStore): void {
  if (store.partialRafId != null && typeof cancelAnimationFrame === 'function') {
    cancelAnimationFrame(store.partialRafId);
  }
  store.partialRafId = null;
  store.pendingPartial = null;
}

function applyPartial(store: TranscriptStore, payload: TranscriptSegment): void {
  if (payload.meeting_id !== store.meetingId) return;
  const partialId = `partial:${store.meetingId}`;
  // A partial owns a speaker only when Rust explicitly resolved one. Guessing
  // from the previous final makes every turn change visibly wrong for the
  // provider-finalization interval (typically 4–5 s): Speaker 2's first words
  // render under Speaker 1, then jump later. An unresolved partial is an
  // honest pending state and gets its speaker when acoustic/final evidence
  // arrives.
  const explicit = explicitPartialSpeakerId(payload);
  if (explicit) {
    store.lastLabelledSpeakerId = explicit;
  }
  const sentinel: TranscriptSegment = {
    ...payload,
    id: partialId,
    speaker_id: explicit,
    speakerId: explicit,
  };
  setPartial(store, sentinel);
}

function setPollInterval(store: TranscriptStore, ms: number | null): void {
  // Record only an interval that is actually running. The recording window is
  // built hidden at launch, so its store asks for the live poll before the
  // window is shown; remembering that request as "already polling" made the
  // call on becoming visible a no-op, and that window never polled at all —
  // a name the engine gave a line on screen then waited for an unrelated full
  // refresh (LUM-0295).
  const armed =
    ms != null && typeof document !== 'undefined' && document.visibilityState === 'visible'
      ? ms
      : null;
  if (store.pollIntervalMs === armed) return;
  store.pollIntervalMs = armed;
  if (store.pollTimer) {
    clearInterval(store.pollTimer);
    store.pollTimer = null;
  }
  if (armed != null) store.pollTimer = setInterval(() => pollDelta(store), armed);
}

function recomputePollInterval(store: TranscriptStore): void {
  if (!storeHasSubscribers(store)) {
    setPollInterval(store, null);
    return;
  }
  if (isTauriRuntime() && !store.subscriptionsEstablished) {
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
  setPollInterval(store, store.activeRefcount > 0 ? 400 : 5000);
}

async function subscribeEvents(store: TranscriptStore): Promise<boolean> {
  if (!isTauriRuntime()) return true;
  const meetingId = store.meetingId;
  let attemptActive = false;
  const registrations: Array<Promise<() => void>> = [];
  const register = <T>(event: string, handler: (event: { payload: T }) => void) => {
    registrations.push(
      Promise.resolve().then(() =>
        listen<T>(event, (payload) => {
          if (attemptActive) handler(payload);
        })
      )
    );
  };

  register<TranscriptSegment>('transcript-segment', (event) => {
    if (stores.get(meetingId) !== store) return;
    const payload = normalizeSegment(event.payload);
    if (payload.meeting_id !== meetingId) return;
    appendLiveFinalSegment(store, payload);
  });

  register<TranscriptSegment>('transcript-partial', (event) => {
    if (stores.get(meetingId) !== store) return;
    const payload = normalizeSegment(event.payload);
    if (payload.meeting_id !== meetingId) return;
    // Coalesce to one React notification per animation frame when the webview
    // emit several partial revisions inside a single frame; applying each one
    // synchronously forced a full LiveTranscript reconcile ~3× as often as
    // needed. rAF keeps the visible tail within one paint while still landing
    // every partial before the next frame (~16 ms), which is well inside the
    // ~150 ms Speechmatics cadence.
    schedulePartialUpdate(store, payload);
  });

  register<string>('speaker-updated', ({ payload }) => {
    if (stores.get(meetingId) !== store) return;
    if (payload !== meetingId) return;
    // During live capture, finals stream via `transcript-segment` and the
    // speaker strip refreshes via `useSpeakers`. Polling SQLite / the live
    // buffer on every new diarization label (S2, S3, …) was redundant IPC
    // that re-merged the transcript and re-rendered the whole list — the
    // main source of caption lag/flicker after speaker events. Manual speaker
    // reassignment calls `refreshTranscriptDelta` explicitly after the IPC
    // succeeds. A speaker the engine puts on a row already on screen arrives
    // through the live poll, which reads from just below the last completed
    // read (`readCursorMs`, LUM-0295).
    if (store.activeRefcount > 0) return;
    pollDelta(store);
  });

  // `speaker-heal` (LUM-0101 G1 / LUM-0103) is distinct from
  // `speaker-updated`: it fires when an already-rendered row actually changes
  // owner, either from a cluster merge or rolling local-first backfill. Unlike
  // routine new-speaker events above, this must always refresh while live or
  // the provisional vendor label stays visible until recording stops. A local
  // acoustic repair may update an older row after later finals have advanced
  // the incremental high-water cursor, so a delta request can never include
  // that repair. This rare path snapshots the live in-memory buffer instead;
  // routine `speaker-updated` remains throttled to avoid caption flicker.
  register<string>('speaker-heal', ({ payload }) => {
    if (stores.get(meetingId) !== store) return;
    if (payload !== meetingId) return;
    void fetchSnapshot(store);
  });

  register<{ meetingIds: string[] }>('transcript-documents-updated', ({ payload }) => {
    if (stores.get(meetingId) !== store) return;
    if (!payload.meetingIds.includes(meetingId)) return;
    void fetchSnapshot(store);
  });

  const results = await Promise.allSettled(registrations);
  const successful = results.flatMap((result) =>
    result.status === 'fulfilled' ? [result.value] : []
  );
  if (stores.get(meetingId) !== store || results.some((result) => result.status === 'rejected')) {
    for (const unlisten of successful) unlisten();
    return false;
  }

  attemptActive = true;
  store.unlistens.push(() => {
    attemptActive = false;
    for (const unlisten of successful) unlisten();
  });
  return true;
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
      void ensureStoreSubscriptions(store).then((ready) => {
        if (!ready || stores.get(store.meetingId) !== store) return;
        if (!store.primed) void ensureInitialSnapshot(store);
        recomputePollInterval(store);
      });
    } else {
      setPollInterval(store, null);
    }
  };
  document.addEventListener('visibilitychange', onVisible);
  return () => {
    document.removeEventListener('visibilitychange', onVisible);
  };
}

/**
 * Attach Tauri event + document listeners to a store. Idempotent: re-wires only
 * when a prior idle dispose detached them (`unlistens.length === 0`).
 *
 * This is the recovery path for the live-transcript freeze: when a consumer
 * remounts onto a store whose listeners were detached by `disposeIfIdle`, the
 * cached transcript would otherwise sit frozen at its last value while live
 * `transcript-segment` / `transcript-partial` events flowed past unheard. We
 * re-subscribe and, for an already-primed store, fire a delta poll to recover
 * any finals committed during the detached window.
 */
function waitForSubscriptionRetry(store: TranscriptStore): Promise<void> {
  return new Promise((resolve) => {
    if (stores.get(store.meetingId) !== store) {
      resolve();
      return;
    }
    store.resolveSubscriptionRetry = resolve;
    store.subscriptionRetryTimer = setTimeout(() => {
      store.subscriptionRetryTimer = null;
      store.resolveSubscriptionRetry = null;
      resolve();
    }, TRANSCRIPT_LISTENER_RETRY_MS);
  });
}

async function establishStoreSubscriptions(store: TranscriptStore): Promise<boolean> {
  for (let attempt = 0; attempt < TRANSCRIPT_LISTENER_MAX_ATTEMPTS; attempt += 1) {
    const registered = await subscribeEvents(store);
    if (stores.get(store.meetingId) !== store) return false;
    if (registered) {
      if (!storeHasSubscribers(store)) {
        disposeIfIdle(store);
        return false;
      }
      store.subscriptionsEstablished = true;
      recomputePollInterval(store);
      return true;
    }
    if (attempt + 1 < TRANSCRIPT_LISTENER_MAX_ATTEMPTS) {
      await waitForSubscriptionRetry(store);
      if (stores.get(store.meetingId) !== store) return false;
    }
  }
  return false;
}

function ensureStoreSubscriptions(store: TranscriptStore): Promise<boolean> {
  if (!isTauriRuntime()) return Promise.resolve(true);
  if (store.subscriptionsEstablished) return Promise.resolve(true);
  if (store.subscriptionsReady) return store.subscriptionsReady;
  // `setupDocumentListeners` returns synchronously, so pushing its detach first
  // keeps the visibility barrier present while the asynchronous Tauri listener
  // set is retried. Readiness is explicit; a document listener alone must never
  // be mistaken for a complete event subscription set.
  store.unlistens.push(setupDocumentListeners(store));
  const ready = establishStoreSubscriptions(store);
  store.subscriptionsReady = ready;
  if (store.primed) {
    void ready.then((registered) => {
      if (registered && stores.get(store.meetingId) === store) pollDelta(store);
    });
  }
  return ready;
}

function getOrCreateStore(meetingId: string): TranscriptStore {
  const existing = stores.get(meetingId);
  if (existing) {
    // A prior `disposeIfIdle` may have detached listeners while keeping the
    // cached transcript — re-attach so live events resume for the new consumer.
    ensureStoreSubscriptions(existing);
    return existing;
  }
  const store: TranscriptStore = {
    meetingId,
    finalSegments: [],
    partialSegment: null,
    partialStructureSnapshot: null,
    combinedSnapshot: EMPTY_COMBINED,
    lastLabelledSpeakerId: null,
    cursorMs: 0,
    readCursorMs: 0,
    seenIds: new Set(),
    subscribers: new Set(),
    partialSubscribers: new Set(),
    finalsSubscribers: new Set(),
    partialTextListeners: new Set(),
    activeRefcount: 0,
    pollTimer: null,
    pollIntervalMs: null,
    unlistens: [],
    lastCloudSyncRef: null,
    primed: false,
    subscriptionsReady: null,
    subscriptionsEstablished: false,
    subscriptionRetryTimer: null,
    resolveSubscriptionRetry: null,
    initialSnapshot: null,
    pendingPartial: null,
    partialRafId: null,
  };
  stores.set(meetingId, store);
  // Seal the listener-before-snapshot gap: a final or heal emitted while the
  // initial snapshot is in flight is either received by the event channel or
  // present in the snapshot, never silently between the two operations.
  void ensureStoreSubscriptions(store).then((ready) => {
    if (ready && stores.get(meetingId) === store) void ensureInitialSnapshot(store);
  });
  return store;
}

function disposeIfIdle(store: TranscriptStore): void {
  if (storeHasSubscribers(store)) return;
  // Keep primed stores with substantial data in memory — disposing them
  // forces a fresh snapshot fetch on the next subscribe, which can return
  // empty/partial data during backend races and cause the transcript to
  // randomly vanish. The memory cost is bounded (segments are per-meeting)
  // and far preferable to losing the user's transcript.
  if (store.primed && store.finalSegments.length > 3) {
    cancelPendingPartial(store);
    setPollInterval(store, null);
    // Keep Tauri listeners attached. Detaching here (while keeping the cached
    // store) left a zombie store that `getOrCreateStore` reused without any
    // live events — the transcript froze on its last line while a recording
    // kept streaming (Pulse, a separate webview, looked fine). The store is
    // only retained for the active meeting, so the idle listeners just no-op
    // on meeting-scoped events for other meetings.
    return;
  }
  cancelPendingPartial(store);
  setPollInterval(store, null);
  if (store.subscriptionRetryTimer) clearTimeout(store.subscriptionRetryTimer);
  store.subscriptionRetryTimer = null;
  store.resolveSubscriptionRetry?.();
  store.resolveSubscriptionRetry = null;
  for (const fn of store.unlistens) {
    try {
      fn();
    } catch {
      /* listener already detached */
    }
  }
  store.unlistens = [];
  store.subscriptionsReady = null;
  store.subscriptionsEstablished = false;
  stores.delete(store.meetingId);
}

function scheduleDisposeIfIdle(store: TranscriptStore): void {
  if (storeHasSubscribers(store)) return;
  // An unprimed store is either still registering its listener barrier or has
  // exhausted the bounded retry cycle. A short bounded grace lets React's
  // useSyncExternalStore subscribe/cleanup handshake reattach in the same
  // commit, while a real unmount still cancels retries without the five-second
  // warm-cache tail. Primed caches retain that longer tab-swap grace.
  if (!store.primed) {
    setTimeout(() => disposeIfIdle(store), 100);
    return;
  }
  setTimeout(() => disposeIfIdle(store), 5000);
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
        // Keep primed stores warm for ~5s so rapid tab swaps still hit the
        // cache. Listener-barrier failures are unprimed and dispose now.
        scheduleDisposeIfIdle(store);
      };
    },
    [meetingId, isActive]
  );

  // Single combined snapshot — see `TranscriptCombinedSnapshot` rationale.
  // Three separate `useSyncExternalStore` calls used to register three
  // callbacks per consumer in `store.subscribers`; one emit invoked 9 cbs
  // across the three live-transcript windows. Collapsing to one snapshot
  // brings that to 3 cbs per emit and one snapshot read per consumer.
  const getCombinedSnapshot = useCallback((): TranscriptCombinedSnapshot => {
    if (!meetingId) return EMPTY_COMBINED;
    return stores.get(meetingId)?.combinedSnapshot ?? EMPTY_COMBINED;
  }, [meetingId]);

  const combined = useSyncExternalStore(subscribe, getCombinedSnapshot, getCombinedSnapshot);
  const finalSegments = combined.finals;
  const partialSegment = combined.partial;

  // Lazy combined view for legacy consumers (`segments`). Only allocates when
  // the consumer destructures it AND either input actually changed.
  const segments = useMemo<TranscriptSegment[]>(() => {
    if (!partialSegment) return finalSegments;
    return [...finalSegments, partialSegment];
  }, [finalSegments, partialSegment]);

  // Cross-device cloud sync refresh — refetch the full transcript when the
  // background sync tick stamps a newer `cloudLastSyncedAtUnixMs`.
  useEffect(() => {
    if (!meetingId || !cloudLastSyncedAtUnixMs || cloudLastSyncedAtUnixMs <= 0) return;
    const store = stores.get(meetingId);
    if (!store) return;
    if (store.lastCloudSyncRef === cloudLastSyncedAtUnixMs) return;
    store.lastCloudSyncRef = cloudLastSyncedAtUnixMs;
    void ensureStoreSubscriptions(store).then((ready) => {
      if (ready && stores.get(meetingId) === store) void fetchSnapshot(store);
    });
  }, [meetingId, cloudLastSyncedAtUnixMs]);

  const clear = useCallback(() => {
    if (!meetingId) return;
    const store = stores.get(meetingId);
    if (!store) return;
    store.finalSegments = [];
    store.partialSegment = null;
    store.partialStructureSnapshot = null;
    store.combinedSnapshot = EMPTY_COMBINED;
    store.lastLabelledSpeakerId = null;
    store.cursorMs = 0;
    store.readCursorMs = 0;
    store.seenIds = new Set();
    // Imperative listeners need to clear their DOM too.
    for (const cb of store.partialTextListeners) cb('', null);
    emitAll(store);
  }, [meetingId]);

  return { segments, finalSegments, partialSegment, clear };
}

/**
 * Pull transcript segment deltas from the backend — used after manual speaker
 * reassignment during live recording (when the `speaker-updated` safety-net poll
 * is intentionally suppressed).
 */
export function refreshTranscriptDelta(meetingId: string | null): void {
  if (!meetingId) return;
  const store = stores.get(meetingId);
  if (store) {
    void ensureStoreSubscriptions(store).then((ready) => {
      if (ready && stores.get(meetingId) === store) pollDelta(store);
    });
  }
}

/**
 * Force a full transcript refetch — used after a manual line-text edit
 * (LUM-0251/owner report). The incremental delta cursor watches
 * `created_at`/`speaker_updated_at`, not a plain text rewrite, so relying on
 * it here would leave the corrected line invisible until something else
 * happened to move the cursor. A full `get_transcript_segments` read is the
 * same one-time cost the initial mount already pays.
 */
export function refreshTranscriptFull(meetingId: string | null): void {
  if (!meetingId) return;
  const store = stores.get(meetingId);
  if (store) {
    void ensureStoreSubscriptions(store).then((ready) => {
      if (ready && stores.get(meetingId) === store) void fetchSnapshot(store);
    });
  }
}

/** Finals-only subscription — stable while partials stream (~3 Hz). */
export function useTranscriptFinals(
  meetingId: string | null,
  options?: {
    isActive?: boolean;
    cloudLastSyncedAtUnixMs?: number | null;
  }
): TranscriptSegment[] {
  const isActive = options?.isActive ?? false;
  const cloudLastSyncedAtUnixMs = options?.cloudLastSyncedAtUnixMs ?? null;

  const subscribe = useCallback(
    (cb: () => void): (() => void) => {
      if (!meetingId) return () => {};
      const store = getOrCreateStore(meetingId);
      store.finalsSubscribers.add(cb);
      if (isActive) store.activeRefcount += 1;
      recomputePollInterval(store);
      return () => {
        store.finalsSubscribers.delete(cb);
        if (isActive && store.activeRefcount > 0) store.activeRefcount -= 1;
        recomputePollInterval(store);
        scheduleDisposeIfIdle(store);
      };
    },
    [meetingId, isActive]
  );

  const getSnapshot = useCallback((): TranscriptSegment[] => {
    if (!meetingId) return EMPTY_SEGMENTS;
    return stores.get(meetingId)?.finalSegments ?? EMPTY_SEGMENTS;
  }, [meetingId]);

  useEffect(() => {
    if (!meetingId || !cloudLastSyncedAtUnixMs || cloudLastSyncedAtUnixMs <= 0) return;
    const store = stores.get(meetingId);
    if (!store) return;
    if (store.lastCloudSyncRef === cloudLastSyncedAtUnixMs) return;
    store.lastCloudSyncRef = cloudLastSyncedAtUnixMs;
    void ensureStoreSubscriptions(store).then((ready) => {
      if (ready && stores.get(meetingId) === store) void fetchSnapshot(store);
    });
  }, [meetingId, cloudLastSyncedAtUnixMs]);

  return useSyncExternalStore(subscribe, getSnapshot, getSnapshot);
}

/**
 * Partial-only subscription — for tail row components.
 *
 * Returns the **structural** snapshot of the partial: a frozen reference
 * that only flips when the partial's identity changes (id, diarised
 * speaker, appear / disappear). Text growth inside the same in-flight
 * utterance is NOT visible through this hook — that goes through
 * {@link subscribeToPartialText} which patches the DOM imperatively
 * without re-rendering the React subtree.
 *
 * The split keeps the tail-row render cost flat regardless of how many
 * partials per second Speechmatics streams (which is the difference between
 * "captions feel snappy" and "captions stutter" on fast speech).
 */
export function useTranscriptPartial(
  meetingId: string | null,
  options?: { isActive?: boolean }
): TranscriptSegment | null {
  const isActive = options?.isActive ?? false;

  const subscribe = useCallback(
    (cb: () => void): (() => void) => {
      if (!meetingId) return () => {};
      const store = getOrCreateStore(meetingId);
      store.partialSubscribers.add(cb);
      if (isActive) store.activeRefcount += 1;
      recomputePollInterval(store);
      return () => {
        store.partialSubscribers.delete(cb);
        if (isActive && store.activeRefcount > 0) store.activeRefcount -= 1;
        recomputePollInterval(store);
        scheduleDisposeIfIdle(store);
      };
    },
    [meetingId, isActive]
  );

  const getSnapshot = useCallback((): TranscriptSegment | null => {
    if (!meetingId) return null;
    return stores.get(meetingId)?.partialStructureSnapshot ?? null;
  }, [meetingId]);

  return useSyncExternalStore(subscribe, getSnapshot, getSnapshot);
}

/**
 * Imperative subscription for the in-flight partial text. The callback is
 * invoked for **every** Speechmatics partial — including text-only growth
 * within the same utterance — so the consumer can patch the DOM directly
 * without going through React reconciliation. This is the fast path that
 * makes captions feel real-time even on fast speech and long meetings.
 *
 * Returns the current text + speaker synchronously when invoked (so the
 * caller can prime its DOM at mount time without waiting for the next
 * event), then registers `cb` for subsequent updates.
 */
export function subscribeToPartialText(meetingId: string, cb: PartialTextListener): () => void {
  const store = getOrCreateStore(meetingId);
  store.partialTextListeners.add(cb);
  // Prime the consumer with the current value so it can paint the DOM
  // immediately on mount — no need to wait for the next Speechmatics event.
  const current = store.partialSegment;
  if (current) {
    cb(current.text ?? '', current.speaker_id ?? current.speakerId ?? null);
  }
  return () => {
    store.partialTextListeners.delete(cb);
    scheduleDisposeIfIdle(store);
  };
}
