import {
  type RefObject,
  createContext,
  memo,
  useContext,
  useLayoutEffect,
  useMemo,
  useRef,
} from 'react';
import { useTranscriptPartial } from '../hooks/useTranscript.js';
import type { TranscriptSegment } from '../hooks/useTranscript.js';
import { followLiveTail } from '../lib/liveTranscriptScroll.js';
import { isProvisionalRowSpeaker } from '../lib/speakerDisplay.js';
import { markSpeakerContinuations } from '../lib/transcript.js';
import type { Sentence } from '../lib/transcript.js';
import {
  type TailViewState,
  coalesceTrailingProvisionalTurn,
  resolveLiveTurnViewState,
  resolveTailViewState,
  tailPrefixCount,
  tailScrollFollowKey,
} from '../lib/transcriptTailView.js';
import {
  LiveTranscriptFinalsBlock,
  type LiveTranscriptLiveBodyProps,
} from './LiveTranscriptLiveBody.js';
import { LiveTranscriptPartialTail } from './LiveTranscriptPartialTail.js';

const EMPTY_TAIL: TailViewState = { kind: 'none' };

interface LiveTranscriptPartialLayerContextValue {
  partialSegment: TranscriptSegment | null;
  tail: TailViewState;
  /** Finals rows rendered in the stable prefix (excludes hidden trailing incomplete). */
  prefixCount: number;
}

const LiveTranscriptPartialLayerContext =
  createContext<LiveTranscriptPartialLayerContextValue | null>(null);

export function useLiveTranscriptPartialLayer(): LiveTranscriptPartialLayerContextValue {
  return (
    useContext(LiveTranscriptPartialLayerContext) ?? {
      partialSegment: null,
      tail: EMPTY_TAIL,
      prefixCount: 0,
    }
  );
}

export interface LiveTranscriptPartialLayerProps extends LiveTranscriptLiveBodyProps {
  meetingId: string;
  isActive: boolean;
  scrollRef: RefObject<HTMLDivElement | null>;
  /** Read through a ref so caption cores stay memoised without scroll-state churn. */
  atBottomRef: RefObject<boolean>;
  isLiveTailFollowMode: boolean;
  /**
   * When true, per-word partial growth uses overflow-anchor only (Pulse).
   * Structural stick-to-bottom still runs when {@link isLiveTailFollowMode}.
   */
  anchorOnlyScroll?: boolean;
  /** Bumps tail speaker chrome when assigned names change (stable-speaker Pulse path). */
  tailSpeakerRevision?: string | undefined;
  /**
   * The finals as the COMMIT path sees them — the grouper's own output, in
   * ingest order (LUM-0191).
   *
   * **Required at this boundary, and deliberately so.** It was optional, and
   * both times this ticket regressed it was because a pane could quietly not
   * pass it and fall back to the row on screen. A fallback here is
   * indistinguishable from correct wiring until a user watches their words
   * jump, so there is none: every pane states the list the commit path will
   * judge against, even when that is the same list it renders.
   *
   * `resolveLiveTurnViewState` below still accepts the boundary as optional.
   * That is not a contradiction — a caller that does not fold has no second
   * list to name, and its composition tests use the two-argument form to show
   * the differential. The obligation belongs to the pane, so it is enforced
   * where panes are wired rather than where the rule is written.
   *
   * **Invariant, load-bearing and easy to break:** the last element of this
   * list and the last element of `finalSentences` must be the *same utterance*.
   * The lane decision is taken against this list while the row is rendered into
   * `finalSentences`, so if they name different utterances the tail is decided
   * for one row and drawn into another. The trailing coalesce preserves it — a
   * merge consumes `previous + run + next`, so the merged row's tail is still
   * the last raw utterance, and a relabel does not move rows. **A re-sort does
   * not.** Pass the grouper's own output, never a reordered copy of it.
   */
  commitBoundarySentences: Sentence[];
  suppressScrollHandlerUntilRef: RefObject<number>;
}

/**
 * Isolates live partial subscription + stick-to-bottom scroll from the rest of
 * `LiveTranscript`. Only this subtree re-renders on ~3 Hz partial events, so
 * the session shell, speaker strip, and virtualized finals prefix stay stable.
 */
