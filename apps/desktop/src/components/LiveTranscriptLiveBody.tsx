import { Component, memo, useCallback, useLayoutEffect, useMemo, useRef, useState } from 'react';
import type { ReactNode, RefObject } from 'react';
import type {
  TranscriptParagraphLineViewModel,
  TranscriptParagraphViewModel,
} from '../lib/transcriptParagraphs.js';
import {
  AdaptiveLineHeightIndex,
  needsAdaptiveLineHeightIndex,
  paragraphLineOffsetForSourceIndex,
} from '../lib/transcriptVirtualizer.js';
import { TranscriptParagraph } from './TranscriptParagraph.js';
import type { TranscriptSentenceRowProps } from './TranscriptSentenceRow.js';

export const MAX_MOUNTED_PARAGRAPH_LINES = 160;
export const ESTIMATED_PARAGRAPH_LINE_HEIGHT_PX = 32;

export interface VirtualParagraphWindowSlice {
  firstIndex: number;
  endIndex: number;
  topSpacerPx: number;
  bottomSpacerPx: number;
}

export type TranscriptParagraphLinePropsResolver = (
  line: TranscriptParagraphLineViewModel,
  paragraphLineIndex: number
) => TranscriptSentenceRowProps;

interface LiveTranscriptFinalsBlockProps {
  /** Meeting scope owns geometry, React identity and correction focus. */
  meetingId: string | null;
  paragraphs: readonly TranscriptParagraphViewModel[];
  shouldVirtualize: boolean;
  virtualWindow: VirtualParagraphWindowSlice;
  getLineProps: TranscriptParagraphLinePropsResolver;
  /** Source-line target kept inside an oversized paragraph's bounded DOM window. */
  preferredLineIndex?: number | null;
  /** Live caption surfaces keep the newest bounded child window mounted. */
  preferTail?: boolean;
  /** Scroll position used to select an older child when no exact target is active. */
  scrollOffsetPx?: number | null;
  /** Scroll viewport used to translate its position into each paragraph wrapper's coordinates. */
  scrollRef?: RefObject<HTMLDivElement | null>;
  /** Width/zoom revision; invalidates child measurements when wrapping changes. */
  geometryRevision?: number;
}

interface ParagraphGeometryEntry {
  revision: number;
  generation: number;
  lines: TranscriptParagraphViewModel['lines'];
  index: AdaptiveLineHeightIndex;
  provisionalIndex: AdaptiveLineHeightIndex | null;
  provisionalParagraphOffsetPx: number | null;
  discardProvisionalAnchor: boolean;
}

interface ParagraphWindowAnchor {
  geometryGeneration: number;
  scrollOffsetPx: number;
  firstIndex: number;
  targetLineIndex: number;
  targetViewportOffsetPx: number;
  hasVisualAnchor: boolean;
}

interface ParagraphLocalScrollOffset {
  geometryGeneration: number;
  wrapper: HTMLElement;
  viewportScrollOffsetPx: number;
  paragraphOffsetPx: number;
  provisional: boolean;
}

interface BoundedParagraph {
  paragraph: TranscriptParagraphViewModel;
  firstIndex: number;
  endIndex: number;
  topSpacerPx: number;
  bottomSpacerPx: number;
}

interface AdaptiveParagraphWindowProps {
  scopeKey: string;
  paragraphKey: string;
  bounded: BoundedParagraph;
  getLineProps: TranscriptParagraphLinePropsResolver;
  onWrapperCommit: (
    scopeKey: string,
    element: HTMLDivElement | null,
    callback: (element: HTMLDivElement | null) => void
  ) => void;
}

/**
 * Owns the wrapper ref inside the committed subtree. Concurrent renders may
 * allocate this callback, but only a ref commit can publish it to parent
 * scope caches.
 */
