import { type RefObject, useCallback, useEffect, useLayoutEffect, useRef } from 'react';
import { subscribeToPartialText } from '../hooks/useTranscript.js';
import { LIVE_TAIL_SCROLL_SUPPRESS_MS } from '../lib/liveTranscriptScroll.js';
import { patchTailTextContent, patchTailVisibility } from '../lib/transcriptRowUi.js';
import {
  type TailViewState,
  livePartialDisplayText,
  liveTurnDisplayText,
} from '../lib/transcriptTailView.js';

export interface LiveTranscriptPartialTailControllerProps {
  tail: TailViewState;
  hasPartial: boolean;
  /** Latest React snapshot seed; imperative subscriber values remain authoritative thereafter. */
  initialRawPartialText: string | null;
  meetingId: string;
  scrollRef?: RefObject<HTMLDivElement | null>;
  atBottomRef?: RefObject<boolean>;
  suppressScrollHandlerUntilRef?: RefObject<number>;
  /** Keep the growing line in view: at most one `scrollTop` write per frame, only while following. */
  pinPartialGrowth?: boolean;
}

interface PartialDisplayStructure {
  meetingId: string;
  sentenceKey: string | null;
  lane: 'partial' | 'settled';
  structuralText: string;
  trailingFinalText: string | null;
  committedPrefixText: string | null;
}

interface CommittedTailFollowState {
  generation: number;
  meetingId: string;
  sentenceKey: string | null;
  lane: 'partial' | 'settled';
  enabled: boolean;
  scrollElement: HTMLDivElement | null;
  scrollRef: RefObject<HTMLDivElement | null> | undefined;
  atBottomRef: RefObject<boolean> | undefined;
  suppressUntilRef: RefObject<number> | undefined;
  outerToken: object | null;
  innerToken: object | null;
  outerFrameId: number | null;
  innerFrameId: number | null;
  scheduled: boolean;
}

function cancelCommittedTailFollow(state: CommittedTailFollowState): void {
  if (state.outerFrameId !== null) cancelAnimationFrame(state.outerFrameId);
  if (state.innerFrameId !== null) cancelAnimationFrame(state.innerFrameId);
  state.outerToken = null;
  state.innerToken = null;
  state.outerFrameId = null;
  state.innerFrameId = null;
  state.scheduled = false;
}

export interface CommittedTailFollowProps {
  meetingId: string;
  sentenceKey: string | null;
  lane: 'partial' | 'settled';
  enabled: boolean;
  scrollRef?: RefObject<HTMLDivElement | null>;
  atBottomRef?: RefObject<boolean>;
  suppressScrollHandlerUntilRef?: RefObject<number>;
}

