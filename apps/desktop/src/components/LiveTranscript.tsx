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
  distanceFromBottom,
  scheduleInstantScrollToBottom,
} from '../lib/liveTranscriptScroll.js';
import {
  computeFilePlaybackKaraokeIndex,
  maxTranscriptSpanMs,
  needsSyntheticPlaybackTimeline,
} from '../lib/playbackTranscriptHighlight.js';
import {
  LIVE_TRANSCRIPT_HIGHLIGHT_LAG_MS,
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
  computeVirtualWindow,
  expandWindowToIncludeIndex,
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
  /** While `Date.now() < value`, ignore `onScroll` for stick-to-bottom (programmatic scroll noise). */
  const suppressScrollHandlerUntilRef = useRef(0);
  const atBottomRef = useRef(atBottom);
  const isLiveTailFollowModeRef = useRef(isLiveTailFollowMode);
  isLiveTailFollowModeRef.current = isLiveTailFollowMode;

  useEffect(() => {
    atBottomRef.current = atBottom;
  }, [atBottom]);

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

  const liveTailKey =
    sentences.length > 0
      ? `${sentences[sentences.length - 1]?.id}:${sentences[sentences.length - 1]?.text.length ?? 0}`
      : 'empty';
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

  useEffect(() => {
    if (!syncPlaybackScroll || didInitialPlaybackAlignRef.current) return;
    if (!sentences.length || playbackHighlightIdx === null) return;

    const timer = setTimeout(() => {
      if (activeLineRef.current) {
        activeLineRef.current.scrollIntoView({ behavior: 'smooth', block: 'center' });
        setAtBottom(false);
      }
      didInitialPlaybackAlignRef.current = true;
    }, 0);

    return () => clearTimeout(timer);
  }, [syncPlaybackScroll, sentences, playbackHighlightIdx]);

  useEffect(() => {
    if (!syncPlaybackScroll) return;
    if (!sentences.length || playbackHighlightIdx === null) return;

    const activeSentence = sentences[playbackHighlightIdx];
    if (!activeSentence) return;
    if (lastAutoCenteredSentenceRef.current === activeSentence.id) return;

    lastAutoCenteredSentenceRef.current = activeSentence.id;
    suppressScrollHandlerUntilRef.current = Date.now() + 650;
    activeLineRef.current?.scrollIntoView({ behavior: 'smooth', block: 'center' });
  }, [syncPlaybackScroll, sentences, playbackHighlightIdx]);

  // ── Virtualization state ─────────────────────────────────────────────────
  // Below the threshold we render the full list (no risk to active-line scroll
  // alignment). Above it, we only render rows whose estimated `top` falls
  // within `[scrollTop − overscan, scrollTop + viewport + overscan]`.
  const shouldVirtualize = sentences.length > VIRTUALIZATION_THRESHOLD_ROWS;
  const rowEstimatorRef = useRef(new RowHeightEstimator(DEFAULT_ESTIMATED_ROW_HEIGHT_PX));
  const [scrollTopPx, setScrollTopPx] = useState(0);
  const [viewportPx, setViewportPx] = useState(0);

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

  const lastEstimateRef = useRef(rowEstimatorRef.current.current);

  let virtualWindow = useMemo(() => {
    if (!shouldVirtualize) {
      return {
        firstIndex: 0,
        endIndex: sentences.length,
        topSpacerPx: 0,
        bottomSpacerPx: 0,
      };
    }
    return computeVirtualWindow({
      totalRows: sentences.length,
      scrollTopPx,
      viewportPx,
      estimatedRowHeightPx: rowEstimatorRef.current.current,
      overscanRows: 24,
    });
  }, [shouldVirtualize, sentences.length, scrollTopPx, viewportPx]);

  // Keep the playback-highlighted row inside the rendered window so
  // `scrollIntoView` always lands on a real DOM node.
  if (shouldVirtualize && playbackHighlightIdx !== null) {
    virtualWindow = expandWindowToIncludeIndex(
      virtualWindow,
      playbackHighlightIdx,
      rowEstimatorRef.current.current,
      sentences.length
    );
  }

  // When following the live tail OR when the user has parked the scroll at
  // the bottom (e.g. just pressed "Jump to bottom"), keep the last row inside
  // the rendered window so the bottom spacer collapses to 0. Without this the
  // virtual scroll height stays an *estimate* and a smooth `scrollIntoView`
  // lands a few hundred px short of the true end on long sessions.
  if (shouldVirtualize && (isLiveTailFollowMode || atBottom) && sentences.length > 0) {
    virtualWindow = expandWindowToIncludeIndex(
      virtualWindow,
      sentences.length - 1,
      rowEstimatorRef.current.current,
      sentences.length
    );
  }

  /**
   * Feed the row-height estimator from currently-rendered rows. Sampling is
   * gated on the visible window actually shifting (or the meeting/sentence
   * count changing) — otherwise this effect would run on every render and
   * sample the same rows repeatedly, which combined with the EMA can cause
   * the estimator to drift continuously and the visible content to slip
   * relative to `scrollTop` (the "auto-scrolls backwards" bug). The
   * estimator itself also caps at `ROW_HEIGHT_ESTIMATOR_MAX_OBSERVATIONS`
   * so spacer math becomes stable after a short warm-up.
   */
  // biome-ignore lint/correctness/useExhaustiveDependencies: window indices + sentence count are intentional triggers, not referenced inside.
  useLayoutEffect(() => {
    if (!shouldVirtualize) return;
    if (rowEstimatorRef.current.isFrozen) return;
    const el = scrollRef.current;
    if (!el) return;
    let sampled = 0;
    for (const child of Array.from(el.children) as HTMLElement[]) {
      if (sampled >= 8) break;
      if (child.dataset.testid === 'transcript-top-spacer') continue;
      if (child.dataset.testid === 'transcript-bottom-spacer') continue;
      const h = child.offsetHeight;
      if (h > 0) {
        rowEstimatorRef.current.observe(h);
        sampled++;
      }
    }
  }, [shouldVirtualize, virtualWindow.firstIndex, virtualWindow.endIndex, sentences.length]);

  /**
   * Anchor compensation. When the estimator shifts between renders, the top
   * spacer's height changes (`firstIndex * estimate`). Without correction the
   * rendered slice would move relative to the user's `scrollTop`, which the
   * user perceives as a sudden jump (forward if estimate shrank, backward if
   * it grew). We track the last estimate and re-apply the delta to
   * `scrollTop` so the visible rows stay anchored on the screen.
   */
  useLayoutEffect(() => {
    if (!shouldVirtualize) return;
    const el = scrollRef.current;
    if (!el) return;
    const newEstimate = rowEstimatorRef.current.current;
    const oldEstimate = lastEstimateRef.current;
    lastEstimateRef.current = newEstimate;
    if (newEstimate === oldEstimate) return;
    if (virtualWindow.firstIndex <= 0) return;
    const delta = (newEstimate - oldEstimate) * virtualWindow.firstIndex;
    if (Math.abs(delta) < 1) return;
    suppressScrollHandlerUntilRef.current = Math.max(
      suppressScrollHandlerUntilRef.current,
      Date.now() + 120
    );
    el.scrollTop += delta;
  });

  const handleScroll = useCallback(() => {
    const el = scrollRef.current;
    if (!el) return;
    // Capture scroll position for the virtualizer (cheap; React batches
    // the resulting state update). The hysteresis logic below stays the same.
    setScrollTopPx(el.scrollTop);
    if (Date.now() < suppressScrollHandlerUntilRef.current) return;
    const dist = distanceFromBottom(el);
    // Hysteresis prevents flicker when the user is near the bottom boundary.
    setAtBottom((prev) => {
      if (dist <= 8) return true;
      if (dist >= 96) return false;
      return prev;
    });
  }, []);

  /**
   * Jump-to-bottom request flag. We can't `scrollIntoView` immediately on
   * click for virtualized lists: the last row only exists in the DOM after
   * the next render (we expand `virtualWindow` to include it once `atBottom`
   * flips to true). The layout effect below picks up the request after the
   * expanded render and does the actual scroll against now-accurate
   * `scrollHeight`.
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
    // `atBottom` is true and the virtualizer has expanded to include the
    // last row → `bottomSpacerPx` is 0 and `scrollHeight` is exact.
    el.scrollTop = el.scrollHeight;
    // One more frame to absorb any post-paint reflow (font metrics, content
    // measure after layout) so the final position is the true bottom.
    requestAnimationFrame(() => {
      const inner = scrollRef.current;
      if (inner) inner.scrollTop = inner.scrollHeight;
    });
    pendingJumpToBottomRef.current = false;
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
            <span className="absolute inset-0 animate-ping rounded-full bg-emerald-400 opacity-75" />
            <span className="relative h-1.5 w-1.5 rounded-full bg-emerald-400" />
          </span>
          Transcript
        </div>
        {sentences.length > 0 && (
          <span className="text-[10px] tabular-nums" style={{ color: 'var(--lumen-text-muted)' }}>
            {sentences.length} {sentences.length === 1 ? 'sentence' : 'sentences'}
          </span>
        )}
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
                  const recordingClockAligned =
                    recordingElapsedMs === undefined ||
                    recordingElapsedMs === null ||
                    !Number.isFinite(recordingElapsedMs) ||
                    s.startMs <= recordingElapsedMs - LIVE_TRANSCRIPT_HIGHLIGHT_LAG_MS;
                  const isLiveTailHighlight =
                    !inFilePlaybackSync &&
                    activeMs === null &&
                    isFollowingLiveRecording &&
                    !s.isComplete &&
                    isLatest &&
                    recordingClockAligned;
                  const isSpeakingNow = isPlaybackHighlight || isLiveTailHighlight;
                  const sentenceSpanClass = `${s.isComplete ? '' : 'opacity-90'} ${isPlaybackHighlight ? 'font-semibold' : ''} ${isSpeakingNow ? 'transcript-active inline' : ''}`;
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
                            <button
                              type="button"
                              onClick={() => onSeek(seekMs)}
                              className="inline text-left"
                              title="Seek playback to this segment"
                            >
                              <span className={sentenceSpanClass} style={color.lineStyle}>
                                {s.text}
                                {!s.isComplete && (
                                  <span
                                    className="ml-1 inline-block h-3 w-[2px] animate-pulse align-middle"
                                    style={{ background: 'var(--lumen-text-muted)' }}
                                  />
                                )}
                              </span>
                            </button>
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
                            className="rounded px-2 py-1 text-xs hover:bg-white/[0.08]"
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
                            className="rounded px-2 py-1 text-xs hover:bg-white/[0.08]"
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
          <div ref={bottomRef} />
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