const AdaptiveParagraphWindow = memo(function AdaptiveParagraphWindow({
  scopeKey,
  paragraphKey,
  bounded,
  getLineProps,
  onWrapperCommit,
}: AdaptiveParagraphWindowProps) {
  const wrapperRef = useCallback(
    (element: HTMLDivElement | null) => onWrapperCommit(scopeKey, element, wrapperRef),
    [onWrapperCommit, scopeKey]
  );
  return (
    <div
      ref={wrapperRef}
      data-transcript-paragraph-window={paragraphKey}
      data-transcript-paragraph-window-start={bounded.firstIndex}
      className="lumen-transcript-paragraph-window"
    >
      {bounded.topSpacerPx > 0 ? (
        <div
          style={{ height: bounded.topSpacerPx }}
          aria-hidden="true"
          data-testid="transcript-paragraph-line-top-spacer"
        />
      ) : null}
      <TranscriptParagraph
        key={`${scopeKey}-article`}
        paragraph={bounded.paragraph}
        getLineProps={getLineProps}
      />
      {bounded.bottomSpacerPx > 0 ? (
        <div
          style={{ height: bounded.bottomSpacerPx }}
          aria-hidden="true"
          data-testid="transcript-paragraph-line-bottom-spacer"
        />
      ) : null}
    </div>
  );
});

interface MeetingCorrectionFocusBoundaryProps {
  children: ReactNode;
  meetingId: string | null;
  renderedLineKeys: ReadonlySet<string>;
  scrollRef: RefObject<HTMLDivElement | null> | undefined;
  wrappers: Map<string, HTMLElement>;
}

class MeetingCorrectionFocusBoundary extends Component<MeetingCorrectionFocusBoundaryProps> {
  override getSnapshotBeforeUpdate(previous: MeetingCorrectionFocusBoundaryProps): null {
    const active = document.activeElement;
    if (!(active instanceof HTMLElement)) return null;
    const activeLineKey = active.closest<HTMLElement>('[data-transcript-line-key]')?.dataset
      .transcriptLineKey;
    if (!activeLineKey) return null;
    const meetingChanged = previous.meetingId !== this.props.meetingId;
    const activeLineLeavesWindow = !this.props.renderedLineKeys.has(activeLineKey);
    if (!meetingChanged && !activeLineLeavesWindow) return null;
    const scrollElement = this.props.scrollRef?.current;
    const ownsActiveCorrection =
      scrollElement?.contains(active) ||
      Array.from(this.props.wrappers.values()).some((wrapper) => wrapper.contains(active));
    if (!ownsActiveCorrection) return null;
    if (!scrollElement) {
      active.blur();
      return null;
    }
    scrollElement.setAttribute('tabindex', '-1');
    scrollElement.setAttribute('role', 'region');
    scrollElement.setAttribute('aria-label', 'Transcript scroll region');
    scrollElement.focus({ preventScroll: true });
    return null;
  }

  override componentDidUpdate(): void {}

  override render(): ReactNode {
    return this.props.children;
  }
}

function paragraphLineGeometryToken(line: TranscriptParagraphLineViewModel): string {
  const { sentence } = line;
  return [
    line.key,
    sentence.text,
    sentence.speakerId ?? '',
    sentence.continuesSpeaker ? '1' : '0',
    sentence.isComplete ? '1' : '0',
    sentence.speakerUpdatedAt ?? '',
    sentence.speakerUpdateReason ?? '',
  ].join('\u0000');
}

function paragraphScopeKey(meetingId: string | null, paragraphKey: string): string {
  return `${meetingId ?? 'no-meeting'}\u0000${paragraphKey}`;
}

function measuredLineStackGeometry(line: HTMLElement): { heightPx: number; rect: DOMRect } {
  const rect = line.getBoundingClientRect();
  const rectHeight = rect.height;
  const contentHeight = rectHeight > 0 ? rectHeight : line.offsetHeight;
  if (contentHeight <= 0) return { heightPx: 0, rect };
  const style = getComputedStyle(line);
  const marginTop = Number.parseFloat(style.marginTop) || 0;
  const marginBottom = Number.parseFloat(style.marginBottom) || 0;
  return { heightPx: contentHeight + marginTop + marginBottom, rect };
}