/** One cancellable, layout-committed two-frame tail-follow owner. */
export function useCommittedTailFollow({
  meetingId,
  sentenceKey,
  lane,
  enabled,
  scrollRef,
  atBottomRef,
  suppressScrollHandlerUntilRef,
}: CommittedTailFollowProps): () => void {
  const stateRef = useRef<CommittedTailFollowState>({
    generation: 0,
    meetingId: '',
    sentenceKey: null,
    lane: 'settled',
    enabled: false,
    scrollElement: null,
    scrollRef: undefined,
    atBottomRef: undefined,
    suppressUntilRef: undefined,
    outerToken: null,
    innerToken: null,
    outerFrameId: null,
    innerFrameId: null,
    scheduled: false,
  });

  useLayoutEffect(() => {
    const state = stateRef.current;
    const scrollElement = scrollRef?.current ?? null;
    const changed =
      state.meetingId !== meetingId ||
      state.sentenceKey !== sentenceKey ||
      state.lane !== lane ||
      state.enabled !== enabled ||
      state.scrollElement !== scrollElement ||
      state.scrollRef !== scrollRef ||
      state.atBottomRef !== atBottomRef ||
      state.suppressUntilRef !== suppressScrollHandlerUntilRef;
    if (!changed) return;
    state.generation++;
    cancelCommittedTailFollow(state);
    state.meetingId = meetingId;
    state.sentenceKey = sentenceKey;
    state.lane = lane;
    state.enabled = enabled;
    state.scrollElement = scrollElement;
    state.scrollRef = scrollRef;
    state.atBottomRef = atBottomRef;
    state.suppressUntilRef = suppressScrollHandlerUntilRef;
  });

  useLayoutEffect(
    () => () => {
      const state = stateRef.current;
      state.generation++;
      cancelCommittedTailFollow(state);
      state.enabled = false;
      state.scrollElement = null;
    },
    []
  );

  return useCallback(() => {
    const state = stateRef.current;
    const scrollElement = scrollRef?.current ?? null;
    if (
      state.meetingId !== meetingId ||
      state.sentenceKey !== sentenceKey ||
      state.lane !== lane ||
      state.enabled !== enabled ||
      !enabled ||
      state.scrollElement !== scrollElement ||
      state.scrollRef !== scrollRef ||
      state.atBottomRef !== atBottomRef ||
      state.suppressUntilRef !== suppressScrollHandlerUntilRef ||
      !scrollElement ||
      !scrollElement.isConnected ||
      !atBottomRef?.current ||
      !suppressScrollHandlerUntilRef ||
      state.scheduled
    ) {
      return;
    }
    const generation = state.generation;
    const isCurrent = () =>
      state.generation === generation &&
      state.meetingId === meetingId &&
      state.sentenceKey === sentenceKey &&
      state.lane === lane &&
      state.enabled === enabled &&
      state.scrollElement === scrollElement &&
      scrollRef?.current === scrollElement &&
      scrollElement.isConnected &&
      atBottomRef.current;
    state.scheduled = true;
    const outerToken = {};
    state.outerToken = outerToken;
    const outerFrameId = requestAnimationFrame(() => {
      if (!isCurrent() || state.outerToken !== outerToken) {
        if (state.generation === generation && state.outerToken === outerToken) {
          state.outerToken = null;
          state.outerFrameId = null;
          state.scheduled = false;
        }
        return;
      }
      state.outerToken = null;
      state.outerFrameId = null;
      const innerToken = {};
      state.innerToken = innerToken;
      const innerFrameId = requestAnimationFrame(() => {
        if (!isCurrent() || state.innerToken !== innerToken) {
          if (state.generation === generation && state.innerToken === innerToken) {
            state.innerToken = null;
            state.innerFrameId = null;
            state.scheduled = false;
          }
          return;
        }
        state.innerToken = null;
        state.innerFrameId = null;
        state.scheduled = false;
        const target = Math.max(0, scrollElement.scrollHeight - scrollElement.clientHeight);
        if (Math.abs(scrollElement.scrollTop - target) < 1) return;
        (suppressScrollHandlerUntilRef as { current: number }).current =
          Date.now() + LIVE_TAIL_SCROLL_SUPPRESS_MS;
        scrollElement.scrollTop = target;
      });
      if (state.innerToken === innerToken) state.innerFrameId = innerFrameId;
    });
    if (state.outerToken === outerToken) state.outerFrameId = outerFrameId;
  }, [
    meetingId,
    sentenceKey,
    lane,
    enabled,
    scrollRef,
    atBottomRef,
    suppressScrollHandlerUntilRef,
  ]);
}

function displayTextForStructure(structure: PartialDisplayStructure, rawText: string): string {
  if (structure.lane === 'settled') return structure.structuralText;
  return structure.committedPrefixText
    ? liveTurnDisplayText(structure.committedPrefixText, rawText)
    : livePartialDisplayText(structure.trailingFinalText, rawText);
}

/**
 * Binds the mutable text child of the current semantic paragraph to partial
 * events without reconciling the paragraph tree at word cadence.
 */
