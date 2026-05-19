import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import {
  type WheelEvent,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from 'react';
import type { HtmlMediaClockMs } from '../hooks/useHtmlMediaClock.js';
import { useSpeakers } from '../hooks/useSpeakers.js';
import { refreshTranscriptDelta, useTranscriptFinals } from '../hooks/useTranscript.js';
import { invokeWithFeedback } from '../lib/invokeWithFeedback.js';
import {
  SMOOTH_JUMP_SUPPRESS_MS,
  distanceFromBottom,
  followLiveTail,
  liveTailContentFingerprint,
  scrollRowToCenterInTranscriptShell,
} from '../lib/liveTranscriptScroll.js';
import {
  computeFilePlaybackKaraokeIndex,
  maxTranscriptSpanMs,
  needsSyntheticPlaybackTimeline,
} from '../lib/playbackTranscriptHighlight.js';
import {
  type Sentence,
  groupIntoSentences,
  sentenceIndexAtPlayhead,
  sentenceIndexAtRecapJump,
  speakerColor,
  speakerOrder,
} from '../lib/transcript.js';
import {
  DEFAULT_ESTIMATED_ROW_HEIGHT_PX,
  RowHeightEstimator,
  VIRTUALIZATION_THRESHOLD_ROWS,
  computeVirtualWindowFromHeights,
  expandWindowToIncludeIndexWithHeights,
  scrollTopToCenterRowIndex,
} from '../lib/transcriptVirtualizer.js';
import { LiveTranscriptLiveBody } from './LiveTranscriptLiveBody.js';
import { LiveTranscriptPartialLayer } from './LiveTranscriptPartialLayer.js';
import { TranscriptSentenceRow, TranscriptStreamingTailRow } from './TranscriptSentenceRow.js';

/** 70% of `window.innerHeight` — used for Audio Playback tab (scroll parent may grow past the window). */
function computeLiveTranscriptShellHeightPx(): number {
  if (typeof window === 'undefined') return 560;
  const rem = Number.parseFloat(getComputedStyle(document.documentElement).fontSize) || 16;
  const h = window.innerHeight;
  const minPx = 17.5 * rem;
  return Math.max(minPx, Math.round(h * 0.7));
}

function useLiveTranscriptShellHeightPx(enabled: boolean): number {
  const [px, setPx] = useState(() => (enabled ? computeLiveTranscriptShellHeightPx() : 0));

  useLayoutEffect(() => {
    if (!enabled) return;
    const sync = () => setPx(computeLiveTranscriptShellHeightPx());
    sync();
    const ro = new ResizeObserver(sync);
    ro.observe(document.documentElement);
    window.addEventListener('resize', sync);
    return () => {
      ro.disconnect();
      window.removeEventListener('resize', sync);
    };
  }, [enabled]);

  return px;
}

interface Props {
  meetingId: string | null;
  onSeek?: (ms: number) => void;
  activeMs?: number | null;
  /** True while this transcript belongs to an actively recording meeting. */
  isFollowingLiveRecording?: boolean;
  /**
   * Playhead from `useHtmlMediaClock(sessionAudioElement)` while the file playback transcript is open.
   * Omit on Echo / live so highlights use `activeMs` + segment timestamps.
   */
  playbackClock?: HtmlMediaClockMs | null;
  enableSpeakerActions?: boolean;
  /**
   * `column-fill`: stretch with parent flex column (session Transcript tab — uses main webview height, not full monitor).
   * `viewport` (default): fixed height from `window.innerHeight` (Audio Playback transcript panel).
   */
  layout?: 'viewport' | 'column-fill';
  /**
   * Whether this transcript belongs to the currently active recording. Drives
   * the safety-net poll interval inside `useTranscript`: fast (500ms) while
   * recording, slow (5s) otherwise. Defaults to `false` for safety.
   */
  isActive?: boolean;
  /**
   * While file playback (`playbackClock`) is wired, the media element can
   * still report `currentTime ≈ 0` for a few frames after navigation with
   * `?t=<ms>` — karaoke would briefly highlight the wrong line. Pass the URL
   * anchor here until the element has `seeked` to within range of the clock.
   */
  playbackHighlightMsOverride?: number | null;
  /**
   * Parsed `?t=` anchor for Audio Playback (same ms as {@link playbackHighlightMsOverride}
   * while the seek latch is open). Used to suppress synthetic karaoke and to keep
   * {@link sentenceIndexAtRecapJump} aligned when the latch has cleared but the clock
   * has not caught up to `currentTime` yet.
   */
  playbackUrlAnchorMs?: number | null;
  /**
   * True when the route has a `t=` query (or equivalent) but the resolved
   * anchor ms is not yet available — suppress live-tail follow so the list
   * does not flash the streaming tail before the deep link resolves.
   */
  transcriptJumpAnchorPending?: boolean;
  /** When cloud sync completes, refetch transcript (cross-device library). */
  cloudLastSyncedAtUnixMs?: number | null;
}

function formatTime(ms: number): string {
  const s = Math.floor(ms / 1000);
  const h = Math.floor(s / 3600);
  const m = Math.floor(s / 60);
  const mm = Math.floor((s % 3600) / 60);
  const sec = s % 60;
  if (h > 0) return `${h}:${mm.toString().padStart(2, '0')}:${sec.toString().padStart(2, '0')}`;
  return `${m.toString().padStart(2, '0')}:${sec.toString().padStart(2, '0')}`;
}

function displaySpeakerName(
  speakerId: string | null,
  map: Map<string, string>,
  order: string[]
): string {
  if (!speakerId) return 'Speaker';
  const mapped = map.get(speakerId)?.trim();
  if (mapped) return mapped;
  const idx = order.indexOf(speakerId);
  return idx >= 0 ? `S${idx + 1}` : 'Speaker';
}

function indexByNormalizedTimeline(
  sentences: Sentence[],
  positionMs: number,
  durationMs: number,
  transcriptTailMs: number
): number | null {
  if (!Number.isFinite(positionMs) || !Number.isFinite(durationMs) || durationMs <= 0) return null;
  if (!Number.isFinite(transcriptTailMs) || transcriptTailMs <= 0) return null;
  const clamped = Math.min(Math.max(positionMs, 0), durationMs);
  const mappedTranscriptMs = (clamped / durationMs) * transcriptTailMs;
  return sentenceIndexAtPlayhead(sentences, mappedTranscriptMs, 'latest-contained');
}

function shouldSortByTimestamp(sentences: Sentence[]): boolean {
  if (sentences.length < 2) return false;
  let distinctStarts = 0;
  let prev: number | null = null;
  for (const s of sentences) {
    if (prev === null || s.startMs !== prev) {
      distinctStarts++;
      prev = s.startMs;
    }
  }
  // If most starts are identical/zero, preserve ingest order from transcript segments.
  return distinctStarts >= Math.ceil(sentences.length * 0.35);
}

export function LiveTranscript({
  meetingId,
  onSeek,
  activeMs = null,
  isFollowingLiveRecording = false,
  playbackClock = null,
  enableSpeakerActions = false,
  layout = 'viewport',
  isActive = false,
  playbackHighlightMsOverride = null,
  playbackUrlAnchorMs = null,
  transcriptJumpAnchorPending = false,
  cloudLastSyncedAtUnixMs = null,
}: Props) {
  const inFilePlaybackSync = playbackClock != null;
  const hasTranscriptDeepLinkPlayhead =
    (activeMs != null && Number.isFinite(activeMs)) ||
    (playbackHighlightMsOverride != null && Number.isFinite(playbackHighlightMsOverride)) ||
    (inFilePlaybackSync && playbackUrlAnchorMs != null && Number.isFinite(playbackUrlAnchorMs)) ||
    transcriptJumpAnchorPending;
  /**
   * Stick-to-bottom + live-tail highlight only while a recording is actually in
   * progress. Archived sessions pass `isFollowingLiveRecording={false}` from EchoTab
   * so the list starts at the top like Audio Playback; without this gate,
   * `activeMs === null` alone made every completed session look like a live
   * chat tail (scrolled to the end).
   */
  const isLiveTailFollowMode =
    !inFilePlaybackSync && !hasTranscriptDeepLinkPlayhead && isFollowingLiveRecording;

  const finalSegments = useTranscriptFinals(meetingId, {
    isActive,
    cloudLastSyncedAtUnixMs,
  });
  const { speakers, speakerMap, speakerStatusMap } = useSpeakers(meetingId);
  const [atBottom, setAtBottom] = useState(isLiveTailFollowMode);
  const [editingSentenceId, setEditingSentenceId] = useState<string | null>(null);
  const [targetSpeakerId, setTargetSpeakerId] = useState('');
  /**
   * All known named voices from the local voice library — backs the
   * "Voice library" optgroup in the per-sentence assignment dropdown so the
   * user can reattribute a sentence to a voice profile that was named in a
   * previous meeting (e.g. "Bob" from yesterday's standup) without having to
   * rename one of this meeting's existing diarized clusters.
   *
   * Loaded only when `enableSpeakerActions` is true (the Transcript tab) —
   * Audio Playback's transcript pane is read-only and does not need this.
   */
  const [voiceLibraryProfiles, setVoiceLibraryProfiles] = useState<
    Array<{ id: string; name: string }>
  >([]);
  useEffect(() => {
    if (!enableSpeakerActions) return undefined;
    let cancelled = false;
    let unlisten: (() => void) | null = null;
    const load = () => {
      void invoke<Array<{ id: string; name: string }>>('list_voice_library_profiles')
        .then((rows) => {
          if (cancelled) return;
          setVoiceLibraryProfiles(rows ?? []);
        })
        .catch(() => {
          if (cancelled) return;
          setVoiceLibraryProfiles([]);
        });
    };
    load();
    void listen<unknown>('speaker-updated', () => {
      load();
    }).then((fn) => {
      if (cancelled) {
        fn();
        return;
      }
      unlisten = fn;
    });
    return () => {
      cancelled = true;
      if (unlisten) unlisten();
    };
  }, [enableSpeakerActions]);

  /**
   * Voice profiles that are NOT already represented by a meeting speaker in
   * this session. Without this dedupe, a meeting where S2 has been renamed
   * to "Alice" would show "Alice" twice in the dropdown — once as the
   * meeting speaker (correct: reassigning here merges with S2's other
   * sentences) and once as the library voice (would create a duplicate
   * synthetic speaker). The meeting-speaker option always wins.
   */
  const dropdownVoiceProfiles = useMemo(() => {
    const linked = new Set<string>();
    for (const sp of speakers) {
      if (sp.voice_profile_id) linked.add(sp.voice_profile_id);
    }
    return voiceLibraryProfiles.filter((vp) => !linked.has(vp.id));
  }, [speakers, voiceLibraryProfiles]);
  const scrollRef = useRef<HTMLDivElement>(null);
  const transcriptShellRef = useRef<HTMLDivElement>(null);
  const bottomRef = useRef<HTMLDivElement>(null);
  const activeLineRef = useRef<HTMLDivElement>(null);
  const lastAutoCenteredSentenceRef = useRef<string | null>(null);
  /** While `Date.now() < value`, ignore `onScroll` for stick-to-bottom (programmatic scroll noise). */
  const suppressScrollHandlerUntilRef = useRef(0);
  const atBottomRef = useRef(atBottom);
  const isLiveTailFollowModeRef = useRef(isLiveTailFollowMode);
  isLiveTailFollowModeRef.current = isLiveTailFollowMode;

  useEffect(() => {
    atBottomRef.current = atBottom;
  }, [atBottom]);

  /**
   * One-shot "jumped here" flash for the row the user just landed on
   * via a deep link (`?t=<ms>` on the Echo / Transcript tab — e.g. a
   * citation pill in the recap, or a click on a transcript timestamp
   * from another surface). On mount / anchor change we paint the flash for
   * ~1.6s and then drop the class so the calm `.transcript-active` pulse
   * takes over as the steady-state highlight.
   *
   * The flash never fires for playback-driven highlights (audio is
   * audibly playing — the highlight follows naturally and a flash would
   * be noise) and never fires when there is no `activeMs` (live tail
   * mode).
   */
  const [showJumpFlash, setShowJumpFlash] = useState<boolean>(
    activeMs != null && Number.isFinite(activeMs) && !inFilePlaybackSync
  );
  useEffect(() => {
    if (inFilePlaybackSync) {
      setShowJumpFlash(false);
      return;
    }
    if (activeMs == null || !Number.isFinite(activeMs)) {
      setShowJumpFlash(false);
      return;
    }
    setShowJumpFlash(true);
    const t = window.setTimeout(() => setShowJumpFlash(false), 1600);
    return () => window.clearTimeout(t);
  }, [activeMs, inFilePlaybackSync]);

  // Hot path: `groupIntoSentences` is O(N) over the *full* transcript and used
  // to run on every `transcript-partial` event (~3×/sec while recording). On a
  // long meeting (thousands of finals) that re-derivation was the dominant cost
  // making captions feel like they were getting slower the longer the session
  // ran. Memoise on `finalSegments` (only changes when a final lands) and
  // append the in-flight partial as a single extra sentence on top — partial
  // updates now just re-run the cheap O(1) tail append.
  const isLiveCaptionMode =
    isLiveTailFollowMode && !transcriptJumpAnchorPending && !inFilePlaybackSync && activeMs == null;

  const finalSentences = useMemo(() => {
    const s = groupIntoSentences(finalSegments);
    if (s.length <= 1) return s;
    const echoDeepLink = !inFilePlaybackSync && activeMs != null && Number.isFinite(activeMs);
    const playbackDeepLink =
      inFilePlaybackSync &&
      ((playbackHighlightMsOverride != null && Number.isFinite(playbackHighlightMsOverride)) ||
        (playbackUrlAnchorMs != null && Number.isFinite(playbackUrlAnchorMs)));
    const forceChronological = echoDeepLink || playbackDeepLink;
    if (!forceChronological && !shouldSortByTimestamp(s)) return s;
    return [...s].sort((a, b) => a.startMs - b.startMs || a.id.localeCompare(b.id));
  }, [
    finalSegments,
    activeMs,
    inFilePlaybackSync,
    playbackHighlightMsOverride,
    playbackUrlAnchorMs,
  ]);
  // Playback / deep-link paths use finals only (no live partial in this pane).
  const sentences = finalSentences;
  // `order` only depends on finals — a partial inherits the most recent labelled
  // speaker, so it never introduces a new speaker into the running order, and
  // recomputing it 3×/sec just to get the same array back was pure waste.
  const order = useMemo(() => speakerOrder(finalSentences), [finalSentences]);

  // `transcriptTailMs` is used for playback timeline math. Partials extend the
  // tail by at most a few hundred ms — well within the rounding playback uses —
  // so we compute against finals only to avoid recomputing on every partial.
  const transcriptTailMs = useMemo(() => maxTranscriptSpanMs(finalSegments), [finalSegments]);

  const useSyntheticTimeline = useMemo(
    () => inFilePlaybackSync && needsSyntheticPlaybackTimeline(sentences),
    [inFilePlaybackSync, sentences]
  );
  const syntheticStartMs = useMemo(() => {
    if (!useSyntheticTimeline || sentences.length === 0) return [];
    const duration =
      playbackClock && playbackClock.durationMs > 0
        ? playbackClock.durationMs
        : Math.max(transcriptTailMs, sentences.length * 1000);
    if (duration <= 0) return sentences.map(() => 0);
    return sentences.map((_, idx) => Math.floor((idx / sentences.length) * duration));
  }, [useSyntheticTimeline, sentences, playbackClock, transcriptTailMs]);

  /** Audio pill: clock still near start while `?t=` targets deep — treat like deep-link scroll. */
  const scrollDeepLinkPlaybackBootstrap = useMemo(() => {
    if (!inFilePlaybackSync || !playbackClock) return false;
    const urlA =
      playbackUrlAnchorMs != null && Number.isFinite(playbackUrlAnchorMs)
        ? Math.floor(playbackUrlAnchorMs)
        : null;
    if (urlA == null || urlA <= 4000) return false;
    if (playbackHighlightMsOverride != null && Number.isFinite(playbackHighlightMsOverride)) {
      return false;
    }
    const rawPos = playbackClock.positionMs;
    return rawPos < 800 && rawPos + 1500 < urlA;
  }, [inFilePlaybackSync, playbackClock, playbackUrlAnchorMs, playbackHighlightMsOverride]);

  const playbackHighlightIdx = useMemo(() => {
    if (sentences.length === 0) return null;
    if (playbackClock) {
      const rawPos = playbackClock.positionMs;
      const dur = playbackClock.durationMs;
      const urlA =
        playbackUrlAnchorMs != null && Number.isFinite(playbackUrlAnchorMs)
          ? Math.floor(playbackUrlAnchorMs)
          : null;

      const overrideMs =
        playbackHighlightMsOverride != null && Number.isFinite(playbackHighlightMsOverride)
          ? playbackHighlightMsOverride
          : null;
      const overrideOk = overrideMs !== null;

      /**
       * After a recap audio jump the media clock can sit near 0 while `?t=` targets
       * deep audio — `sentenceIndexAtPlayhead(0)` pins an early row. Drive the
       * highlight from the URL anchor until the clock has moved into the file.
       */
      const playbackDeepSeekBootstrap =
        urlA != null && urlA > 4000 && rawPos + 1500 < urlA && rawPos < 800 && !overrideOk;

      let pos: number;
      if (overrideMs !== null) {
        pos = overrideMs;
      } else if (playbackDeepSeekBootstrap && urlA !== null) {
        pos = urlA;
      } else {
        pos = rawPos;
      }

      const useSyntheticHighlight =
        useSyntheticTimeline && !overrideOk && !playbackDeepSeekBootstrap;

      if (useSyntheticHighlight) {
        return computeFilePlaybackKaraokeIndex(sentences.length, pos, dur, transcriptTailMs);
      }

      const useRecapJumpIndex = overrideOk || playbackDeepSeekBootstrap;

      const direct = useRecapJumpIndex
        ? sentenceIndexAtRecapJump(sentences, pos)
        : sentenceIndexAtPlayhead(sentences, pos, 'latest-contained');
      if (direct !== null) return direct;

      const normalized = indexByNormalizedTimeline(sentences, pos, dur, transcriptTailMs);
      if (normalized !== null) return normalized;
      return computeFilePlaybackKaraokeIndex(sentences.length, pos, dur, transcriptTailMs);
    }
    if (activeMs == null) return null;
    if (!Number.isFinite(activeMs)) return null;
    // Discrete anchors (`?t=`, recap pills): gap-safe indexing so ms just before the
    // next `startMs` does not highlight the prior row.
    return sentenceIndexAtRecapJump(sentences, activeMs);
  }, [
    sentences,
    playbackClock,
    transcriptTailMs,
    activeMs,
    useSyntheticTimeline,
    playbackHighlightMsOverride,
    playbackUrlAnchorMs,
  ]);

  const syncPlaybackScroll = inFilePlaybackSync || (activeMs != null && Number.isFinite(activeMs));

  // biome-ignore lint/correctness/useExhaustiveDependencies: reset scroll dedupe when anchor context changes
  useLayoutEffect(() => {
    lastAutoCenteredSentenceRef.current = null;
  }, [meetingId, inFilePlaybackSync, activeMs, playbackHighlightMsOverride]);

  // Stick-to-bottom on every tail content change — new sentence OR partial text
  // growing inside the same sentence (the "ABC merges into prior row" path,
  // which keeps the sentence id stable). Keying only on `id` missed partial
  // growth and the last 1–2 lines would slip below the fold.
  //
  // `followLiveTail` is rAF-coalesced so a burst of partials in the same frame
  // collapses into a single `scrollTop` write that reads the freshest
  // `scrollHeight` after layout — no stutter, no missed lines.
  const liveTailKey = liveTailContentFingerprint(sentences);
  const tailFollowScheduledRef = useRef(false);
  // biome-ignore lint/correctness/useExhaustiveDependencies: scroll on tail content change
  useLayoutEffect(() => {
    if (isLiveCaptionMode) return;
    if (inFilePlaybackSync || activeMs !== null) return;
    if (!isLiveTailFollowMode) return;
    if (!atBottom) return;
    followLiveTail(scrollRef.current, suppressScrollHandlerUntilRef, tailFollowScheduledRef);
  }, [
    liveTailKey,
    atBottom,
    activeMs,
    inFilePlaybackSync,
    isLiveTailFollowMode,
    isLiveCaptionMode,
  ]);

  // Resize / fonts / split-pane layout can shift scroll metrics without the user scrolling away.
  useEffect(() => {
    const el = scrollRef.current;
    if (!el) return;
    const ro = new ResizeObserver(() => {
      if (!isLiveTailFollowModeRef.current) return;
      if (!atBottomRef.current) return;
      followLiveTail(el, suppressScrollHandlerUntilRef, tailFollowScheduledRef);
    });
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const liveRowCount = isLiveCaptionMode ? finalSentences.length : sentences.length;
  const shouldVirtualize = liveRowCount > VIRTUALIZATION_THRESHOLD_ROWS;

  // ── Virtualization state ─────────────────────────────────────────────────
  // Below the threshold we render the full list (no risk to active-line scroll
  // alignment). Above it, we only render rows whose estimated `top` falls
  // within `[scrollTop − overscan, scrollTop + viewport + overscan]`.
  //
  // Row heights are tracked **per row** in `rowHeightCacheRef` (keyed by
  // sentence id) so the virtualizer's spacer math reflects real layout once
  // a row has been on screen even once. Unmeasured rows fall back to the
  // estimator. This is what keeps the rendered slice anchored to `scrollTop`
  // as the user scrolls past rows of varying length — without it, a uniform
  // estimate makes the visible content slip in virtual space and the user
  // perceives the scroll as glitchy or "snapping".
  const rowEstimatorRef = useRef(new RowHeightEstimator(DEFAULT_ESTIMATED_ROW_HEIGHT_PX));
  const rowHeightCacheRef = useRef<Map<string, number>>(new Map());
  const sentencesRef = useRef<Sentence[]>(sentences);
  const [scrollTopPx, setScrollTopPx] = useState(0);
  const [viewportPx, setViewportPx] = useState(0);
  // Bumped whenever the cache is updated; included in `useMemo` deps so the
  // window recomputes against the latest measurements.
  const [heightCacheVersion, setHeightCacheVersion] = useState(0);

  useLayoutEffect(() => {
    sentencesRef.current = sentences;
  }, [sentences]);

  // Reset per-row heights and the estimator when the underlying meeting
  // changes — the new meeting has different sentences and likely different
  // layout (longer/shorter speakers, different font fallback timing).
  // biome-ignore lint/correctness/useExhaustiveDependencies: `meetingId` is the intentional reset trigger; refs are read inside.
  useEffect(() => {
    rowHeightCacheRef.current = new Map();
    rowEstimatorRef.current = new RowHeightEstimator(DEFAULT_ESTIMATED_ROW_HEIGHT_PX);
    setHeightCacheVersion(0);
  }, [meetingId]);

  // Resize observer drives both viewport height tracking AND row re-measurement
  // (rows wrap differently when the container width changes, so the cached
  // heights from the prior width become stale and the virtualizer spacer math
  // drifts). The cache version bump is what re-runs the measurement effect.
  const [containerSizeVersion, setContainerSizeVersion] = useState(0);
  useLayoutEffect(() => {
    const el = scrollRef.current;
    if (!el) return;
    const sync = () => {
      setViewportPx(el.clientHeight);
      setContainerSizeVersion((v) => v + 1);
    };
    sync();
    const ro = new ResizeObserver(sync);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const getRowHeight = useCallback((index: number): number => {
    const id = sentencesRef.current[index]?.id;
    const cached = id ? rowHeightCacheRef.current.get(id) : undefined;
    if (cached !== undefined) return cached;
    return rowEstimatorRef.current.current;
  }, []);

  // biome-ignore lint/correctness/useExhaustiveDependencies: `heightCacheVersion` is the cache-invalidation trigger; read indirectly via `getRowHeight`.
  let virtualWindow = useMemo(() => {
    if (!shouldVirtualize) {
      return {
        firstIndex: 0,
        endIndex: liveRowCount,
        topSpacerPx: 0,
        bottomSpacerPx: 0,
      };
    }
    return computeVirtualWindowFromHeights({
      totalRows: liveRowCount,
      scrollTopPx,
      viewportPx,
      getRowHeight,
      overscanRows: 24,
    });
  }, [shouldVirtualize, liveRowCount, scrollTopPx, viewportPx, getRowHeight, heightCacheVersion]);

  // Keep the playback-highlighted row inside the rendered window so
  // `scrollIntoView` always lands on a real DOM node.
  if (shouldVirtualize && playbackHighlightIdx !== null) {
    virtualWindow = expandWindowToIncludeIndexWithHeights(
      virtualWindow,
      playbackHighlightIdx,
      getRowHeight,
      sentences.length
    );
  }

  // When following the live tail OR when the user has parked the scroll at
  // the bottom (e.g. just pressed "Jump to bottom"), keep the last row inside
  // the rendered window so the bottom spacer collapses to 0. Without this the
  // virtual scroll height stays an *estimate* and a smooth `scrollIntoView`
  // lands a few hundred px short of the true end on long sessions.
  if (shouldVirtualize && (isLiveTailFollowMode || atBottom) && liveRowCount > 0) {
    virtualWindow = expandWindowToIncludeIndexWithHeights(
      virtualWindow,
      liveRowCount - 1,
      getRowHeight,
      liveRowCount
    );
  }

  /**
   * Measure currently-rendered rows after each layout, updating the per-id
   * cache and the running estimator. The cache version bumps only when a
   * height value actually changes (or a brand-new row is observed) so we do
   * not trigger a re-render storm on every scroll event when measurements
   * are stable.
   *
   * Triggers, in priority order:
   *   1. `containerSizeVersion` — width changed (rows re-wrap) or viewport
   *      changed.
   *   2. Virtual window slid (`firstIndex` / `endIndex` changed) — new rows
   *      came into the rendered slice.
   *   3. `sentences.length` increased — a new row appended (final landing or
   *      a partial promoted to its own row).
   *
   * We deliberately do **not** re-run when only the tail row's text grows
   * (i.e. partial events that merge into the in-flight sentence). At ~3 Hz
   * during live captions that used to force a full layout flush each
   * partial, ~30 forced reflows per second on a long meeting; on Windows
   * WebView2 with 300+ rows that landed in the user-visible latency budget.
   * The tail's height drift never affects the bottom spacer because the
   * virtualizer expands the window to include the last index whenever the
   * user is parked at the bottom (`isLiveTailFollowMode || atBottom`), so
   * the spacer is 0 there regardless of the cached value.
   */
  // biome-ignore lint/correctness/useExhaustiveDependencies: trigger conditions
  useLayoutEffect(() => {
    if (!shouldVirtualize) return;
    const el = scrollRef.current;
    if (!el) return;
    const cache = rowHeightCacheRef.current;
    let renderedIdx = virtualWindow.firstIndex;
    let changed = false;
    for (const child of Array.from(el.children) as HTMLElement[]) {
      const testid = child.dataset.testid;
      if (
        testid === 'transcript-top-spacer' ||
        testid === 'transcript-bottom-spacer' ||
        testid === 'transcript-bottom-marker'
      ) {
        continue;
      }
      const h = child.offsetHeight;
      const id = sentences[renderedIdx]?.id;
      renderedIdx++;
      if (!id || h <= 0) continue;
      const prev = cache.get(id);
      if (prev === undefined || Math.abs(prev - h) >= 1) {
        cache.set(id, h);
        changed = true;
        if (!rowEstimatorRef.current.isFrozen) rowEstimatorRef.current.observe(h);
      }
    }
    if (changed) {
      setHeightCacheVersion((v) => v + 1);
    }
  }, [
    shouldVirtualize,
    virtualWindow.firstIndex,
    virtualWindow.endIndex,
    sentences.length,
    containerSizeVersion,
  ]);

  /**
   * Anchor compensation. When per-row measurements land for rows ABOVE the
   * current viewport, `topSpacerPx` changes for the same `firstIndex` — that
   * would shift the visible content under the user's cursor. We adjust
   * `scrollTop` by the delta so the rendered slice stays locked to the
   * screen. Only active when `firstIndex` is unchanged between renders
   * (otherwise the change is user-driven scrolling, not measurement drift).
   */
  const lastWindowRef = useRef<{ firstIndex: number; topSpacerPx: number }>({
    firstIndex: 0,
    topSpacerPx: 0,
  });
  useLayoutEffect(() => {
    if (!shouldVirtualize) {
      lastWindowRef.current = { firstIndex: 0, topSpacerPx: 0 };
      return;
    }
    const el = scrollRef.current;
    if (!el) return;
    const last = lastWindowRef.current;
    lastWindowRef.current = {
      firstIndex: virtualWindow.firstIndex,
      topSpacerPx: virtualWindow.topSpacerPx,
    };
    if (last.firstIndex !== virtualWindow.firstIndex) return;
    const delta = virtualWindow.topSpacerPx - last.topSpacerPx;
    if (Math.abs(delta) < 1) return;
    suppressScrollHandlerUntilRef.current = Math.max(
      suppressScrollHandlerUntilRef.current,
      Date.now() + 120
    );
    el.scrollTop += delta;
    setScrollTopPx(el.scrollTop);
  }, [shouldVirtualize, virtualWindow.firstIndex, virtualWindow.topSpacerPx]);

  // biome-ignore lint/correctness/useExhaustiveDependencies: `heightCacheVersion` re-runs after virtual row measure so we can fine-tune scroll once real heights land.
  useLayoutEffect(() => {
    if (!syncPlaybackScroll || !sentences.length || playbackHighlightIdx === null) return;

    const activeSentence = sentences[playbackHighlightIdx];
    if (!activeSentence) return;

    const instantDeepLinkScroll =
      (playbackHighlightMsOverride != null && Number.isFinite(playbackHighlightMsOverride)) ||
      scrollDeepLinkPlaybackBootstrap ||
      (!inFilePlaybackSync && activeMs != null && Number.isFinite(activeMs) && showJumpFlash);

    const sc = scrollRef.current;
    if (!sc) return;

    const runWhenSized = (frame: number) => {
      const s = scrollRef.current;
      if (!s) return;
      const viewH = s.clientHeight > 0 ? s.clientHeight : viewportPx;
      if (viewH <= 0 && frame < 24) {
        requestAnimationFrame(() => runWhenSized(frame + 1));
        return;
      }
      if (viewH <= 0) return;

      if (instantDeepLinkScroll) {
        suppressScrollHandlerUntilRef.current = Date.now() + 650;
        transcriptShellRef.current?.scrollIntoView({
          block: 'nearest',
          behavior: 'instant',
        });
        const nextTop = scrollTopToCenterRowIndex(
          playbackHighlightIdx,
          sentences.length,
          viewH,
          getRowHeight
        );
        s.scrollTop = nextTop;
        setScrollTopPx(nextTop);
        lastAutoCenteredSentenceRef.current = activeSentence.id;
        setAtBottom(false);

        const flushRowCenter = (): boolean => {
          const s2 = scrollRef.current;
          const r = activeLineRef.current;
          const shell = transcriptShellRef.current;
          if (!s2 || !r || s2.clientHeight <= 0) return false;
          scrollRowToCenterInTranscriptShell(shell, s2, r);
          setScrollTopPx(s2.scrollTop);
          return true;
        };

        if (shouldVirtualize) {
          let settleFrame = 0;
          const settle = () => {
            settleFrame++;
            flushRowCenter();
            if (settleFrame < 14) {
              requestAnimationFrame(settle);
            }
          };
          requestAnimationFrame(() => {
            requestAnimationFrame(settle);
          });
        } else if (activeLineRef.current) {
          flushRowCenter();
        }
        return;
      }

      if (lastAutoCenteredSentenceRef.current === activeSentence.id) return;

      suppressScrollHandlerUntilRef.current = Date.now() + 650;
      const row = activeLineRef.current;
      if (row) {
        scrollRowToCenterInTranscriptShell(transcriptShellRef.current, s, row);
        setScrollTopPx(s.scrollTop);
        lastAutoCenteredSentenceRef.current = activeSentence.id;
      }
    };

    runWhenSized(0);
  }, [
    syncPlaybackScroll,
    sentences,
    playbackHighlightIdx,
    activeMs,
    inFilePlaybackSync,
    playbackHighlightMsOverride,
    scrollDeepLinkPlaybackBootstrap,
    showJumpFlash,
    getRowHeight,
    shouldVirtualize,
    viewportPx,
    heightCacheVersion,
  ]);

  const hadPlaybackOverrideRef = useRef(false);
  useLayoutEffect(() => {
    const on = playbackHighlightMsOverride != null && Number.isFinite(playbackHighlightMsOverride);
    if (hadPlaybackOverrideRef.current && !on) {
      lastAutoCenteredSentenceRef.current = null;
    }
    hadPlaybackOverrideRef.current = on;
  }, [playbackHighlightMsOverride]);

  /**
   * Deep-link scroll runs before the virtualized row sometimes mounts (or before
   * row heights are measured). Re-run when the highlight index / measurements change
   * so the cited line lands in the transcript shell viewport.
   */
  // biome-ignore lint/correctness/useExhaustiveDependencies: heightCacheVersion/viewportPx must re-run after virtualizer measures so the row exists
  useLayoutEffect(() => {
    const instantDeep =
      (playbackHighlightMsOverride != null && Number.isFinite(playbackHighlightMsOverride)) ||
      scrollDeepLinkPlaybackBootstrap ||
      (!inFilePlaybackSync && activeMs != null && Number.isFinite(activeMs) && showJumpFlash);
    if (!instantDeep || playbackHighlightIdx === null) return;

    const tryShellCenter = (frame: number) => {
      const sc = scrollRef.current;
      const shell = transcriptShellRef.current;
      const row = activeLineRef.current;
      if (!sc || !shell) return;
      if (!row) {
        if (shouldVirtualize && frame < 32) {
          requestAnimationFrame(() => tryShellCenter(frame + 1));
        }
        return;
      }
      suppressScrollHandlerUntilRef.current = Math.max(
        suppressScrollHandlerUntilRef.current,
        Date.now() + 650
      );
      scrollRowToCenterInTranscriptShell(shell, sc, row);
      setScrollTopPx(sc.scrollTop);
      if (shouldVirtualize && frame < 8) {
        requestAnimationFrame(() => tryShellCenter(frame + 1));
      }
    };

    tryShellCenter(0);
  }, [
    playbackHighlightIdx,
    playbackHighlightMsOverride,
    scrollDeepLinkPlaybackBootstrap,
    activeMs,
    showJumpFlash,
    inFilePlaybackSync,
    shouldVirtualize,
    heightCacheVersion,
    viewportPx,
  ]);

  /**
   * Scroll handler is rAF-throttled so a flurry of native scroll events
   * (≈ 60+ per second on a high-DPI trackpad) results in at most one React
   * re-render per frame. Without this the virtualizer recomputed its window
   * on every notch, which was the dominant source of the "scrolling feels
   * glitchy" complaint on long sessions.
   */
  const scrollFrameScheduledRef = useRef(false);
  const handleScroll = useCallback(() => {
    if (scrollFrameScheduledRef.current) return;
    scrollFrameScheduledRef.current = true;
    requestAnimationFrame(() => {
      scrollFrameScheduledRef.current = false;
      const el = scrollRef.current;
      if (!el) return;
      if (Date.now() < suppressScrollHandlerUntilRef.current) return;
      setScrollTopPx(el.scrollTop);
      const dist = distanceFromBottom(el);
      setAtBottom((prev) => {
        if (dist <= 8) return true;
        if (dist >= 96) return false;
        return prev;
      });
    });
  }, []);

  /**
   * Jump-to-bottom request flag. We can't `scrollIntoView` immediately on
   * click for virtualized lists: the last row only exists in the DOM after
   * the next render (we expand `virtualWindow` to include it once `atBottom`
   * flips to true). The layout effect below picks up the request after the
   * expanded render and re-applies `scrollTop = scrollHeight` until it stays
   * stable across two consecutive frames — that absorbs every relayout
   * cascade (mount-rise animation, font metrics settling, virtualizer
   * recomputing after the synthetic scroll) so the view truly lands at the
   * last sentence on Echo as well as Audio Playback.
   */
  const pendingJumpToBottomRef = useRef(false);
  const scrollToBottom = useCallback(() => {
    suppressScrollHandlerUntilRef.current = Date.now() + SMOOTH_JUMP_SUPPRESS_MS;
    pendingJumpToBottomRef.current = true;
    setAtBottom(true);
  }, []);

  useLayoutEffect(() => {
    if (!pendingJumpToBottomRef.current) return;
    const el = scrollRef.current;
    if (!el) {
      pendingJumpToBottomRef.current = false;
      return;
    }
    pendingJumpToBottomRef.current = false;
    let frames = 0;
    const MAX_FRAMES = 10;
    let stable = 0;
    let lastHeight = -1;
    const settle = () => {
      const inner = scrollRef.current;
      if (!inner) return;
      suppressScrollHandlerUntilRef.current = Math.max(
        suppressScrollHandlerUntilRef.current,
        Date.now() + 60
      );
      inner.scrollTop = inner.scrollHeight;
      const h = inner.scrollHeight;
      if (h === lastHeight) {
        stable++;
        if (stable >= 2) return;
      } else {
        stable = 0;
        lastHeight = h;
      }
      frames++;
      if (frames >= MAX_FRAMES) return;
      requestAnimationFrame(settle);
    };
    settle();
  });

  const handleWheel = useCallback((e: WheelEvent<HTMLDivElement>) => {
    if (Date.now() < suppressScrollHandlerUntilRef.current) return;
    if (Math.abs(e.deltaY) < Math.abs(e.deltaX)) return;
    if (e.deltaY >= 0) return;
    const el = scrollRef.current;
    if (!el) return;
    if (distanceFromBottom(el) > 24) setAtBottom(false);
  }, []);

  const useViewportHeight = layout === 'viewport';
  const shellHeightPx = useLiveTranscriptShellHeightPx(useViewportHeight);
  const shellHeightCss = `${shellHeightPx}px`;
  const fillColumn = layout === 'column-fill';

  const canEdit = enableSpeakerActions && !!meetingId;

  const renderEditControlsForSentence = useCallback(
    (s: Sentence) =>
      canEdit && editingSentenceId === s.id ? (
        <div className="ml-14 mt-1 flex items-center gap-2">
          <select
            value={targetSpeakerId}
            onChange={(e) => setTargetSpeakerId(e.target.value)}
            className="glass-input rounded px-2 py-1 text-xs"
            style={{ color: 'var(--lumen-text-primary)' }}
          >
            <option value="">Unassigned</option>
            <optgroup label="This meeting">
              {speakers.map((sp) => (
                <option key={sp.id} value={sp.id}>
                  {sp.name?.trim() || sp.label}
                </option>
              ))}
            </optgroup>
            {dropdownVoiceProfiles.length > 0 && (
              <optgroup label="Voice library">
                {dropdownVoiceProfiles.map((vp) => (
                  <option key={`vp:${vp.id}`} value={`vp:${vp.id}`}>
                    {vp.name}
                  </option>
                ))}
              </optgroup>
            )}
          </select>
          <button
            type="button"
            className="rounded px-2 py-1 text-xs lumen-interactive-hover"
            style={{ color: 'var(--lumen-text-secondary)' }}
            onClick={() => {
              if (!meetingId) return;
              void (async () => {
                let r: { ok: boolean };
                if (targetSpeakerId.startsWith('vp:')) {
                  const vpId = targetSpeakerId.slice(3);
                  r = await invokeWithFeedback<void>('assign_sentence_to_voice_profile', {
                    meeting_id: meetingId,
                    meetingId,
                    start_ms: s.startMs,
                    startMs: s.startMs,
                    end_ms: s.endMs,
                    endMs: s.endMs,
                    voice_profile_id: vpId,
                    voiceProfileId: vpId,
                  });
                } else {
                  r = await invokeWithFeedback<void>('assign_sentence_speaker', {
                    meeting_id: meetingId,
                    meetingId,
                    start_ms: s.startMs,
                    startMs: s.startMs,
                    end_ms: s.endMs,
                    endMs: s.endMs,
                    speaker_id: targetSpeakerId || null,
                    speakerId: targetSpeakerId || null,
                  });
                }
                if (r.ok) {
                  setEditingSentenceId(null);
                  refreshTranscriptDelta(meetingId);
                }
              })();
            }}
          >
            Apply
          </button>
          <button
            type="button"
            className="rounded px-2 py-1 text-xs lumen-interactive-hover"
            style={{ color: 'var(--lumen-text-muted)' }}
            onClick={() => setEditingSentenceId(null)}
          >
            Cancel
          </button>
        </div>
      ) : null,
    [canEdit, dropdownVoiceProfiles, editingSentenceId, meetingId, speakers, targetSpeakerId]
  );

  const renderLiveCaptionRow = useCallback(
    (s: Sentence, _idx: number) => {
      const speakerName = displaySpeakerName(s.speakerId, speakerMap, order);
      const speakerStatus = s.speakerId
        ? speakerStatusMap.get(s.speakerId) || 'unknown'
        : 'unknown';
      const speakerMetaTitle = buildSpeakerMetaTitle(
        speakerStatus,
        s.speakerUpdateReason,
        s.speakerUpdatedAt,
        enableSpeakerActions
      );
      return (
        <TranscriptSentenceRow
          key={s.id}
          sentence={s}
          speakerName={speakerName}
          color={speakerColor(s.speakerId, order)}
          displayMs={s.startMs}
          formatTime={formatTime}
          isLatest={false}
          isSpeakingNow={false}
          speakerMetaTitle={speakerMetaTitle}
          canEditSpeaker={canEdit}
          onEditSpeaker={() => {
            setEditingSentenceId(s.id);
            setTargetSpeakerId(s.speakerId ?? '');
          }}
          editControls={renderEditControlsForSentence(s)}
        />
      );
    },
    [
      canEdit,
      enableSpeakerActions,
      order,
      renderEditControlsForSentence,
      speakerMap,
      speakerStatusMap,
    ]
  );

  const listIsEmpty = isLiveCaptionMode ? finalSentences.length === 0 : sentences.length === 0;
  const sentenceCount = isLiveCaptionMode ? finalSentences.length : sentences.length;

  return (
    <div
      ref={transcriptShellRef}
      className={[
        'glass flex flex-col overflow-hidden rounded-3xl',
        fillColumn ? 'min-h-0 h-full flex-1' : 'shrink-0',
      ].join(' ')}
      style={
        fillColumn
          ? undefined
          : {
              height: shellHeightCss,
              minHeight: shellHeightCss,
              maxHeight: shellHeightCss,
            }
      }
    >
      <div
        className="flex items-center justify-between border-b px-5 py-3"
        style={{ borderColor: 'var(--lumen-glass-border)' }}
      >
        <div
          className="flex items-center gap-2 text-[10px] font-medium uppercase tracking-[0.2em]"
          style={{ color: 'var(--lumen-text-tertiary)' }}
        >
          <span className="relative flex h-1.5 w-1.5">
            <span
              className="absolute inset-0 animate-ping rounded-full opacity-75"
              style={{ backgroundColor: 'var(--lumen-status-success-text)' }}
            />
            <span
              className="relative h-1.5 w-1.5 rounded-full"
              style={{ backgroundColor: 'var(--lumen-status-success-text)' }}
            />
          </span>
          Transcript
        </div>
        <div
          className="flex items-center gap-3 text-[10px]"
          style={{ color: 'var(--lumen-text-muted)' }}
        >
          {onSeek && sentenceCount > 0 && (
            <span title="Click a timestamp on any line to seek the audio">
              Tap a timestamp to jump in audio
            </span>
          )}
          {sentenceCount > 0 && (
            <span className="tabular-nums">
              {sentenceCount} {sentenceCount === 1 ? 'sentence' : 'sentences'}
            </span>
          )}
        </div>
      </div>

      <div className="relative flex-1 overflow-hidden">
        <div
          ref={scrollRef}
          onScroll={handleScroll}
          onWheel={handleWheel}
          className="h-full space-y-3 overflow-y-auto px-5 py-4 pb-16"
          aria-live={isFollowingLiveRecording ? 'polite' : undefined}
          aria-relevant={isFollowingLiveRecording ? 'additions text' : undefined}
        >
          {listIsEmpty ? (
            <p className="text-center text-xs italic" style={{ color: 'var(--lumen-text-muted)' }}>
              Listening… first words appear after ~2 seconds of speech.
            </p>
          ) : isLiveCaptionMode && meetingId ? (
            <LiveTranscriptPartialLayer
              meetingId={meetingId}
              isActive={isActive}
              finalSentences={finalSentences}
              scrollRef={scrollRef}
              atBottom={atBottom}
              isLiveTailFollowMode={isLiveTailFollowMode}
              suppressScrollHandlerUntilRef={suppressScrollHandlerUntilRef}
            >
              <LiveTranscriptLiveBody
                finalSentences={finalSentences}
                shouldVirtualize={shouldVirtualize}
                virtualWindow={virtualWindow}
                renderRow={renderLiveCaptionRow}
                speakerName={(sid) => displaySpeakerName(sid, speakerMap, order)}
                color={(sid) => speakerColor(sid, order)}
                formatTime={formatTime}
                speakerMetaTitle={(sid) => {
                  const speakerStatus = sid ? speakerStatusMap.get(sid) || 'unknown' : 'unknown';
                  return (
                    buildSpeakerMetaTitle(speakerStatus, null, null, enableSpeakerActions) ?? ''
                  );
                }}
                canEditSpeaker={canEdit}
                editingSentenceId={editingSentenceId}
                onEditSpeaker={(sentenceId, speakerId) => {
                  setEditingSentenceId(sentenceId);
                  setTargetSpeakerId(speakerId ?? '');
                }}
                renderEditControls={renderEditControlsForSentence}
              />
            </LiveTranscriptPartialLayer>
          ) : (
            <>
              {virtualWindow.topSpacerPx > 0 && (
                <div
                  style={{ height: virtualWindow.topSpacerPx }}
                  aria-hidden="true"
                  data-testid="transcript-top-spacer"
                />
              )}
              {sentences
                .slice(virtualWindow.firstIndex, virtualWindow.endIndex)
                .map((s, sliceIdx) => {
                  const idx = virtualWindow.firstIndex + sliceIdx;
                  const color = speakerColor(s.speakerId, order);
                  const isPlaybackHighlight =
                    playbackHighlightIdx !== null &&
                    idx === playbackHighlightIdx &&
                    (inFilePlaybackSync || (activeMs != null && Number.isFinite(activeMs)));
                  const isLatest = idx === sentences.length - 1;
                  const isLiveTailHighlight =
                    !inFilePlaybackSync &&
                    activeMs === null &&
                    isFollowingLiveRecording &&
                    !s.isComplete &&
                    isLatest;
                  const isSpeakingNow = isPlaybackHighlight || isLiveTailHighlight;
                  const isJumpFlash = isPlaybackHighlight && !inFilePlaybackSync && showJumpFlash;
                  const speakerName = displaySpeakerName(s.speakerId, speakerMap, order);
                  const speakerStatus = s.speakerId
                    ? speakerStatusMap.get(s.speakerId) || 'unknown'
                    : 'unknown';
                  const speakerMetaTitle = buildSpeakerMetaTitle(
                    speakerStatus,
                    s.speakerUpdateReason,
                    s.speakerUpdatedAt,
                    enableSpeakerActions
                  );
                  const seekMs = useSyntheticTimeline
                    ? (syntheticStartMs[idx] ?? s.startMs)
                    : s.startMs;
                  const displayMs =
                    useSyntheticTimeline && s.startMs <= 0 && inFilePlaybackSync
                      ? seekMs
                      : s.startMs;
                  const isThisRowEditing = canEdit && editingSentenceId === s.id;
                  const editControls = isThisRowEditing ? renderEditControlsForSentence(s) : null;
                  const rowProps = {
                    sentence: s,
                    speakerName,
                    color,
                    displayMs,
                    formatTime,
                    isLatest,
                    isSpeakingNow,
                    isPlaybackHighlight,
                    showJumpFlash: isJumpFlash,
                    speakerMetaTitle,
                    activeLineRef: isPlaybackHighlight ? activeLineRef : undefined,
                    onSeek: onSeek ? () => onSeek(seekMs) : undefined,
                    canEditSpeaker: canEdit,
                    onEditSpeaker: () => {
                      setEditingSentenceId(s.id);
                      setTargetSpeakerId(s.speakerId ?? '');
                    },
                    editControls,
                  };
                  if (isLiveTailHighlight && !s.isComplete) {
                    return <TranscriptStreamingTailRow key={s.id} {...rowProps} />;
                  }
                  return <TranscriptSentenceRow key={s.id} {...rowProps} />;
                })}
              {virtualWindow.bottomSpacerPx > 0 && (
                <div
                  style={{ height: virtualWindow.bottomSpacerPx }}
                  aria-hidden="true"
                  data-testid="transcript-bottom-spacer"
                />
              )}
            </>
          )}
          <div ref={bottomRef} data-testid="transcript-bottom-marker" />
        </div>
        {!atBottom && (
          <button
            type="button"
            onClick={scrollToBottom}
            className="absolute bottom-3 left-1/2 flex -translate-x-1/2 items-center gap-1.5 rounded-full px-3 py-1.5 text-[11px] font-medium shadow-lg transition-all hover:scale-105 active:scale-95"
            style={{
              background: 'var(--lumen-glass-fill-strong)',
              border: '1px solid var(--lumen-glass-border-strong)',
              color: 'var(--lumen-text-secondary)',
              backdropFilter: 'blur(12px)',
              WebkitBackdropFilter: 'blur(12px)',
            }}
          >
            <svg className="h-3 w-3" viewBox="0 0 20 20" fill="currentColor" aria-hidden="true">
              <path
                fillRule="evenodd"
                d="M10 3a.75.75 0 0 1 .75.75v10.638l3.96-4.158a.75.75 0 1 1 1.08 1.04l-5.25 5.5a.75.75 0 0 1-1.08 0l-5.25-5.5a.75.75 0 1 1 1.08-1.04l3.96 4.158V3.75A.75.75 0 0 1 10 3Z"
                clipRule="evenodd"
              />
            </svg>
            Jump to bottom
          </button>
        )}
      </div>
    </div>
  );
}

function buildSpeakerMetaTitle(
  status: 'auto' | 'manual' | 'unknown',
  reason: string | null,
  updatedAt: number | null,
  editable: boolean
): string {
  const statusText =
    status === 'auto' ? 'Match: Auto' : status === 'manual' ? 'Match: Manual' : 'Match: Unknown';
  void reason;
  const updatedText = updatedAt ? `Updated: ${new Date(updatedAt).toLocaleString()}` : null;
  const actionText = editable ? 'Click speaker name to change assignment' : null;
  return [statusText, updatedText, actionText].filter(Boolean).join('\n');
}