function boundedParagraph(
  paragraph: TranscriptParagraphViewModel,
  preferredLineIndex: number | null | undefined,
  preferTail: boolean,
  scrollOffsetPx: number | null | undefined,
  geometry: AdaptiveLineHeightIndex | null,
  anchor: ParagraphWindowAnchor | null = null
): BoundedParagraph {
  const total = paragraph.lines.length;
  if (total <= MAX_MOUNTED_PARAGRAPH_LINES) {
    return {
      paragraph,
      firstIndex: 0,
      endIndex: total,
      topSpacerPx: 0,
      bottomSpacerPx: 0,
    };
  }
  if (!geometry) throw new Error('oversized transcript paragraph requires adaptive geometry');
  const preferredOffset = paragraphLineOffsetForSourceIndex(paragraph, preferredLineIndex);
  const scrollOffset =
    !preferTail &&
    preferredOffset === null &&
    scrollOffsetPx !== null &&
    scrollOffsetPx !== undefined
      ? geometry.lineIndexAtOffset(scrollOffsetPx)
      : null;
  const targetOffset = preferredOffset ?? scrollOffset;
  const centeredStart =
    targetOffset === null ? null : targetOffset - Math.floor(MAX_MOUNTED_PARAGRAPH_LINES / 2);
  const start = Math.max(
    0,
    Math.min(
      total - MAX_MOUNTED_PARAGRAPH_LINES,
      anchor?.firstIndex ?? centeredStart ?? (preferTail ? total - MAX_MOUNTED_PARAGRAPH_LINES : 0)
    )
  );
  const end = start + MAX_MOUNTED_PARAGRAPH_LINES;
  let spacers = geometry.spacersForWindow(start, end);
  if (
    anchor &&
    scrollOffsetPx !== null &&
    scrollOffsetPx !== undefined &&
    anchor.targetLineIndex >= start &&
    anchor.targetLineIndex < end
  ) {
    const rawTopSpacerPx = geometry.offsetForLine(start);
    const targetOffsetInsideWindowPx =
      geometry.offsetForLine(anchor.targetLineIndex) - rawTopSpacerPx;
    const mountedHeightPx = geometry.offsetForLine(end) - rawTopSpacerPx;
    const maxTopSpacerPx = Math.max(0, geometry.totalHeightPx - mountedHeightPx);
    const anchoredTopSpacerPx = Math.max(
      0,
      Math.min(
        maxTopSpacerPx,
        scrollOffsetPx + anchor.targetViewportOffsetPx - targetOffsetInsideWindowPx
      )
    );
    spacers = {
      topSpacerPx: anchoredTopSpacerPx,
      bottomSpacerPx: Math.max(0, geometry.totalHeightPx - anchoredTopSpacerPx - mountedHeightPx),
    };
  }
  return {
    paragraph: { ...paragraph, lines: paragraph.lines.slice(start, end) },
    firstIndex: start,
    endIndex: end,
    ...spacers,
  };
}

/**
 * Virtualizes whole semantic paragraphs. A canonical-owner group is the
 * smallest renderable unit, so a window can never cut between its child lines.
 */
