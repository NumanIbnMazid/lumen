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
import { useTranscript } from '../hooks/useTranscript.js';
import { invokeWithFeedback } from '../lib/invokeWithFeedback.js';
import {
  SMOOTH_JUMP_SUPPRESS_MS,
  type SettleHandle,
  centerActiveLineInContainer,
  chooseSeekBehavior,
  distanceFromBottom,
  scheduleInstantScrollToBottom,
  settleActiveLineToCenter,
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
  speakerColor,
  speakerOrder,
} from '../lib/transcript.js';
import {
  DEFAULT_ESTIMATED_ROW_HEIGHT_PX,
  RowHeightEstimator,
  VIRTUALIZATION_THRESHOLD_ROWS,
  computeVirtualWindowFromHeights,
  expandWindowToIncludeIndexWithHeights,
} from '../lib/transcriptVirtualizer.js';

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
    window.addEventListener('resize', sync);
    return () => window.removeEventListener('resize', sync);
  }, [enabled]);

  return px;
}

interface Props {
  meetingId: string | null;
  onSeek?: (ms: number) => void;
  activeMs?: number | null;
  /**
   * Live recording timeline (Rust heartbeat). Gates the streaming tail glow so partial ASR leads audio less.
   * When omitted or `null`, the transcript is treated as **read-only review** (starts at the top, no stick-to-bottom).
   */
  recordingElapsedMs?: number | null;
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
}

