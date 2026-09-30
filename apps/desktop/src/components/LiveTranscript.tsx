import {
  type ReactNode,
  type WheelEvent,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from 'react';
import { useCloudEntitlements } from '../hooks/useCloudEntitlements.js';
import type { HtmlMediaClockMs } from '../hooks/useHtmlMediaClock.js';
import { useIncrementalGroupedSentences } from '../hooks/useIncrementalGroupedSentences.js';
import { useSettings } from '../hooks/useSettings.js';
import { useSpeakers } from '../hooks/useSpeakers.js';
import { useStickySpeakerNumbering } from '../hooks/useStickySpeakerNumbering.js';
import { useTranscriptFinals, useTranscriptPartial } from '../hooks/useTranscript.js';
import { useVoiceTagResolver, voiceTagBudgetForSurface } from '../hooks/useVoiceTags.js';
import { judgeLiveTailScroll, useLiveTailScrollSignals } from '../lib/liveTailPin.js';
import { liveTranscriptStatusLabel } from '../lib/liveTranscriptAnnouncer.js';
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
  type RecordingPhase,
  recordingPhaseHint,
  recordingPhaseLabel,
} from '../lib/recordingPresentation.js';
import { formatRecordingClock as formatTime } from '../lib/sessionFormat.js';
import {
  isProvisionalRowSpeaker,
  speakerCaptionName,
  speakerNumberingOrder,
} from '../lib/speakerDisplay.js';
import { useStableSpeakerChromeResolvers } from '../lib/stableSpeakerChrome.js';
import {
  type Sentence,
  markSpeakerContinuations,
  sentenceIndexAtPlayhead,
  sentenceIndexAtRecapJump,
  speakerColor,
} from '../lib/transcript.js';
import {
  type TranscriptParagraphLineViewModel,
  projectTranscriptParagraphs,
} from '../lib/transcriptParagraphs.js';
import { coalesceTrailingProvisionalTurn } from '../lib/transcriptTailView.js';
import {
  DEFAULT_ESTIMATED_ROW_HEIGHT_PX,
  RowHeightEstimator,
  VIRTUALIZATION_THRESHOLD_ROWS,
  computeVirtualWindowFromHeights,
  expandWindowToIncludeIndexWithHeights,
  paragraphIndexForLineIndex,
  scrollTopToCenterRowIndex,
} from '../lib/transcriptVirtualizer.js';
import { LiveTranscriptAnnouncer } from './LiveTranscriptAnnouncer.js';
import {
  LiveTranscriptFinalsBlock,
  type TranscriptParagraphLinePropsResolver,
} from './LiveTranscriptLiveBody.js';
import { LiveTranscriptPartialLayer } from './LiveTranscriptPartialLayer.js';
import { SavedTranscriptRederiveAction } from './SavedTranscriptRederiveAction.js';
import { SessionRecoveryAction } from './SessionRecoveryAction.js';
import { mixedOwnership } from './TranscriptOwnership.js';
import type { TranscriptSentenceRowProps } from './TranscriptSentenceRow.js';
import {
  type SpeakerCorrectionAnchor,
  TranscriptSpeakerCorrectionPortal,
} from './TranscriptSpeakerAssignMenu.js';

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
  /** Review-mode per-row clip export (LUM-0120); omit during live capture. */
  onExportClip?: ((sentence: Sentence) => void) | undefined;
  /**
   * Review-mode per-line text correction (LUM-0251/owner report): the reader
   * fixes a mis-transcribed word straight from the row. Omit during live
   * capture — a hand edit racing the live engine's own rewrite of the same
   * row has no safe place to arbitrate, so the caller only wires this once
   * the meeting has stopped recording.
   */
  onEditText?: ((sentence: Sentence, nextText: string) => void | Promise<void>) | undefined;
  meetingId: string | null;
  onSeek?: (ms: number) => void;
  activeMs?: number | null;
  /** True while this transcript belongs to an actively recording meeting. */
  isFollowingLiveRecording?: boolean;
  /** Status chrome only; keep the caption stream mounted through pause and save. */
  recordingPhase?: RecordingPhase;
  /**
   * Playhead from `useHtmlMediaClock(sessionAudioElement)` while the file playback transcript is open.
   * Omit on Echo / live so highlights use `activeMs` + segment timestamps.
   */
  playbackClock?: HtmlMediaClockMs | null;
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
  /**
   * When true, each final transcript line exposes a speaker badge menu to
   * reassign only that line (session Transcript tab). Off for Pulse / playback.
   */
  enableLineSpeakerCorrection?: boolean;
  /** Hides the inner "Transcript" title when the parent page already shows one. */
  compactChrome?: boolean;
  /**
   * Controls shown in the transcript's own header row, before the line count — a meeting's
   * speakers and insights (LUM-0302), so a saved meeting spends one row, not three, before its
   * first line. The row keeps its height whether or not anything is in it yet.
   */
  toolbar?: ReactNode;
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
  onExportClip,
  onEditText,
  meetingId,
  onSeek,
  activeMs = null,
  isFollowingLiveRecording = false,
  recordingPhase = 'recording',
  playbackClock = null,
  layout = 'viewport',
  isActive = false,
  playbackHighlightMsOverride = null,
  playbackUrlAnchorMs = null,
  transcriptJumpAnchorPending = false,
  cloudLastSyncedAtUnixMs = null,
  enableLineSpeakerCorrection = false,
  compactChrome = false,
  toolbar,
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

  // Live captions must render whenever a session is actively recording — not only
  // when deep-link playhead / scroll-follow gates are clear. The partial tail
  // path is the only surface that shows in-flight partials before finals land.
  const isLiveCaptionMode = isFollowingLiveRecording && !inFilePlaybackSync;

  const finalSegments = useTranscriptFinals(meetingId, {
    isActive,
    cloudLastSyncedAtUnixMs,
  });
  // Live-caption empty state must not hide the partial tail: until the first
  // final lands, captions stream only through `transcript-partial` events.
  const livePartialSegment = useTranscriptPartial(meetingId, {
    isActive: Boolean(isActive && isLiveCaptionMode),
  });
  const { speakers, provisionalSpeakerIds, speakerMap, speakerStatusMap, speakerContinuationMap } =
    useSpeakers(meetingId);
  const { settings } = useSettings();
  const { status: cloudStatus } = useCloudEntitlements();
  const [speakerCorrectionTarget, setSpeakerCorrectionTarget] =
    useState<SpeakerCorrectionAnchor | null>(null);
  const closeSpeakerCorrection = useCallback(() => setSpeakerCorrectionTarget(null), []);
  const openSpeakerCorrection = useCallback(
    (sentence: Sentence, anchorRect: DOMRect, origin: 'line' | 'slice' = 'line') => {
      setSpeakerCorrectionTarget({
        sentenceId: sentence.id,
        startMs: sentence.startMs,
        endMs: sentence.endMs,
        currentSpeakerId: sentence.speakerId,
        anchorRect,
        scope: 'line',
        origin,
        lineCount: 1,
      });
    },
    []
  );
  /**
   * Opened from a paragraph header, so the span runs from the block's first
   * line to its last and the correction moves the whole block at once.
   */
  const openBlockSpeakerCorrection = useCallback(
    (block: { sentence: Sentence; endMs: number; lineCount: number }, anchorRect: DOMRect) => {
      setSpeakerCorrectionTarget({
        sentenceId: block.sentence.id,
        startMs: block.sentence.startMs,
        endMs: block.endMs,
        currentSpeakerId: block.sentence.speakerId,
        anchorRect,
        scope: 'block',
        origin: 'block',
        lineCount: block.lineCount,
      });
    },
    []
  );
  const speakerCorrection = useMemo(
    () =>
      enableLineSpeakerCorrection && meetingId
        ? {
            onOpen: openSpeakerCorrection,
            onOpenBlock: openBlockSpeakerCorrection,
            // A block picker is anchored to the block's first line, so these
            // two must stay mutually exclusive — sharing one id would light up
            // that line's own badge as expanded at the same time.
            openSentenceId:
              speakerCorrectionTarget?.scope === 'line' ? speakerCorrectionTarget.sentenceId : null,
            openBlockSentenceId:
              speakerCorrectionTarget?.scope === 'block'
                ? speakerCorrectionTarget.sentenceId
                : null,
            // Paired with the id above: a merged line's block and its
            // paragraph's header block can share a first line, and only the
            // span's end tells them apart (LUM-0233).
            openBlockEndMs:
              speakerCorrectionTarget?.scope === 'block' ? speakerCorrectionTarget.endMs : null,
          }
        : undefined,
    [
      enableLineSpeakerCorrection,
      meetingId,
      openBlockSpeakerCorrection,
      openSpeakerCorrection,
      speakerCorrectionTarget?.scope,
      speakerCorrectionTarget?.sentenceId,
      speakerCorrectionTarget?.endMs,
    ]
  );
  const [atBottom, setAtBottomState] = useState(isLiveTailFollowMode);
  /**
   * Whether the reader has been at the end of this list. A saved transcript
   * opens at its first line; offering "Jump to bottom" before the reader has
   * ever been at the end covered the opening lines with a control nobody asked
   * for (LUM-0302). Live, the list starts at its end, and a live list opened
   * elsewhere (a citation's deep link) still offers "New captions below".
   */
  const [reachedEnd, setReachedEnd] = useState(isLiveTailFollowMode);
  const scrollRef = useRef<HTMLDivElement>(null);
  const transcriptShellRef = useRef<HTMLDivElement>(null);
  const bottomRef = useRef<HTMLDivElement>(null);
  const activeLineRef = useRef<HTMLElement | null>(null);
  const lastAutoCenteredSentenceRef = useRef<string | null>(null);
  /** While `Date.now() < value`, ignore `onScroll` for stick-to-bottom (programmatic scroll noise). */
  const suppressScrollHandlerUntilRef = useRef(0);
  const atBottomRef = useRef(atBottom);
  const isLiveTailFollowModeRef = useRef(isLiveTailFollowMode);
  isLiveTailFollowModeRef.current = isLiveTailFollowMode;
  /**
   * Whether the list follows its newest line, written to the ref the event
   * handlers and the live layer read and to the state rendering reads, in one
   * place. Synchronising the ref from the state in an effect left it stale
   * between a render and the effect, so a handler could act on the old value.
   */
  const setAtBottom = useCallback((next: boolean) => {
    atBottomRef.current = next;
    setAtBottomState(next);
    if (next) setReachedEnd(true);
  }, []);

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

  // Hot path: grouping is O(N) over the *full* transcript. With ~1 final/sec
  // during recording, recomputing on every final cost O(N²) over the lifetime
  // of a long meeting and the user perceived it as captions getting slower.
  //
  // This used to be a second, bespoke incremental cache living here: append the
  // tail when it could, full regroup when it could not. That is why the sticky
  // row breaks of LUM-0202 never reached the screen — they were implemented in
  // `regroupIncrementally`, and the captions did not use it. A speaker-heal
  // patches a segment in place, the array differs in the middle, the bespoke
  // cache fell back to a full regroup with no memory of which rows were already
  // drawn, and the healed row was merged into the one above it. That is the
  // reported jump: words appear under an unknown speaker and then move up.
  //
  // One grouper now, the tested one. It also resumes from the last sentence
  // boundary rather than rebuilding everything when a heal lands mid-array.
  const baseFinalSentences = useIncrementalGroupedSentences(finalSegments);

  const finalSentences = useMemo(() => {
    const s = baseFinalSentences;
    if (s.length <= 1) return s;
    const echoDeepLink = !inFilePlaybackSync && activeMs != null && Number.isFinite(activeMs);
    const playbackDeepLink =
      inFilePlaybackSync &&
      ((playbackHighlightMsOverride != null && Number.isFinite(playbackHighlightMsOverride)) ||
        (playbackUrlAnchorMs != null && Number.isFinite(playbackUrlAnchorMs)));
    const forceChronological = echoDeepLink || playbackDeepLink;
    // Live recording finals stream in ingest order from Speechmatics — re-sorting
    // on every final landed reordered rows (jumpy captions) and fought the
    // partial tail pinned at the bottom. Only sort for deep-link / playback paths.
    if (isFollowingLiveRecording && !forceChronological) return s;
    if (!forceChronological && !shouldSortByTimestamp(s)) return s;
    return [...s].sort((a, b) => a.startMs - b.startMs || a.id.localeCompare(b.id));
  }, [
    baseFinalSentences,
    activeMs,
    inFilePlaybackSync,
    playbackHighlightMsOverride,
    playbackUrlAnchorMs,
    isFollowingLiveRecording,
  ]);
  // Match the speaker strip: only the authoritative backend projection drives
  // "Speaker N" labels and palette indices. Transcript-only acoustic
  // hypotheses stay `Identifying…` instead of flashing phantom numbers while
  // the evidence window settles.
  const snapshotOrder = useMemo(() => speakerNumberingOrder(speakers), [speakers]);
  // Session-sticky: once numbered, a speaker keeps their "Speaker N" even when
  // a backend fork/merge/evidence-filter reshuffles the snapshot (LUM-0055).
  const order = useStickySpeakerNumbering(meetingId, snapshotOrder);

  // The post-meeting / playback lane's fold. The live lane folds inside
  // `LiveTranscriptPartialLayer` and nowhere else; this list is what the
  // non-live list renders, and what the live lane's row counts are taken from
  // so the counts and the rendered rows cannot disagree.
  //
  // The predicate is `isProvisionalRowSpeaker`, the same one the layer uses,
  // resolved through the same `speakerCaptionName(id, speakerMap, order)` the
  // rows themselves render with. It used to be an id test here and a label test
  // there, over the same transcript (LUM-0191). It must sit below `order`: the
  // label a row resolves to depends on the numbering, so folding before it is
  // known would fold rows that are about to be named.
  const visibleFinalSentences = useMemo(() => {
    const visible = coalesceTrailingProvisionalTurn(finalSentences, (speakerId) =>
      isProvisionalRowSpeaker(speakerId, (id) => speakerCaptionName(id, speakerMap, order))
    );
    return markSpeakerContinuations(visible, speakerContinuationMap);
  }, [finalSentences, speakerContinuationMap, speakerMap, order]);
  // Playback / deep-link paths use finals only (no live partial in this pane).
  const sentences = visibleFinalSentences;
  const paragraphs = useMemo(
    () => projectTranscriptParagraphs(sentences, speakerContinuationMap),
    [sentences, speakerContinuationMap]
  );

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
  const playbackHighlightParagraphIdx = useMemo(
    () =>
      playbackHighlightIdx === null
        ? null
        : paragraphIndexForLineIndex(paragraphs, playbackHighlightIdx),
    [paragraphs, playbackHighlightIdx]
  );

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
    followLiveTail(
      scrollRef.current,
      suppressScrollHandlerUntilRef,
      tailFollowScheduledRef,
      () => isLiveTailFollowModeRef.current && atBottomRef.current
    );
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
      followLiveTail(
        el,
        suppressScrollHandlerUntilRef,
        tailFollowScheduledRef,
        () => isLiveTailFollowModeRef.current && atBottomRef.current
      );
    });
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  // Track how many sentences were present when this component first mounted so
  // we can gate the entrance animation — only rows added AFTER mount should
  // animate in. Loading a full transcript history should render instantly.
  const mountSentenceCountRef = useRef<number | null>(null);
  if (mountSentenceCountRef.current === null) {
    mountSentenceCountRef.current = isLiveCaptionMode
      ? visibleFinalSentences.length
      : sentences.length;
  }

  const paragraphRowCount = paragraphs.length;
  const shouldVirtualize = sentences.length > VIRTUALIZATION_THRESHOLD_ROWS;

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
  const paragraphsRef = useRef(paragraphs);
  const [scrollTopPx, setScrollTopPx] = useState(0);
  const [viewportPx, setViewportPx] = useState(0);
  // Bumped whenever the cache is updated; included in `useMemo` deps so the
  // window recomputes against the latest measurements.
  const [heightCacheVersion, setHeightCacheVersion] = useState(0);
  const correctionTargetLineIndex = useMemo(() => {
    const sentenceId = speakerCorrectionTarget?.sentenceId;
    if (!sentenceId) return null;
    const index = sentences.findIndex((sentence) => sentence.id === sentenceId);
    return index >= 0 ? index : null;
  }, [sentences, speakerCorrectionTarget?.sentenceId]);
  const tailWindowPinned = isLiveTailFollowMode && atBottom;
  const preferredLineIndex =
    playbackHighlightIdx ??
    correctionTargetLineIndex ??
    (tailWindowPinned ? Math.max(0, sentences.length - 1) : null);

  useLayoutEffect(() => {
    paragraphsRef.current = paragraphs;
  }, [paragraphs]);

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
    const id = paragraphsRef.current[index]?.key;
    const cached = id ? rowHeightCacheRef.current.get(id) : undefined;
    if (cached !== undefined) return cached;
    return rowEstimatorRef.current.current;
  }, []);

  // biome-ignore lint/correctness/useExhaustiveDependencies: `heightCacheVersion` is the cache-invalidation trigger; read indirectly via `getRowHeight`.
  let virtualWindow = useMemo(() => {
    if (!shouldVirtualize) {
      return {
        firstIndex: 0,
        endIndex: paragraphRowCount,
        topSpacerPx: 0,
        bottomSpacerPx: 0,
      };
    }
    return computeVirtualWindowFromHeights({
      totalRows: paragraphRowCount,
      scrollTopPx,
      viewportPx,
      getRowHeight,
      overscanRows: 24,
    });
  }, [
    shouldVirtualize,
    paragraphRowCount,
    scrollTopPx,
    viewportPx,
    getRowHeight,
    heightCacheVersion,
  ]);

  // Keep the playback-highlighted row inside the rendered window so
  // `scrollIntoView` always lands on a real DOM node.
  if (shouldVirtualize && playbackHighlightParagraphIdx !== null) {
    virtualWindow = expandWindowToIncludeIndexWithHeights(
      virtualWindow,
      playbackHighlightParagraphIdx,
      getRowHeight,
      paragraphs.length
    );
  }

  // When following the live tail OR when the user has parked the scroll at
  // the bottom (e.g. just pressed "Jump to bottom"), keep the last row inside
  // the rendered window so the bottom spacer collapses to 0. Without this the
  // virtual scroll height stays an *estimate* and a smooth `scrollIntoView`
  // lands a few hundred px short of the true end on long sessions.
  if (shouldVirtualize && tailWindowPinned && paragraphRowCount > 0) {
    virtualWindow = expandWindowToIncludeIndexWithHeights(
      virtualWindow,
      paragraphRowCount - 1,
      getRowHeight,
      paragraphRowCount
    );
  }

  const renderedParagraphStructureRevision = useMemo(() => {
    const first = shouldVirtualize ? virtualWindow.firstIndex : 0;
    const end = shouldVirtualize ? virtualWindow.endIndex : paragraphs.length;
    return paragraphs
      .slice(first, end)
      .map((paragraph) => {
        const lastLineKey = paragraph.lines.at(-1)?.key ?? '';
        return `${paragraph.key}:${paragraph.lines.length}:${lastLineKey}`;
      })
      .join('|');
  }, [paragraphs, shouldVirtualize, virtualWindow.firstIndex, virtualWindow.endIndex]);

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
   * The tail's height drift never affects the bottom spacer while the user is
   * both following live and still parked at the bottom: that state expands
   * the window to the last index, so the spacer is 0 regardless of the cached
   * value. Scrolling upward suspends the tail preference and lets the bounded
   * child window follow the reader.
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
      const id = paragraphs[renderedIdx]?.key;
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
    paragraphs.length,
    renderedParagraphStructureRevision,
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

  useLayoutEffect(() => {
    // Window changes mount/unmount line DOM without changing paragraph VMs.
    void virtualWindow.firstIndex;
    void virtualWindow.endIndex;
    if (playbackHighlightIdx === null || playbackHighlightParagraphIdx === null) {
      activeLineRef.current = null;
      return;
    }
    const line = paragraphs[playbackHighlightParagraphIdx]?.lines.find(
      (candidate) => candidate.sourceIndex === playbackHighlightIdx
    );
    const element = line
      ? transcriptShellRef.current?.querySelector<HTMLElement>(`#${line.domId}`)
      : null;
    activeLineRef.current = element ?? null;
  }, [
    paragraphs,
    playbackHighlightIdx,
    playbackHighlightParagraphIdx,
    virtualWindow.firstIndex,
    virtualWindow.endIndex,
  ]);

  // biome-ignore lint/correctness/useExhaustiveDependencies: `heightCacheVersion` re-runs after virtual row measure so we can fine-tune scroll once real heights land.
  useLayoutEffect(() => {
    if (
      !syncPlaybackScroll ||
      !sentences.length ||
      playbackHighlightIdx === null ||
      playbackHighlightParagraphIdx === null
    ) {
      return;
    }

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
          playbackHighlightParagraphIdx,
          paragraphs.length,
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
    playbackHighlightParagraphIdx,
    paragraphs.length,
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
  const followListChange = useCallback(() => {
    if (!isLiveTailFollowModeRef.current || !atBottomRef.current) return;
    followLiveTail(
      scrollRef.current,
      suppressScrollHandlerUntilRef,
      tailFollowScheduledRef,
      () => isLiveTailFollowModeRef.current && atBottomRef.current
    );
  }, []);
  const scrollSignals = useLiveTailScrollSignals(scrollRef, followListChange);
  const handleScroll = useCallback(() => {
    const el = scrollRef.current;
    if (!el) return;
    // Read on every event, our own scrolls included, so a list change is
    // charged to the scroll that follows it and to no later one.
    const signals = scrollSignals.take();
    const following = isLiveTailFollowModeRef.current;
    const reader = following && signals.readerActive;
    // Our own scroll is ignored for a moment after we make it — but not a
    // reader's: a key press or wheel notch landing in that moment used to be
    // dropped, and the next caption pulled the reader back down.
    if (!reader && Date.now() < suppressScrollHandlerUntilRef.current) return;
    // Judged on the event, not a frame later, so a follow already queued for
    // the next frame sees the reader's decision instead of undoing it.
    // Outside the live tail nothing moves under the reader, and the old
    // 8/96 px rule applies unchanged.
    const verdict = judgeLiveTailScroll(atBottomRef.current, {
      distancePx: distanceFromBottom(el),
      readerActive: reader,
      contentChanged: following && signals.contentChanged,
    });
    if (verdict.pinned !== atBottomRef.current) setAtBottom(verdict.pinned);
    if (verdict.repin) {
      followLiveTail(
        el,
        suppressScrollHandlerUntilRef,
        tailFollowScheduledRef,
        () => isLiveTailFollowModeRef.current && atBottomRef.current
      );
    }
    if (scrollFrameScheduledRef.current) return;
    scrollFrameScheduledRef.current = true;
    requestAnimationFrame(() => {
      scrollFrameScheduledRef.current = false;
      const current = scrollRef.current;
      if (current) setScrollTopPx(current.scrollTop);
    });
  }, [scrollSignals, setAtBottom]);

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
    scrollSignals.forget();
    suppressScrollHandlerUntilRef.current = Date.now() + SMOOTH_JUMP_SUPPRESS_MS;
    pendingJumpToBottomRef.current = true;
    setAtBottom(true);
  }, [setAtBottom, scrollSignals]);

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

  // Outside the live tail a scroll leaves the bottom only at 96 px; an upward
  // wheel shows "Jump to bottom" once the view is 24 px up. (While following
  // the live tail, the scroll verdict above already applies that 24 px rule.)
  const handleWheel = useCallback(
    (e: WheelEvent<HTMLDivElement>) => {
      if (Date.now() < suppressScrollHandlerUntilRef.current) return;
      if (Math.abs(e.deltaY) < Math.abs(e.deltaX)) return;
      if (e.deltaY >= 0) return;
      const el = scrollRef.current;
      if (!el) return;
      if (distanceFromBottom(el) > 24) setAtBottom(false);
    },
    [setAtBottom]
  );

  const useViewportHeight = layout === 'viewport';
  const shellHeightPx = useLiveTranscriptShellHeightPx(useViewportHeight);
  const shellHeightCss = `${shellHeightPx}px`;
  const fillColumn = layout === 'column-fill';

  const speakerChromeRevision = useMemo(
    () =>
      speakers
        .map(
          (speaker) =>
            `${speaker.id}:${speaker.name?.trim() ?? ''}:${speaker.label}:${speaker.matchSource ?? speaker.match_source}`
        )
        .join('|'),
    [speakers]
  );
  const stableLiveChrome = useStableSpeakerChromeResolvers(order, speakerMap, speakerStatusMap);
  const liveCaptionSpeakerName = stableLiveChrome.speakerName;
  const liveCaptionColor = stableLiveChrome.color;
  const speakerStatusMapRef = useRef(speakerStatusMap);
  speakerStatusMapRef.current = speakerStatusMap;
  // The non-colour marker that survives the unnamed phase (LUM-0134).
  //
  // Fed the RAW grouped finals, not `visibleFinalSentences`: the coalesced view
  // hides a short unresolved run by folding it into an adjacent confirmed turn,
  // and Pulse's caption core (a separate webview, so a separate copy of the tag
  // order) folds the uncoalesced list. Deriving the alphabet from two different
  // lists made the same person `C` in Pulse and `B` here at the same moment.
  const voiceTagEligibleSpeakerIds = useMemo(() => {
    const ids = new Set(speakers.map((speaker) => speaker.id));
    for (const id of provisionalSpeakerIds) ids.add(id);
    return ids;
  }, [speakers, provisionalSpeakerIds]);
  const voiceTagBudget = voiceTagBudgetForSurface({
    isLiveCapture: isLiveCaptionMode,
    configuredMaxSpeakers: cloudStatus.managedMode
      ? cloudStatus.config?.maxSpeakers
      : settings?.maxSpeakers,
  });
  const transcriptVoiceTag = useVoiceTagResolver(
    meetingId,
    baseFinalSentences,
    voiceTagEligibleSpeakerIds,
    voiceTagBudget
  );

  const getLiveCaptionLineProps = useCallback<TranscriptParagraphLinePropsResolver>(
    (line) => {
      // Deliberately invalidate only when visible speaker chrome changes. The
      // resolver functions themselves read through refs, so per-final map/order
      // allocations do not repaint the entire transcript prefix.
      void speakerChromeRevision;
      const s = line.sentence;
      const speakerName = mixedOwnership(s)
        ? 'Multiple speakers'
        : liveCaptionSpeakerName(s.speakerId);
      const speakerStatus = s.speakerId
        ? speakerStatusMapRef.current.get(s.speakerId) || 'unknown'
        : 'unknown';
      const speakerMetaTitle = buildSpeakerMetaTitle(
        speakerStatus,
        s.speakerUpdateReason,
        s.speakerUpdatedAt
      );
      return {
        sentence: s,
        speakerName,
        speakerNameForId: liveCaptionSpeakerName,
        speakerLabelRevision: speakerChromeRevision,
        color: liveCaptionColor(s.speakerId),
        voiceTag: transcriptVoiceTag(s.speakerId),
        displayMs: s.startMs,
        formatTime,
        isLatest: false,
        isSpeakingNow: false,
        speakerMetaTitle,
        isNewRow: false,
        ...(speakerCorrection ? { speakerCorrection } : {}),
      };
    },
    [
      speakerChromeRevision,
      liveCaptionSpeakerName,
      liveCaptionColor,
      transcriptVoiceTag,
      speakerCorrection,
    ]
  );

  const getSavedLineProps = useCallback(
    (line: TranscriptParagraphLineViewModel): TranscriptSentenceRowProps => {
      const s = line.sentence;
      const idx = line.sourceIndex;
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
      const speakerName = mixedOwnership(s)
        ? 'Multiple speakers'
        : speakerCaptionName(s.speakerId, speakerMap, order);
      const speakerStatus = s.speakerId
        ? speakerStatusMap.get(s.speakerId) || 'unknown'
        : 'unknown';
      const speakerMetaTitle = buildSpeakerMetaTitle(
        speakerStatus,
        s.speakerUpdateReason,
        s.speakerUpdatedAt
      );
      const seekMs = useSyntheticTimeline ? (syntheticStartMs[idx] ?? s.startMs) : s.startMs;
      const displayMs = seekMs;
      const isNewRow =
        isFollowingLiveRecording && idx >= (mountSentenceCountRef.current ?? sentences.length);
      return {
        sentence: s,
        speakerName,
        speakerNameForId: (id) => speakerCaptionName(id, speakerMap, order),
        color,
        order,
        voiceTag: transcriptVoiceTag(s.speakerId),
        displayMs,
        isEstimatedTime: useSyntheticTimeline,
        formatTime,
        isLatest,
        isSpeakingNow,
        isLiveTail: isLiveTailHighlight,
        isPlaybackHighlight,
        showJumpFlash: isJumpFlash,
        speakerMetaTitle,
        onSeek: onSeek ? () => onSeek(seekMs) : undefined,
        isNewRow,
        ...(speakerCorrection ? { speakerCorrection } : {}),
        ...(onExportClip && s.isComplete ? { onExportClip } : {}),
        ...(onEditText && s.isComplete ? { onEditText } : {}),
      };
    },
    [
      activeMs,
      inFilePlaybackSync,
      isFollowingLiveRecording,
      onExportClip,
      onEditText,
      onSeek,
      order,
      playbackHighlightIdx,
      sentences.length,
      showJumpFlash,
      speakerCorrection,
      speakerMap,
      speakerStatusMap,
      syntheticStartMs,
      transcriptVoiceTag,
      useSyntheticTimeline,
    ]
  );

  const listIsEmpty = isLiveCaptionMode
    ? visibleFinalSentences.length === 0 && livePartialSegment == null
    : sentences.length === 0;
  const sentenceCount = isLiveCaptionMode ? visibleFinalSentences.length : sentences.length;

  return (
    <div
      ref={transcriptShellRef}
      className={[
        'flex flex-col overflow-hidden',
        fillColumn ? 'min-h-0 h-full flex-1' : 'glass shrink-0 rounded-3xl',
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
      {/*
        LUM-0164 / WCAG 4.1.3. Mounted unconditionally so the region exists in
        the accessibility tree before any content lands in it — a live region
        created at the same moment as its first message announces nothing. It
        renders no visible output and stays silent unless `isLive`.
      */}
      <LiveTranscriptAnnouncer
        isLive={isLiveCaptionMode}
        hasEvidence={sentenceCount > 0 || livePartialSegment != null}
        rowCount={sentenceCount}
        // The partial counts here because `hasEvidence` already accepts it. A
        // vendor that finalises in long pause-to-pause windows — Soniox holds
        // ~6.5 s, ElevenLabs longer — can leave the committed characters
        // unchanged across a whole milestone gap while words are visibly
        // arriving, which is the same false "transcription has stalled" in a
        // narrower window.
        charCount={
          visibleFinalSentences.reduce((total, sentence) => total + sentence.text.length, 0) +
          (livePartialSegment?.text.length ?? 0)
        }
      />

      {toolbar != null || !compactChrome || isFollowingLiveRecording || sentenceCount > 0 ? (
        <div
          className={`flex items-center justify-between gap-3 border-b px-4 ${
            toolbar != null ? 'min-h-12 py-1' : 'py-2'
          }`}
          style={{ borderColor: 'var(--lumen-glass-border)' }}
        >
          <div className="flex min-w-0 flex-1 items-center gap-2">
            {isFollowingLiveRecording ? (
              <span
                className={`lumen-pill ${recordingPhase === 'recording' ? 'lumen-pill-live' : 'lumen-pill-warn'} text-[9px]`}
              >
                {recordingPhaseLabel[recordingPhase]}
              </span>
            ) : null}
            {!compactChrome ? (
              <span
                className="text-xs font-medium"
                style={{ color: 'var(--lumen-text-secondary)' }}
              >
                Transcript
              </span>
            ) : null}
            {toolbar}
          </div>
          {sentenceCount > 0 ? (
            <span
              className="shrink-0 text-[10px] tabular-nums"
              style={{ color: 'var(--lumen-text-muted)' }}
              /*
               * LUM-0164. The queryable half of the live-region design: a
               * screen-reader user's "is this still working?" is answered when
               * they navigate here, rather than pushed on a timer. Pushing a
               * count is the flooding failure in miniature — a 30 s heartbeat
               * is 120 content-free announcements over an hour of meeting.
               * `aria-label` supplies the framing the bare number lacks.
               */
              aria-label={
                isFollowingLiveRecording && recordingPhase !== 'recording'
                  ? `${recordingPhaseLabel[recordingPhase]}, ${liveTranscriptStatusLabel(sentenceCount, false)}`
                  : liveTranscriptStatusLabel(sentenceCount, isFollowingLiveRecording)
              }
            >
              {sentenceCount} {sentenceCount === 1 ? 'line' : 'lines'}
            </span>
          ) : null}
        </div>
      ) : null}

      {/*
        LUM-0224. `isFollowingLiveRecording` is the same flag that chooses the
        streaming lane over the stored-rows lane below, so "saved" here is
        decided by the switch that already decides which renderer runs — never
        by a heuristic like "has an end time", which would put this on a live
        recording where the transcript really is live.

        Gated on rows existing so an empty or unrecoverable transcript is not
        also offered a re-attribution of nothing; that state offers
        `SessionRecoveryAction` instead, which transcribes from the audio first.

        This slot used to hold `SavedTranscriptEngineNote`, whose sentence began
        "Lumen does not listen to this recording again". The action below is
        exactly that sentence becoming false, so the note was deleted rather
        than reworded.
      */}
      {!isFollowingLiveRecording && sentenceCount > 0 && meetingId ? (
        <SavedTranscriptRederiveAction meetingId={meetingId} />
      ) : null}

      <div
        className={['relative flex-1 overflow-hidden', scrollTopPx > 8 ? 'transcript-scrolled' : '']
          .filter(Boolean)
          .join(' ')}
      >
        {/* Top scroll-shadow: shows depth when content is scrolled down */}
        <div
          className="transcript-scroll-shadow-top pointer-events-none absolute inset-x-0 top-0 z-10 h-8"
          aria-hidden="true"
        />
        <div
          ref={scrollRef}
          onScroll={handleScroll}
          onWheel={handleWheel}
          className={[
            'h-full space-y-0.5 overflow-y-auto px-4 py-3 pb-16',
            isLiveCaptionMode ? 'lumen-live-transcript-scroll' : '',
          ]
            .filter(Boolean)
            .join(' ')}
        >
          {listIsEmpty ? (
            isFollowingLiveRecording ? (
              <div className="flex flex-col items-center justify-center gap-2 py-8 text-center">
                <div
                  className="mb-1 flex h-7 w-7 items-center justify-center rounded-full"
                  style={{ background: 'var(--lumen-hover-surface)' }}
                >
                  <svg
                    viewBox="0 0 20 20"
                    fill="currentColor"
                    className="h-3.5 w-3.5"
                    style={{ color: 'var(--lumen-text-muted)' }}
                    aria-hidden="true"
                  >
                    <path d="M7 4a3 3 0 0 1 6 0v6a3 3 0 1 1-6 0V4Z" />
                    <path d="M5.5 9.643a.75.75 0 0 0-1.5 0V10c0 3.06 2.29 5.585 5.25 5.954V17.5h-1.5a.75.75 0 0 0 0 1.5h4.5a.75.75 0 0 0 0-1.5h-1.5v-1.546A6.001 6.001 0 0 0 16 10v-.357a.75.75 0 0 0-1.5 0V10a4.5 4.5 0 0 1-9 0v-.357Z" />
                  </svg>
                </div>
                <p className="text-xs font-medium" style={{ color: 'var(--lumen-text-secondary)' }}>
                  {recordingPhase === 'recording'
                    ? 'Listening…'
                    : recordingPhaseLabel[recordingPhase]}
                </p>
                <p className="text-[11px]" style={{ color: 'var(--lumen-text-muted)' }}>
                  {recordingPhaseHint[recordingPhase]}
                </p>
              </div>
            ) : (
              <div className="flex flex-col items-center justify-center gap-2 py-8 text-center">
                <p className="text-xs font-medium" style={{ color: 'var(--lumen-text-secondary)' }}>
                  No transcript available
                </p>
                {/*
                  LUM-0151: this used to be the whole empty state — no reason and
                  no next action, on sessions whose audio was still on disk and
                  recoverable. The recovery command existed with no caller.
                */}
                {meetingId ? (
                  <SessionRecoveryAction meetingId={meetingId} hasTranscript={false} />
                ) : null}
              </div>
            )
          ) : isLiveCaptionMode && meetingId ? (
            <LiveTranscriptPartialLayer
              meetingId={meetingId}
              isActive={isActive}
              // The RAW grouped finals, not `visibleFinalSentences` (LUM-0191).
              // This pane used to fold provisional runs and hand the folded
              // list down, so the layer folded a second time with a second
              // predicate and could not recover the row the commit path judges.
              // The layer is now the only place the live lane folds.
              finalSentences={finalSentences}
              // `baseFinalSentences`, not `finalSentences`: the latter is a
              // conditionally re-sorted copy, and the grouper this must agree
              // with appends to the *ingest*-last row. Under a live deep link
              // the sorted copy's last element is a different utterance
              // entirely, so the boundary would name a row the final never
              // touches.
              commitBoundarySentences={baseFinalSentences}
              scrollRef={scrollRef}
              atBottomRef={atBottomRef}
              isLiveTailFollowMode={isLiveTailFollowMode}
              tailSpeakerRevision={speakerChromeRevision}
              suppressScrollHandlerUntilRef={suppressScrollHandlerUntilRef}
              speakerContinuationMap={speakerContinuationMap}
              shouldVirtualize={shouldVirtualize}
              virtualWindow={virtualWindow}
              getLineProps={getLiveCaptionLineProps}
              preferredLineIndex={preferredLineIndex}
              preferTail={tailWindowPinned}
              scrollOffsetPx={scrollTopPx}
              geometryRevision={containerSizeVersion}
            />
          ) : (
            <LiveTranscriptFinalsBlock
              meetingId={meetingId}
              paragraphs={paragraphs}
              shouldVirtualize={shouldVirtualize}
              virtualWindow={virtualWindow}
              getLineProps={getSavedLineProps}
              preferredLineIndex={preferredLineIndex}
              scrollOffsetPx={scrollTopPx}
              scrollRef={scrollRef}
              geometryRevision={containerSizeVersion}
            />
          )}
          <div
            ref={bottomRef}
            className={isLiveCaptionMode ? 'lumen-live-transcript-anchor' : ''}
            data-testid="transcript-bottom-marker"
            aria-hidden={isLiveCaptionMode ? true : undefined}
          />
        </div>
        {speakerCorrectionTarget && meetingId ? (
          <TranscriptSpeakerCorrectionPortal
            // A picker opened for another line starts afresh: its tick, typed
            // name and pending confirmation belonged to the line before.
            key={`${speakerCorrectionTarget.scope}:${speakerCorrectionTarget.sentenceId}:${speakerCorrectionTarget.endMs}`}
            target={speakerCorrectionTarget}
            meetingId={meetingId}
            speakers={speakers}
            onClose={closeSpeakerCorrection}
          />
        ) : null}
        {!atBottom && (reachedEnd || isLiveCaptionMode) && (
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
            {isLiveCaptionMode ? 'New captions below' : 'Jump to bottom'}
          </button>
        )}
      </div>
    </div>
  );
}

function buildSpeakerMetaTitle(
  status: 'auto' | 'manual' | 'unknown',
  reason: string | null,
  updatedAt: number | null
): string {
  const statusText =
    status === 'auto' ? 'Match: Auto' : status === 'manual' ? 'Match: Manual' : 'Match: Unknown';
  void reason;
  const updatedText = updatedAt ? `Updated: ${new Date(updatedAt).toLocaleString()}` : null;
  return [statusText, updatedText].filter(Boolean).join('\n');
}