export const LiveTranscriptFinalsBlock = memo(function LiveTranscriptFinalsBlock({
  meetingId,
  paragraphs,
  shouldVirtualize,
  virtualWindow,
  getLineProps,
  preferredLineIndex = null,
  preferTail = false,
  scrollOffsetPx = null,
  scrollRef,
  geometryRevision = 0,
}: LiveTranscriptFinalsBlockProps) {
  const geometryByParagraphRef = useRef<Map<string, ParagraphGeometryEntry>>(new Map());
  const wrapperByParagraphRef = useRef<Map<string, HTMLElement>>(new Map());
  const wrapperRefCallbackByParagraphRef = useRef<
    Map<string, (element: HTMLDivElement | null) => void>
  >(new Map());
  const localScrollOffsetByParagraphRef = useRef<Map<string, ParagraphLocalScrollOffset>>(
    new Map()
  );
  const windowAnchorByParagraphRef = useRef<Map<string, ParagraphWindowAnchor>>(new Map());
  const geometryGenerationRef = useRef(0);
  const [geometryVersion, setGeometryVersion] = useState(0);
  const onWrapperCommit = useCallback(
    (
      scopeKey: string,
      element: HTMLDivElement | null,
      callback: (element: HTMLDivElement | null) => void
    ) => {
      const previous = wrapperByParagraphRef.current.get(scopeKey);
      if (element) {
        if (previous && previous !== element) {
          geometryByParagraphRef.current.delete(scopeKey);
          localScrollOffsetByParagraphRef.current.delete(scopeKey);
          windowAnchorByParagraphRef.current.delete(scopeKey);
        }
        wrapperByParagraphRef.current.set(scopeKey, element);
        wrapperRefCallbackByParagraphRef.current.set(scopeKey, callback);
        return;
      }
      wrapperByParagraphRef.current.delete(scopeKey);
      localScrollOffsetByParagraphRef.current.delete(scopeKey);
      windowAnchorByParagraphRef.current.delete(scopeKey);
      geometryByParagraphRef.current.delete(scopeKey);
      wrapperRefCallbackByParagraphRef.current.delete(scopeKey);
    },
    []
  );
  const visibleParagraphs = useMemo(
    () =>
      shouldVirtualize
        ? paragraphs.slice(virtualWindow.firstIndex, virtualWindow.endIndex)
        : paragraphs,
    [paragraphs, shouldVirtualize, virtualWindow.firstIndex, virtualWindow.endIndex]
  );
  let nextCandidateGeneration = geometryGenerationRef.current;
  const boundedParagraphs = visibleParagraphs.map((paragraph) => {
    const scopeKey = paragraphScopeKey(meetingId, paragraph.key);
    if (!needsAdaptiveLineHeightIndex(paragraph.lines.length, MAX_MOUNTED_PARAGRAPH_LINES)) {
      return {
        key: scopeKey,
        paragraphKey: paragraph.key,
        bounded: boundedParagraph(paragraph, preferredLineIndex, preferTail, null, null),
        geometry: null,
        geometryEntry: null,
        geometryGeneration: 0,
        localOffsetResolved: true,
        localScrollOffsetPx: null,
        localOffset: null,
        windowAnchor: null,
        wrapper: null,
      };
    }
    const committedEntry = geometryByParagraphRef.current.get(scopeKey);
    const committedWrapper = wrapperByParagraphRef.current.get(scopeKey);
    const committedLocalOffset = localScrollOffsetByParagraphRef.current.get(scopeKey);
    const committedAnchor = windowAnchorByParagraphRef.current.get(scopeKey);
    let entry = committedEntry;
    let candidateLocalOffset = committedLocalOffset;
    let candidateAnchor = committedAnchor;
    if (!entry || entry.revision !== geometryRevision) {
      const previousEntry = entry;
      const canPreserveProvisionalWindow =
        previousEntry !== undefined &&
        committedWrapper !== undefined &&
        committedLocalOffset?.geometryGeneration === previousEntry.generation &&
        committedLocalOffset.wrapper === committedWrapper;
      entry = {
        revision: geometryRevision,
        generation: ++nextCandidateGeneration,
        lines: paragraph.lines,
        index: new AdaptiveLineHeightIndex(
          paragraph.lines.length,
          ESTIMATED_PARAGRAPH_LINE_HEIGHT_PX,
          MAX_MOUNTED_PARAGRAPH_LINES
        ),
        provisionalIndex: canPreserveProvisionalWindow ? previousEntry.index : null,
        provisionalParagraphOffsetPx: canPreserveProvisionalWindow
          ? (committedLocalOffset?.paragraphOffsetPx ?? null)
          : null,
        discardProvisionalAnchor: false,
      };
      if (canPreserveProvisionalWindow && committedLocalOffset) {
        candidateLocalOffset = {
          ...committedLocalOffset,
          geometryGeneration: entry.generation,
          provisional: true,
        };
        if (committedAnchor?.geometryGeneration === previousEntry.generation) {
          candidateAnchor = {
            ...committedAnchor,
            geometryGeneration: entry.generation,
          };
        } else {
          candidateAnchor = undefined;
        }
      } else {
        candidateLocalOffset = undefined;
        candidateAnchor = undefined;
      }
    } else if (entry.lines !== paragraph.lines) {
      const nextIndex = entry.index.fork();
      nextIndex.reconcile(paragraph.lines.length, (lineIndex) => {
        const line = paragraph.lines[lineIndex];
        return line ? paragraphLineGeometryToken(line) : '';
      });
      entry = { ...entry, lines: paragraph.lines, index: nextIndex };
    }
    if (entry.discardProvisionalAnchor) {
      entry = { ...entry, discardProvisionalAnchor: false };
      candidateAnchor = undefined;
    }
    const wrapper = committedWrapper ?? null;
    const scopedLocalOffset =
      candidateLocalOffset?.geometryGeneration === entry.generation &&
      candidateLocalOffset.wrapper === wrapper
        ? candidateLocalOffset
        : undefined;
    const selectionGeometry =
      scopedLocalOffset?.provisional && entry.provisionalIndex
        ? entry.provisionalIndex
        : entry.index;
    const localScrollOffsetPx = scrollRef?.current
      ? scopedLocalOffset && scrollOffsetPx !== null
        ? Math.max(
            0,
            scopedLocalOffset.paragraphOffsetPx +
              (scrollOffsetPx - scopedLocalOffset.viewportScrollOffsetPx)
          )
        : 0
      : scrollOffsetPx;
    const localOffsetResolved =
      !scrollRef?.current ||
      (scrollOffsetPx !== null &&
        scopedLocalOffset !== undefined &&
        !scopedLocalOffset.provisional &&
        Math.abs(scopedLocalOffset.viewportScrollOffsetPx - scrollOffsetPx) < 0.5);
    const preferredOffset = paragraphLineOffsetForSourceIndex(paragraph, preferredLineIndex);
    const canAnchorScrollWindow =
      (!scrollRef?.current || scopedLocalOffset !== undefined) &&
      !preferTail &&
      preferredOffset === null &&
      localScrollOffsetPx !== null;
    let windowAnchor: ParagraphWindowAnchor | null = null;
    if (
      canAnchorScrollWindow &&
      candidateAnchor?.geometryGeneration === entry.generation &&
      (scrollRef?.current || Math.abs(localScrollOffsetPx - candidateAnchor.scrollOffsetPx) < 0.5)
    ) {
      const scrollDeltaPx = localScrollOffsetPx - candidateAnchor.scrollOffsetPx;
      windowAnchor =
        Math.abs(scrollDeltaPx) < 0.5
          ? candidateAnchor
          : {
              ...candidateAnchor,
              scrollOffsetPx: localScrollOffsetPx,
              targetViewportOffsetPx: candidateAnchor.targetViewportOffsetPx - scrollDeltaPx,
            };
    }
    const scrollElement = scrollRef?.current;
    const atParagraphTop = localScrollOffsetPx !== null && localScrollOffsetPx <= 0.5;
    const atScrollBottom =
      scrollElement &&
      scrollOffsetPx !== null &&
      scrollOffsetPx + scrollElement.clientHeight >= scrollElement.scrollHeight - 0.5;
    if (windowAnchor && atParagraphTop) {
      windowAnchor = {
        ...windowAnchor,
        firstIndex: 0,
        targetLineIndex: 0,
        targetViewportOffsetPx: 0,
      };
    } else if (windowAnchor && atScrollBottom) {
      const lastLineIndex = paragraph.lines.length - 1;
      const lastLineHeightPx =
        selectionGeometry.offsetForLine(paragraph.lines.length) -
        selectionGeometry.offsetForLine(lastLineIndex);
      windowAnchor = {
        ...windowAnchor,
        firstIndex: paragraph.lines.length - MAX_MOUNTED_PARAGRAPH_LINES,
        targetLineIndex: lastLineIndex,
        targetViewportOffsetPx: Math.max(0, scrollElement.clientHeight - lastLineHeightPx),
      };
    }
    let bounded = boundedParagraph(
      paragraph,
      preferredLineIndex,
      preferTail,
      localScrollOffsetPx,
      selectionGeometry,
      windowAnchor
    );
    if (canAnchorScrollWindow && !windowAnchor) {
      const targetLineIndex =
        selectionGeometry.lineIndexAtOffset(localScrollOffsetPx) ?? bounded.firstIndex;
      windowAnchor = {
        geometryGeneration: entry.generation,
        scrollOffsetPx: localScrollOffsetPx,
        firstIndex: bounded.firstIndex,
        targetLineIndex,
        targetViewportOffsetPx:
          selectionGeometry.offsetForLine(targetLineIndex) - localScrollOffsetPx,
        hasVisualAnchor: false,
      };
    }
    if (windowAnchor && localScrollOffsetPx !== null) {
      const rawWindowTopPx = selectionGeometry.offsetForLine(bounded.firstIndex);
      const mountedHeightPx = selectionGeometry.offsetForLine(bounded.endIndex) - rawWindowTopPx;
      const viewportHeightPx = Math.max(1, scrollRef?.current?.clientHeight ?? 1);
      const mountedIntersectsViewport =
        bounded.topSpacerPx + mountedHeightPx > localScrollOffsetPx &&
        bounded.topSpacerPx < localScrollOffsetPx + viewportHeightPx;
      if (!mountedIntersectsViewport) {
        const rawViewportOffsetPx = Math.max(
          0,
          rawWindowTopPx + localScrollOffsetPx - bounded.topSpacerPx
        );
        const viewportLineIndex = atParagraphTop
          ? 0
          : atScrollBottom
            ? paragraph.lines.length - 1
            : (selectionGeometry.lineIndexAtOffset(rawViewportOffsetPx) ?? bounded.firstIndex);
        const nextFirstIndex = Math.max(
          0,
          Math.min(
            paragraph.lines.length - MAX_MOUNTED_PARAGRAPH_LINES,
            viewportLineIndex < bounded.firstIndex
              ? viewportLineIndex
              : viewportLineIndex >= bounded.endIndex
                ? bounded.firstIndex + (viewportLineIndex - bounded.endIndex + 1)
                : bounded.firstIndex
          )
        );
        const viewportLineOffsetPx =
          bounded.topSpacerPx +
          (selectionGeometry.offsetForLine(viewportLineIndex) - rawWindowTopPx) -
          localScrollOffsetPx;
        windowAnchor = {
          ...windowAnchor,
          firstIndex: nextFirstIndex,
          targetLineIndex: viewportLineIndex,
          targetViewportOffsetPx: viewportLineOffsetPx,
        };
        bounded = boundedParagraph(
          paragraph,
          preferredLineIndex,
          preferTail,
          localScrollOffsetPx,
          selectionGeometry,
          windowAnchor
        );
      }
    }
    return {
      key: scopeKey,
      paragraphKey: paragraph.key,
      bounded,
      geometry: entry.index,
      geometryEntry: entry,
      geometryGeneration: entry.generation,
      localOffsetResolved,
      localScrollOffsetPx,
      localOffset: scopedLocalOffset ?? null,
      windowAnchor,
      wrapper,
    };
  });
  const measurementRevision = boundedParagraphs
    .map(
      (item) =>
        `${item.key}:${item.geometryGeneration}:${item.geometry?.version ?? 0}:${item.bounded.firstIndex}:${item.bounded.endIndex}:${item.localOffsetResolved ? '1' : '0'}`
    )
    .join('|');
  const renderedLineKeys = new Set(
    boundedParagraphs.flatMap((item) => item.bounded.paragraph.lines.map((line) => line.key))
  );

  // Publish render-local geometry only after React has committed this exact
  // visible window. Abandoned concurrent renders never mutate shared caches.
  useLayoutEffect(() => {
    for (const item of boundedParagraphs) {
      if (!item.geometryEntry) {
        geometryByParagraphRef.current.delete(item.key);
        localScrollOffsetByParagraphRef.current.delete(item.key);
        windowAnchorByParagraphRef.current.delete(item.key);
        continue;
      }
      geometryByParagraphRef.current.set(item.key, item.geometryEntry);
      geometryGenerationRef.current = Math.max(
        geometryGenerationRef.current,
        item.geometryEntry.generation
      );
      if (item.localOffset) {
        localScrollOffsetByParagraphRef.current.set(item.key, item.localOffset);
      } else {
        localScrollOffsetByParagraphRef.current.delete(item.key);
      }
      if (item.windowAnchor) {
        windowAnchorByParagraphRef.current.set(item.key, item.windowAnchor);
      } else {
        windowAnchorByParagraphRef.current.delete(item.key);
      }
    }
  }, [boundedParagraphs]);

  useLayoutEffect(() => {
    const activeKeys = new Set(
      paragraphs.map((paragraph) => paragraphScopeKey(meetingId, paragraph.key))
    );
    for (const key of geometryByParagraphRef.current.keys()) {
      if (!activeKeys.has(key)) geometryByParagraphRef.current.delete(key);
    }
    for (const key of localScrollOffsetByParagraphRef.current.keys()) {
      if (!activeKeys.has(key)) localScrollOffsetByParagraphRef.current.delete(key);
    }
    for (const key of windowAnchorByParagraphRef.current.keys()) {
      if (!activeKeys.has(key)) windowAnchorByParagraphRef.current.delete(key);
    }
  }, [meetingId, paragraphs]);

  useLayoutEffect(() => {
    const mountedWrapperKeys = new Set(
      visibleParagraphs
        .filter((paragraph) =>
          needsAdaptiveLineHeightIndex(paragraph.lines.length, MAX_MOUNTED_PARAGRAPH_LINES)
        )
        .map((paragraph) => paragraphScopeKey(meetingId, paragraph.key))
    );
    for (const key of wrapperRefCallbackByParagraphRef.current.keys()) {
      if (!mountedWrapperKeys.has(key)) wrapperRefCallbackByParagraphRef.current.delete(key);
    }
  }, [meetingId, visibleParagraphs]);

  // biome-ignore lint/correctness/useExhaustiveDependencies: scroll/geometry revisions identify the mounted wrappers read below.
  useLayoutEffect(() => {
    const scrollElement = scrollRef?.current;
    if (!scrollElement || scrollOffsetPx === null || scrollOffsetPx === undefined) return;
    const scrollRect = scrollElement.getBoundingClientRect();
    const oversizedParagraphCount = boundedParagraphs.filter((item) => item.geometry).length;
    let changed = false;
    for (const item of boundedParagraphs) {
      if (!item.geometry) continue;
      const currentEntry = geometryByParagraphRef.current.get(item.key);
      if (
        currentEntry?.generation !== item.geometryGeneration ||
        currentEntry.index !== item.geometry
      ) {
        continue;
      }
      const wrapper = wrapperByParagraphRef.current.get(item.key);
      if (!wrapper) continue;
      const wrapperRect = wrapper.getBoundingClientRect();
      const layoutUnavailable =
        scrollRect.width === 0 &&
        scrollRect.height === 0 &&
        wrapperRect.width === 0 &&
        wrapperRect.height === 0;
      const localOffsetPx =
        layoutUnavailable && oversizedParagraphCount === 1
          ? Math.max(0, scrollOffsetPx)
          : Math.max(0, scrollRect.top - wrapperRect.top);
      const previous = localScrollOffsetByParagraphRef.current.get(item.key);
      const provisionalParagraphOffsetPx = currentEntry.provisionalParagraphOffsetPx;
      if (
        previous === undefined ||
        previous.provisional ||
        Math.abs(previous.paragraphOffsetPx - localOffsetPx) >= 0.5 ||
        Math.abs(previous.viewportScrollOffsetPx - scrollOffsetPx) >= 0.5
      ) {
        if (
          provisionalParagraphOffsetPx !== null &&
          Math.abs(provisionalParagraphOffsetPx - localOffsetPx) >= 0.5
        ) {
          windowAnchorByParagraphRef.current.delete(item.key);
          currentEntry.discardProvisionalAnchor = true;
        }
        currentEntry.provisionalIndex = null;
        currentEntry.provisionalParagraphOffsetPx = null;
        localScrollOffsetByParagraphRef.current.set(item.key, {
          geometryGeneration: item.geometryGeneration,
          wrapper,
          viewportScrollOffsetPx: scrollOffsetPx,
          paragraphOffsetPx: localOffsetPx,
          provisional: false,
        });
        changed = true;
      }
    }
    if (changed) setGeometryVersion((version) => version + 1);
  }, [geometryVersion, measurementRevision, scrollOffsetPx, scrollRef]);

  // biome-ignore lint/correctness/useExhaustiveDependencies: the compact revision names the bounded DOM slice measured below.
  useLayoutEffect(() => {
    let changed = false;
    for (const item of boundedParagraphs) {
      if (!item.geometry) continue;
      if (!item.localOffsetResolved) continue;
      const wrapper = wrapperByParagraphRef.current.get(item.key);
      if (!wrapper || (scrollRef?.current && wrapper !== item.wrapper)) continue;
      const currentEntry = geometryByParagraphRef.current.get(item.key);
      if (
        currentEntry?.generation !== item.geometryGeneration ||
        currentEntry.index !== item.geometry
      ) {
        continue;
      }
      const lines = wrapper.querySelectorAll<HTMLElement>('[data-transcript-line-key]');
      const targetWindow = item.bounded.paragraph.lines.map((sourceLine, index) => ({
        lineIndex: item.bounded.firstIndex + index,
        token: paragraphLineGeometryToken(sourceLine),
      }));
      changed = item.geometry.prepareMeasurementWindow(targetWindow) || changed;
      const missingHeights: Array<{ lineIndex: number; heightPx: number; token: string }> = [];
      const scrollElement = scrollRef?.current;
      const scrollRect = scrollElement?.getBoundingClientRect();
      const windowAnchor = windowAnchorByParagraphRef.current.get(item.key);
      let visualAnchorCandidate:
        | { lineIndex: number; viewportOffsetPx: number; distanceFromViewportTopPx: number }
        | undefined;
      const considerVisualAnchor = (lineIndex: number, rect: DOMRect) => {
        if (
          !windowAnchor ||
          windowAnchor.hasVisualAnchor ||
          !scrollRect ||
          rect.width <= 0 ||
          rect.height <= 0 ||
          rect.bottom <= scrollRect.top ||
          rect.top >= scrollRect.bottom
        ) {
          return;
        }
        const viewportOffsetPx = rect.top - scrollRect.top;
        const distanceFromViewportTopPx = Math.abs(viewportOffsetPx);
        if (
          !visualAnchorCandidate ||
          distanceFromViewportTopPx < visualAnchorCandidate.distanceFromViewportTopPx
        ) {
          visualAnchorCandidate = {
            lineIndex,
            viewportOffsetPx,
            distanceFromViewportTopPx,
          };
        }
      };
      const retainedCandidateIndex = windowAnchor
        ? Math.max(
            item.bounded.firstIndex,
            Math.min(item.bounded.endIndex - 1, windowAnchor.targetLineIndex)
          )
        : -1;
      let inspectedRetainedCandidate = false;
      lines.forEach((line, index) => {
        const paragraphLineIndex = item.bounded.firstIndex + index;
        const sourceLine = item.bounded.paragraph.lines[index];
        if (!sourceLine) return;
        const token = paragraphLineGeometryToken(sourceLine);
        if (item.geometry?.hasMeasurement(paragraphLineIndex, token)) {
          if (
            !inspectedRetainedCandidate &&
            paragraphLineIndex === retainedCandidateIndex &&
            windowAnchor &&
            !windowAnchor.hasVisualAnchor
          ) {
            inspectedRetainedCandidate = true;
            considerVisualAnchor(paragraphLineIndex, line.getBoundingClientRect());
          }
          return;
        }
        const measured = measuredLineStackGeometry(line);
        missingHeights.push({
          lineIndex: paragraphLineIndex,
          heightPx: measured.heightPx,
          token,
        });
        considerVisualAnchor(paragraphLineIndex, measured.rect);
      });
      if (windowAnchor && visualAnchorCandidate) {
        windowAnchor.targetLineIndex = visualAnchorCandidate.lineIndex;
        windowAnchor.targetViewportOffsetPx = visualAnchorCandidate.viewportOffsetPx;
        windowAnchor.hasVisualAnchor = true;
      } else if (windowAnchor && missingHeights.length > 0) {
        windowAnchor.hasVisualAnchor = true;
      }
      changed = item.geometry.updateHeights(missingHeights) || changed;
    }
    if (changed) setGeometryVersion((version) => version + 1);
  }, [measurementRevision]);

  return (
    <MeetingCorrectionFocusBoundary
      meetingId={meetingId}
      renderedLineKeys={renderedLineKeys}
      scrollRef={scrollRef}
      wrappers={wrapperByParagraphRef.current}
    >
      <>
        {shouldVirtualize && virtualWindow.topSpacerPx > 0 ? (
          <div
            style={{ height: virtualWindow.topSpacerPx }}
            aria-hidden="true"
            data-testid="transcript-top-spacer"
          />
        ) : null}
        {boundedParagraphs.map(({ key, paragraphKey, bounded, geometry }) => {
          if (!geometry) {
            return (
              <TranscriptParagraph
                key={key}
                paragraph={bounded.paragraph}
                getLineProps={getLineProps}
              />
            );
          }
          return (
            <AdaptiveParagraphWindow
              key={key}
              scopeKey={key}
              paragraphKey={paragraphKey}
              bounded={bounded}
              getLineProps={getLineProps}
              onWrapperCommit={onWrapperCommit}
            />
          );
        })}
        {shouldVirtualize && virtualWindow.bottomSpacerPx > 0 ? (
          <div
            style={{ height: virtualWindow.bottomSpacerPx }}
            aria-hidden="true"
            data-testid="transcript-bottom-spacer"
          />
        ) : null}
      </>
    </MeetingCorrectionFocusBoundary>
  );
});

export interface LiveTranscriptLiveBodyProps extends LiveTranscriptFinalsBlockProps {}

/** Shared paragraph body retained as the non-partial composition seam. */
export const LiveTranscriptLiveBody = memo(function LiveTranscriptLiveBody(
  props: LiveTranscriptLiveBodyProps
) {
  return <LiveTranscriptFinalsBlock {...props} />;
});