export function useLiveTranscriptPartialTailTextRef({
  tail,
  hasPartial,
  initialRawPartialText,
  meetingId,
  scrollRef,
  atBottomRef,
  suppressScrollHandlerUntilRef,
  pinPartialGrowth = false,
}: LiveTranscriptPartialTailControllerProps): RefObject<HTMLSpanElement> {
  const textSpanRef = useRef<HTMLSpanElement>(null);
  const latestPartialRef = useRef<{
    meetingId: string;
    sentenceKey: string | null;
    lane: 'partial' | 'settled';
    rawText: string;
  }>({ meetingId: '', sentenceKey: null, lane: 'settled', rawText: '' });
  const currentStructureRef = useRef<PartialDisplayStructure>({
    meetingId: '',
    sentenceKey: null,
    lane: 'settled',
    structuralText: '',
    trailingFinalText: null,
    committedPrefixText: null,
  });
  const sentenceKey = tail.kind === 'append' ? tail.sentence.id : null;
  const structuralText = tail.kind === 'append' ? tail.sentence.text : '';
  const trailingFinalText = tail.kind === 'append' ? (tail.trailingFinalText ?? null) : null;
  const committedPrefixText = tail.kind === 'append' ? (tail.committedPrefixText ?? null) : null;
  const lane = hasPartial ? 'partial' : 'settled';
  const renderStructure: PartialDisplayStructure = {
    meetingId,
    sentenceKey,
    lane,
    structuralText,
    trailingFinalText,
    committedPrefixText,
  };
  const schedulePartialTailFollow = useCommittedTailFollow({
    meetingId,
    sentenceKey,
    lane,
    enabled: pinPartialGrowth,
    ...(scrollRef ? { scrollRef } : {}),
    ...(atBottomRef ? { atBottomRef } : {}),
    ...(suppressScrollHandlerUntilRef ? { suppressScrollHandlerUntilRef } : {}),
  });

  useEffect(() => {
    if (!sentenceKey || !hasPartial) return;
    return subscribeToPartialText(meetingId, (text) => {
      if (
        latestPartialRef.current.meetingId !== meetingId ||
        latestPartialRef.current.sentenceKey !== sentenceKey ||
        latestPartialRef.current.lane !== 'partial'
      ) {
        return;
      }
      const currentStructure = currentStructureRef.current;
      if (
        currentStructure.meetingId !== meetingId ||
        currentStructure.sentenceKey !== sentenceKey ||
        currentStructure.lane !== 'partial'
      ) {
        return;
      }
      latestPartialRef.current = {
        meetingId,
        sentenceKey,
        lane: 'partial',
        rawText: text,
      };
      const displayText = displayTextForStructure(currentStructure, text);
      const element = textSpanRef.current;
      if (!element) return;
      patchTailTextContent(element, displayText);
      const line = element.closest<HTMLElement>('[data-transcript-line-key]');
      if (line) patchTailVisibility(line, displayText);
      schedulePartialTailFollow();
    });
  }, [meetingId, sentenceKey, hasPartial, schedulePartialTailFollow]);

  // Structural regrouping can move this keyed child into a different article
  // without changing its key or text. Re-seed the newly mounted text node on
  // every committed structural render; word-cadence updates bypass React
  // entirely. Authority is published here, never during speculative render.
  useLayoutEffect(() => {
    const committedLatest = latestPartialRef.current;
    const identityChanged =
      committedLatest.meetingId !== meetingId ||
      committedLatest.sentenceKey !== sentenceKey ||
      committedLatest.lane !== lane;
    const nextLatest: typeof latestPartialRef.current = identityChanged
      ? {
          meetingId,
          sentenceKey,
          lane,
          rawText: lane === 'partial' ? (initialRawPartialText ?? '') : '',
        }
      : committedLatest;
    currentStructureRef.current = renderStructure;
    latestPartialRef.current = nextLatest;
    if (!sentenceKey) {
      return;
    }
    const element = textSpanRef.current;
    if (!element) return;
    const displayText = displayTextForStructure(renderStructure, nextLatest.rawText);
    patchTailTextContent(element, displayText);
    const line = element.closest<HTMLElement>('[data-transcript-line-key]');
    if (line) patchTailVisibility(line, displayText);
  });

  return textSpanRef;
}