function formatTime(ms: number): string {
  const s = Math.floor(ms / 1000);
  const m = Math.floor(s / 60);
  return `${m.toString().padStart(2, '0')}:${(s % 60).toString().padStart(2, '0')}`;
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
  recordingElapsedMs = undefined,
  playbackClock = null,
  enableSpeakerActions = false,
  layout = 'viewport',
  isActive = false,
}: Props) {
  const inFilePlaybackSync = playbackClock != null;
  /** True while Echo / Pulse-style live recording is wired (`recordingElapsedMs` is the Rust heartbeat). */
  const isFollowingLiveRecording =
    recordingElapsedMs != null && Number.isFinite(recordingElapsedMs);
  /**
   * Stick-to-bottom + live-tail highlight only while a recording is actually in
   * progress. Archived sessions pass `recordingElapsedMs={null}` from EchoTab
   * so the list starts at the top like Audio Playback; without this gate,
   * `activeMs === null` alone made every completed session look like a live
   * chat tail (scrolled to the end).
   */
  const isLiveTailFollowMode = !inFilePlaybackSync && activeMs === null && isFollowingLiveRecording;

  const { segments } = useTranscript(meetingId, { isActive });
  const { speakers, speakerMap, speakerStatusMap } = useSpeakers(meetingId);
  const [atBottom, setAtBottom] = useState(isLiveTailFollowMode);
  const [editingSentenceId, setEditingSentenceId] = useState<string | null>(null);
  const [targetSpeakerId, setTargetSpeakerId] = useState('');
  const scrollRef = useRef<HTMLDivElement>(null);
  const bottomRef = useRef<HTMLDivElement>(null);
  const activeLineRef = useRef<HTMLDivElement>(null);
  const didInitialPlaybackAlignRef = useRef(false);
  const lastAutoCenteredSentenceRef = useRef<string | null>(null);
  /**
   * Handle to the in-flight settle loop, if any. Cancelled when the
   * active sentence changes (new settle takes over) or when the
   * component unmounts. Lives at component scope so successive
   * `useLayoutEffect` runs can supersede the previous loop without
   * leaving zombies running after the user has already moved on.
   */
  const settleHandleRef = useRef<SettleHandle | null>(null);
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
   * after a deep link or a large playback jump.
   *
   * - **Echo tab (`activeMs` deep link, no playback clock)**: the parent
   *   remounts this component on every new anchor (`key={anchorParam}`),
   *   so on mount we paint the flash for ~1.6 s and then drop it.
   * - **Audio Playback tab (`playbackClock` driven)**: previously the
   *   flash was suppressed entirely because the calm `.transcript-active`
   *   pulse was assumed to be enough. In practice the calm pulse is
   *   easy to miss when the deep-link target lands well below the
   *   viewport (e.g. clicking a recap pill in the middle of a long
   *   recording) — the user just sees an unhighlighted transcript
   *   while audio plays. We now fire the flash imperatively from
   *   Effect B whenever it executes an **instant** re-center
   *   (`chooseSeekBehavior` → `'auto'`), which catches the first
   *   playback-clock landing and any large user scrub, but stays
   *   quiet during steady-state karaoke advances.
   */
  const jumpFlashTimerRef = useRef<number | null>(null);
  const [showJumpFlash, setShowJumpFlash] = useState<boolean>(
    activeMs != null && Number.isFinite(activeMs)
  );
  useEffect(() => {
    if (inFilePlaybackSync) {
      // Playback-clock-driven flashes are kicked off from Effect B
      // below; here we only handle the Echo-tab path.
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
  /** Clear any lingering flash timer when the component unmounts. */
  useEffect(() => {
    return () => {
      if (jumpFlashTimerRef.current != null) {
        window.clearTimeout(jumpFlashTimerRef.current);
        jumpFlashTimerRef.current = null;
      }
    };
  }, []);

  const sentences = useMemo(() => {
    const s = groupIntoSentences(segments);
    if (s.length <= 1) return s;
    if (!shouldSortByTimestamp(s)) return s;
    return [...s].sort((a, b) => a.startMs - b.startMs || a.id.localeCompare(b.id));
  }, [segments]);
  const order = useMemo(() => speakerOrder(sentences), [sentences]);
  const transcriptTailMs = useMemo(() => maxTranscriptSpanMs(segments), [segments]);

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

  const playbackHighlightIdx = useMemo(() => {
    if (sentences.length === 0) return null;
    if (playbackClock) {
      const pos = playbackClock.positionMs;
      const dur = playbackClock.durationMs;

      // Degenerate timestamps (e.g. all zeros): equal slices track scrubbing without skew.
      if (useSyntheticTimeline) {
        return computeFilePlaybackKaraokeIndex(sentences.length, pos, dur, transcriptTailMs);
      }

      // Usable segment times are on the same ms timeline as the WAV (`currentTime * 1000`).
      // Normalizing by `transcriptTailMs / durationMs` skews early when the file is longer than
      // the last transcript timestamp (silence tail), which keeps the highlight on the prior line.
      const direct = sentenceIndexAtPlayhead(sentences, pos, 'latest-contained');
      if (direct !== null) return direct;

      const normalized = indexByNormalizedTimeline(sentences, pos, dur, transcriptTailMs);
      if (normalized !== null) return normalized;
      return computeFilePlaybackKaraokeIndex(sentences.length, pos, dur, transcriptTailMs);
    }
    if (activeMs == null) return null;
    if (!Number.isFinite(activeMs)) return null;
    return sentenceIndexAtPlayhead(sentences, activeMs);
  }, [sentences, playbackClock, transcriptTailMs, activeMs, useSyntheticTimeline]);

  const syncPlaybackScroll = inFilePlaybackSync || (activeMs != null && Number.isFinite(activeMs));

  // biome-ignore lint/correctness/useExhaustiveDependencies: reset alignment when switching sessions or opening file karaoke
  useEffect(() => {
    didInitialPlaybackAlignRef.current = false;
    lastAutoCenteredSentenceRef.current = null;
  }, [meetingId, inFilePlaybackSync]);

  // Stick-to-bottom on new sentence only — not on every partial growth.
  // Partial text growth is handled by the ResizeObserver below, which
  // re-pins the bottom whenever the scroll container's content height
  // changes while the user is still parked at the tail. Without this
  // simplification, every partial commit re-ran `scheduleInstantScrollToBottom`,
  // which on Windows WebView2 stacked redundant scroll animations and
  // visibly stuttered the live transcript.
  const liveTailKey =
    sentences.length > 0 ? (sentences[sentences.length - 1]?.id ?? 'empty') : 'empty';
  // biome-ignore lint/correctness/useExhaustiveDependencies: scroll on new sentence
  useEffect(() => {
    if (inFilePlaybackSync || activeMs !== null) return;
    if (!isLiveTailFollowMode) return;
    if (!atBottom) return;
    scheduleInstantScrollToBottom(scrollRef.current, suppressScrollHandlerUntilRef);
  }, [liveTailKey, atBottom, activeMs, inFilePlaybackSync, isLiveTailFollowMode]);

  // Resize / fonts / split-pane layout can shift scroll metrics without the user scrolling away.
  useEffect(() => {
    const el = scrollRef.current;
    if (!el) return;
    const ro = new ResizeObserver(() => {
      if (!isLiveTailFollowModeRef.current) return;
      if (!atBottomRef.current) return;
      scheduleInstantScrollToBottom(el, suppressScrollHandlerUntilRef);
    });
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  /**
   * Centre the playback-active sentence inside the scroll container
   * whenever it changes.
   *
   * Why this is more involved than "set scrollTop and done": the
   * transcript scroll container hosts a **virtualised** list. The
   * very act of setting `scrollTop` fires a `scroll` event → React
   * state update → re-render whose new virtualization window
   * unmounts rows above the viewport and replaces them with a top
   * spacer whose height is derived from estimates (for unmeasured
   * rows) or older cached measurements (for previously-rendered
   * rows). That spacer height rarely matches the cumulative real
   * height of the rows it replaces, so every rendered row — including
   * the target we just centred — shifts up or down by tens to
   * hundreds of pixels, and the browser, seeing `scrollHeight` shrink,
   * may also clamp `scrollTop` to a smaller value than what we wrote.
   * Net result of the previous "single scroll write" fix: the row
   * was correctly highlighted, but ended up below the viewport
   * because the post-virtualization layout shift moved it there.
   *
   * Solution: a **settle loop** (`settleActiveLineToCenter`) that
   * keeps re-reading the target's `getBoundingClientRect()` each
   * animation frame and nudges `scrollTop` by the difference between
   * the target's centre and the container's centre. After two
   * consecutive frames within 4 px of centre, we stop. After 10
   * frames we stop unconditionally — under a frame budget of ~166 ms
   * the layout always converges.
   *
   * For steady-state karaoke advances we still call
   * `centerActiveLineInContainer` once with `'smooth'` behaviour so
   * the scroll feels calm; no settle loop is needed there because
   * the row delta is small (≤ 3 sentences) and the virtualization
   * window doesn't shift dramatically. Only instant jumps (deep-link
   * landings, large user scrubs) trigger the settle loop.
   */
  // biome-ignore lint/correctness/useExhaustiveDependencies: `inFilePlaybackSync` is a derived alias of `playbackClock != null`. Re-running this layout effect on every clock-object identity change would re-fire the flash on every karaoke advance.
  useLayoutEffect(() => {
    if (!syncPlaybackScroll) return;
    if (!sentences.length || playbackHighlightIdx === null) return;

    const activeSentence = sentences[playbackHighlightIdx];
    if (!activeSentence) return;
    if (lastAutoCenteredSentenceRef.current === activeSentence.id) return;

    const prevId = lastAutoCenteredSentenceRef.current;
    const prevIdx = prevId ? sentences.findIndex((s) => s.id === prevId) : -1;
    const behavior = chooseSeekBehavior(prevIdx, playbackHighlightIdx);

    lastAutoCenteredSentenceRef.current = activeSentence.id;
    didInitialPlaybackAlignRef.current = true;
    suppressScrollHandlerUntilRef.current = Date.now() + 650;

    const isTrivialStartLanding = prevIdx < 0 && playbackHighlightIdx === 0;
    if (behavior === 'auto' && inFilePlaybackSync && !isTrivialStartLanding) {
      setShowJumpFlash(true);
      if (jumpFlashTimerRef.current != null) {
        window.clearTimeout(jumpFlashTimerRef.current);
      }
      jumpFlashTimerRef.current = window.setTimeout(() => {
        setShowJumpFlash(false);
        jumpFlashTimerRef.current = null;
      }, 1600);
    }

    // Pre-measure every currently rendered row into `rowHeightCacheRef`
    // **before** we issue the scroll. Why: the scroll fires a
    // `scroll` event → `setScrollTopPx` → React re-render whose new
    // virtualization window unmounts the rows above the viewport
    // and replaces them with a single top spacer. That spacer's
    // height is `Σ getRowHeight(0..firstIndex-1)`, which falls back to
    // a 56 px **estimate** for any row not yet in
    // `rowHeightCacheRef`. The row-measurement useLayoutEffect runs
    // *after* ours in this commit, so without this pre-pass the
    // post-scroll render uses estimates for rows 35-218 and the top
    // spacer ends up tens of pixels off from the cumulative real
    // heights — every rendered row shifts and the target leaves the
    // viewport for one paint cycle (visible to the user as "lands on
    // the previous sentence and then snaps to the right one").
    // Doing the measurement here makes the very next render's spacer
    // accurate, so the layout doesn't move and the settle loop
    // converges in a single frame.
    if (shouldVirtualize && scrollRef.current) {
      const el = scrollRef.current;
      const cache = rowHeightCacheRef.current;
      let renderedIdx = virtualWindow.firstIndex;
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
        if (id && h > 0) cache.set(id, h);
      }
    }

    // Tear down any previous settle loop so we don't have two of them
    // fighting over the scroll position.
    if (settleHandleRef.current) {
      settleHandleRef.current.cancel();
      settleHandleRef.current = null;
    }

    if (behavior === 'smooth') {
      // Karaoke advance: a single smooth scroll is enough; the row
      // delta is small (≤ 3) so virtualization doesn't shift the
      // layout out from under us.
      if (centerActiveLineInContainer(scrollRef.current, activeLineRef.current, 'smooth')) {
        setAtBottom(false);
      }
      return;
    }

    // Instant jump (deep-link landing or large scrub): start the
    // settle loop so we keep correcting through the post-scroll
    // virtualization-window shift.
    setAtBottom(false);
    settleHandleRef.current = settleActiveLineToCenter(
      () => scrollRef.current,
      () => activeLineRef.current
    );
  }, [syncPlaybackScroll, sentences, playbackHighlightIdx]);

  /** Cancel any in-flight settle loop on unmount so its rAF callbacks don't fire against a stale tree. */
  useEffect(() => {
    return () => {
      if (settleHandleRef.current) {
        settleHandleRef.current.cancel();
        settleHandleRef.current = null;
      }
    };
  }, []);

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
  const shouldVirtualize = sentences.length > VIRTUALIZATION_THRESHOLD_ROWS;
  const rowEstimatorRef = useRef(new RowHeightEstimator(DEFAULT_ESTIMATED_ROW_HEIGHT_PX));
  const rowHeightCacheRef = useRef<Map<string, number>>(new Map());
  const [scrollTopPx, setScrollTopPx] = useState(0);
  const [viewportPx, setViewportPx] = useState(0);
  // Bumped whenever the cache is updated; included in `useMemo` deps so the
  // window recomputes against the latest measurements.
  const [heightCacheVersion, setHeightCacheVersion] = useState(0);

  // Reset per-row heights and the estimator when the underlying meeting
  // changes — the new meeting has different sentences and likely different
  // layout (longer/shorter speakers, different font fallback timing).
  // biome-ignore lint/correctness/useExhaustiveDependencies: `meetingId` is the intentional reset trigger; refs are read inside.
  useEffect(() => {
    rowHeightCacheRef.current = new Map();
    rowEstimatorRef.current = new RowHeightEstimator(DEFAULT_ESTIMATED_ROW_HEIGHT_PX);
    setHeightCacheVersion(0);
  }, [meetingId]);

  useLayoutEffect(() => {
    const el = scrollRef.current;
    if (!el) return;
    const sync = () => {
      setViewportPx(el.clientHeight);
    };
    sync();
    const ro = new ResizeObserver(sync);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const getRowHeight = useCallback(
    (index: number): number => {
      const id = sentences[index]?.id;
      const cached = id ? rowHeightCacheRef.current.get(id) : undefined;
      if (cached !== undefined) return cached;
      return rowEstimatorRef.current.current;
    },
    [sentences]
  );

  // biome-ignore lint/correctness/useExhaustiveDependencies: `heightCacheVersion` is the cache-invalidation trigger; read indirectly via `getRowHeight`.
  let virtualWindow = useMemo(() => {
    if (!shouldVirtualize) {
      return {
        firstIndex: 0,
        endIndex: sentences.length,
        topSpacerPx: 0,
        bottomSpacerPx: 0,
      };
    }
    return computeVirtualWindowFromHeights({
      totalRows: sentences.length,
      scrollTopPx,
      viewportPx,
      getRowHeight,
      overscanRows: 24,
    });
  }, [
    shouldVirtualize,
    sentences.length,
    scrollTopPx,
    viewportPx,
    getRowHeight,
    heightCacheVersion,
  ]);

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
  if (shouldVirtualize && (isLiveTailFollowMode || atBottom) && sentences.length > 0) {
    virtualWindow = expandWindowToIncludeIndexWithHeights(
      virtualWindow,
      sentences.length - 1,
      getRowHeight,
      sentences.length
    );
  }

  /**
   * Measure currently-rendered rows after each layout, updating the per-id
   * cache and the running estimator. The cache version bumps only when a
   * height value actually changes (or a brand-new row is observed) so we do
   * not trigger a re-render storm on every scroll event when measurements
   * are stable.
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
  }, [shouldVirtualize, virtualWindow.firstIndex, virtualWindow.endIndex, sentences]);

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
  });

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
      setScrollTopPx(el.scrollTop);
      if (Date.now() < suppressScrollHandlerUntilRef.current) return;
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

  return (
    <div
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
          {onSeek && sentences.length > 0 && (
            <span title="Click a timestamp on any line to seek the audio">
              Tap a timestamp to jump in audio
            </span>
          )}
          {sentences.length > 0 && (
            <span className="tabular-nums">
              {sentences.length} {sentences.length === 1 ? 'sentence' : 'sentences'}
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
        >
          {sentences.length === 0 ? (
            <p className="text-center text-xs italic" style={{ color: 'var(--lumen-text-muted)' }}>
              Listening… first words appear after ~2 seconds of speech.
            </p>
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
                  // The previous "wait until the recording clock has caught
                  // up to the sentence's startMs" gate strobed the highlight
                  // on/off at the heartbeat frequency (~10 Hz), because
                  // Speechmatics partials regularly report a `startMs` a
                  // few hundred ms ahead of the wall-clock heartbeat. By
                  // definition, the last in-progress sentence is the one
                  // being spoken **now** — no clock alignment is needed.
                  // Dropping the gate also removes `recordingElapsedMs`
                  // from this render path, so the rows no longer reconcile
                  // 10× per second during recording.
                  const isLiveTailHighlight =
                    !inFilePlaybackSync &&
                    activeMs === null &&
                    isFollowingLiveRecording &&
                    !s.isComplete &&
                    isLatest;
                  const isSpeakingNow = isPlaybackHighlight || isLiveTailHighlight;
                  // Flash only the row we just jumped to, and only while the
                  // one-shot timer is live. The flash sits on the same `<span>`
                  // as `.transcript-active`, so once `showJumpFlash` flips off
                  // we're back to the calm pulse without a re-render of the
                  // sentence's DOM identity.
                  // Flash fires for both Echo-tab deep links and playback-tab
                  // landings (the latter is driven by Effect B's instant
                  // re-center, see the comment on `showJumpFlash` above).
                  const isJumpFlash = isPlaybackHighlight && showJumpFlash;
                  const sentenceSpanClass = `${s.isComplete ? '' : 'opacity-90'} ${
                    isPlaybackHighlight ? 'font-semibold' : ''
                  } ${isSpeakingNow ? 'transcript-active inline' : ''} ${
                    isJumpFlash ? 'transcript-jump-flash' : ''
                  }`;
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
                  const canEdit = enableSpeakerActions && !!meetingId;
                  const seekMs = useSyntheticTimeline
                    ? (syntheticStartMs[idx] ?? s.startMs)
                    : s.startMs;
                  const displayMs =
                    useSyntheticTimeline && s.startMs <= 0 && inFilePlaybackSync
                      ? seekMs
                      : s.startMs;
                  return (
                    <div
                      key={s.id}
                      className="flex gap-3 leading-relaxed"
                      ref={isPlaybackHighlight ? activeLineRef : null}
                    >
                      {onSeek ? (
                        <>
                          <button
                            type="button"
                            onClick={() => onSeek(seekMs)}
                            className="shrink-0 pt-1 font-mono text-[10px] tabular-nums hover:underline"
                            style={color.labelStyle}
                            title="Seek playback to this time"
                          >
                            {formatTime(displayMs)}
                          </button>
                          <div className="text-left text-sm">
                            {canEdit ? (
                              <button
                                type="button"
                                className="lumen-interactive-hover mr-2 inline-flex items-center rounded-md border px-1.5 py-0.5 text-[10px] font-semibold uppercase tracking-wide"
                                style={{
                                  borderColor: 'var(--lumen-glass-border-strong)',
                                  background: 'var(--lumen-glass-fill-strong)',
                                  ...color.labelStyle,
                                }}
                                onClick={(e) => {
                                  e.stopPropagation();
                                  setEditingSentenceId(s.id);
                                  setTargetSpeakerId(s.speakerId ?? '');
                                }}
                                title={speakerMetaTitle}
                              >
                                {speakerName}
                              </button>
                            ) : (
                              <span
                                className="mr-2 inline-flex items-center rounded-md border px-1.5 py-0.5 text-[10px] font-semibold uppercase tracking-wide"
                                style={{
                                  borderColor: 'var(--lumen-glass-border-strong)',
                                  background: 'var(--lumen-glass-fill-strong)',
                                  ...color.labelStyle,
                                }}
                                title={speakerMetaTitle}
                              >
                                {speakerName}
                              </span>
                            )}
                            <span className={sentenceSpanClass} style={color.lineStyle}>
                              {s.text}
                              {!s.isComplete && (
                                <span
                                  className="ml-1 inline-block h-3 w-[2px] animate-pulse align-middle"
                                  style={{ background: 'var(--lumen-text-muted)' }}
                                />
                              )}
                            </span>
                          </div>
                        </>
                      ) : (
                        <>
                          <span
                            className="shrink-0 pt-1 font-mono text-[10px] tabular-nums"
                            style={color.labelStyle}
                          >
                            {formatTime(displayMs)}
                          </span>
                          <p className="text-sm">
                            <span
                              className="mr-2 inline-flex items-center rounded-md border px-1.5 py-0.5 text-[10px] font-semibold uppercase tracking-wide"
                              style={{
                                borderColor: 'var(--lumen-glass-border-strong)',
                                background: 'var(--lumen-glass-fill-strong)',
                                ...color.labelStyle,
                              }}
                              title={speakerMetaTitle}
                            >
                              {speakerName}
                            </span>
                            <span className={sentenceSpanClass} style={color.lineStyle}>
                              {s.text}
                              {!s.isComplete && (
                                <span
                                  className="ml-1 inline-block h-3 w-[2px] animate-pulse align-middle"
                                  style={{ background: 'var(--lumen-text-muted)' }}
                                />
                              )}
                            </span>
                          </p>
                        </>
                      )}
                      {canEdit && editingSentenceId === s.id && (
                        <div className="ml-14 mt-1 flex items-center gap-2">
                          <select
                            value={targetSpeakerId}
                            onChange={(e) => setTargetSpeakerId(e.target.value)}
                            className="glass-input rounded px-2 py-1 text-xs"
                            style={{ color: 'var(--lumen-text-primary)' }}
                          >
                            <option value="">Unassigned</option>
                            {speakers.map((sp) => (
                              <option key={sp.id} value={sp.id}>
                                {sp.name?.trim() || sp.label}
                              </option>
                            ))}
                          </select>
                          <button
                            type="button"
                            className="rounded px-2 py-1 text-xs lumen-interactive-hover"
                            style={{ color: 'var(--lumen-text-secondary)' }}
                            onClick={() => {
                              if (!meetingId) return;
                              void (async () => {
                                const r = await invokeWithFeedback<void>(
                                  'assign_sentence_speaker',
                                  {
                                    meeting_id: meetingId,
                                    meetingId,
                                    start_ms: s.startMs,
                                    startMs: s.startMs,
                                    end_ms: s.endMs,
                                    endMs: s.endMs,
                                    speaker_id: targetSpeakerId || null,
                                    speakerId: targetSpeakerId || null,
                                  }
                                );
                                if (r.ok) setEditingSentenceId(null);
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
                      )}
                    </div>
                  );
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