export const LiveTranscriptPartialLayer = memo(function LiveTranscriptPartialLayer({
  meetingId,
  isActive,
  finalSentences,
  scrollRef,
  atBottomRef,
  isLiveTailFollowMode,
  anchorOnlyScroll = false,
  tailSpeakerRevision,
  commitBoundarySentences,
  suppressScrollHandlerUntilRef,
  shouldVirtualize,
  virtualWindow,
  renderRow,
  speakerName,
  color,
  formatTime,
  speakerMetaTitle,
  voiceTag,
  speakerCorrection,
}: LiveTranscriptPartialLayerProps) {
  const partialSegment = useTranscriptPartial(meetingId, { isActive });
  const displayFinalSentences = useMemo(() => {
    // The callback can be stable while its name map changes in place.
    // Reading the revision makes confirmed-attribution updates recompute.
    void tailSpeakerRevision;
    // Coalescing keys off the resolved NAME on purpose — see
    // `isProvisionalRowSpeaker`, which is the single rule every surface folds
    // by. The voice tag (LUM-0134) is a separate, id-keyed channel and must not
    // enter here, or two provisional turns would stop coalescing.
    //
    // **This is the only place the live lane folds.** Panes hand down the raw
    // grouped finals; folding twice with two predicates is what made the tail
    // decide against one row and draw into another.
    // Marked after coalescing, because coalescing changes which rows are
    // adjacent and therefore which of them continue one another (LUM-0207).
    return markSpeakerContinuations(
      coalesceTrailingProvisionalTurn(finalSentences, (speakerId) =>
        isProvisionalRowSpeaker(speakerId, speakerName)
      )
    );
  }, [finalSentences, speakerName, tailSpeakerRevision]);
  // The turn-boundary decision is made against the RAW trailing final, not the
  // coalesced row above (LUM-0191). Coalescing can fold an unattributed hole and
  // the turn after it into one long row; the commit path never sees that fold,
  // so judging against it makes the live tail open a row that the final then
  // takes away. Rendering still uses the coalesced list — that is what the
  // reader sees.
  const commitBoundary = commitBoundarySentences[commitBoundarySentences.length - 1] ?? null;
  const tail = useMemo(
    () =>
      isActive
        ? resolveLiveTurnViewState(displayFinalSentences, partialSegment, commitBoundary)
        : resolveTailViewState(displayFinalSentences, partialSegment),
    [displayFinalSentences, partialSegment, isActive, commitBoundary]
  );
  // `prefixCount` is derived directly from `tail.kind`. The previous
  // implementation re-ran `mergePartialIntoSentences` (O(N) array spread)
  // here for the sole purpose of inspecting `merged.length` — on a long
  // meeting with thousands of finals that copy ran at the partial cadence
  // (3-10 Hz) and dominated the caption-rendering hot path.
  const prefixCount = tailPrefixCount(displayFinalSentences, tail);
  const prefixSentences = useMemo(
    () => displayFinalSentences.slice(0, prefixCount),
    [displayFinalSentences, prefixCount]
  );

  const tailFollowScheduledRef = useRef(false);
  // Structural-change scroll follow: fires when tail kind/identity changes
  // (new sentence appears, speaker swap, merge ↔ append). For text-only
  // growth inside the same in-flight sentence we subscribe imperatively
  // below — the React tree intentionally does *not* re-render at that
  // cadence, so a deps-driven layout effect would miss those updates.
  // Scroll follow on structural changes only — not per-word partial growth (CSS
  // overflow-anchor handles that). Omit last-final text length so an in-flight
  // final growing in the prefix does not queue redundant scrollTop writes.
  const scrollFollowKey = useMemo(() => {
    return tailScrollFollowKey(displayFinalSentences.length, prefixCount, tail);
  }, [displayFinalSentences.length, prefixCount, tail]);

  const isLiveTailFollowModeRef = useRef(isLiveTailFollowMode);
  isLiveTailFollowModeRef.current = isLiveTailFollowMode;

  // Structural tail changes only — in-flight word growth uses overflow-anchor
  // (and optional coalesced partial pin when anchorOnlyScroll is set).
  // biome-ignore lint/correctness/useExhaustiveDependencies: scroll when tail structure changes
  useLayoutEffect(() => {
    if (!isLiveTailFollowModeRef.current || !atBottomRef.current) return;
    followLiveTail(
      scrollRef.current,
      suppressScrollHandlerUntilRef as { current: number },
      tailFollowScheduledRef
    );
  }, [
    scrollFollowKey,
    isLiveTailFollowMode,
    scrollRef,
    suppressScrollHandlerUntilRef,
    atBottomRef,
  ]);

  const value = useMemo(
    () => ({ partialSegment, tail, prefixCount }),
    [partialSegment, tail, prefixCount]
  );

  return (
    <LiveTranscriptPartialLayerContext.Provider value={value}>
      <LiveTranscriptFinalsBlock
        prefixSentences={prefixSentences}
        shouldVirtualize={shouldVirtualize}
        virtualWindow={virtualWindow}
        renderRow={renderRow}
      />
      <LiveTranscriptPartialTail
        meetingId={meetingId}
        scrollRef={scrollRef}
        atBottomRef={atBottomRef}
        suppressScrollHandlerUntilRef={suppressScrollHandlerUntilRef}
        pinPartialGrowth={anchorOnlyScroll}
        speakerName={speakerName}
        color={color}
        formatTime={formatTime}
        speakerMetaTitle={speakerMetaTitle}
        {...(voiceTag ? { voiceTag } : {})}
        {...(tailSpeakerRevision ? { speakerLabelsRevision: tailSpeakerRevision } : {})}
        {...(speakerCorrection ? { speakerCorrection } : {})}
      />
    </LiveTranscriptPartialLayerContext.Provider>
  );
});
