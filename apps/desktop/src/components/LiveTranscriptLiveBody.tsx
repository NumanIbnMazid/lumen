import { type ReactNode, memo, useMemo } from 'react';
import type { Sentence } from '../lib/transcript.js';
import { useLiveTranscriptPartialLayer } from './LiveTranscriptPartialLayer.js';
import {
  LiveTranscriptPartialTail,
  type LiveTranscriptPartialTailProps,
} from './LiveTranscriptPartialTail.js';

interface VirtualWindowSlice {
  firstIndex: number;
  endIndex: number;
  topSpacerPx: number;
  bottomSpacerPx: number;
}

interface LiveTranscriptFinalsBlockProps {
  prefixSentences: Sentence[];
  shouldVirtualize: boolean;
  virtualWindow: VirtualWindowSlice;
  renderRow: (sentence: Sentence, globalIndex: number) => ReactNode;
}

export const LiveTranscriptFinalsBlock = memo(
  function LiveTranscriptFinalsBlock({
    prefixSentences,
    shouldVirtualize,
    virtualWindow,
    renderRow,
  }: LiveTranscriptFinalsBlockProps) {
    const rows = shouldVirtualize
      ? prefixSentences.slice(virtualWindow.firstIndex, virtualWindow.endIndex)
      : prefixSentences;
    const startIndex = shouldVirtualize ? virtualWindow.firstIndex : 0;

    return (
      <>
        {shouldVirtualize && virtualWindow.topSpacerPx > 0 && (
          <div
            style={{ height: virtualWindow.topSpacerPx }}
            aria-hidden="true"
            data-testid="transcript-top-spacer"
          />
        )}
        {rows.map((s, sliceIdx) => renderRow(s, startIndex + sliceIdx))}
        {shouldVirtualize && virtualWindow.bottomSpacerPx > 0 && (
          <div
            style={{ height: virtualWindow.bottomSpacerPx }}
            aria-hidden="true"
            data-testid="transcript-bottom-spacer"
          />
        )}
      </>
    );
  },
  (prev, next) => {
    return (
      prev.prefixSentences === next.prefixSentences &&
      prev.shouldVirtualize === next.shouldVirtualize &&
      prev.virtualWindow === next.virtualWindow &&
      prev.renderRow === next.renderRow
    );
  }
);

export interface LiveTranscriptLiveBodyProps extends LiveTranscriptPartialTailProps {
  finalSentences: Sentence[];
  shouldVirtualize: boolean;
  virtualWindow: VirtualWindowSlice;
  renderRow: (sentence: Sentence, globalIndex: number) => ReactNode;
}

/**
 * Live-caption scroll body: stable finals prefix + isolated partial tail.
 * Re-renders on partial events but the memoised prefix block skips reconciliation
 * while only the bottom tail row is streaming text.
 */
export const LiveTranscriptLiveBody = memo(function LiveTranscriptLiveBody({
  finalSentences,
  shouldVirtualize,
  virtualWindow,
  renderRow,
  ...tailProps
}: LiveTranscriptLiveBodyProps) {
  const { prefixCount } = useLiveTranscriptPartialLayer();
  const prefixSentences = useMemo(
    () => finalSentences.slice(0, prefixCount),
    [finalSentences, prefixCount]
  );

  return (
    <>
      <LiveTranscriptFinalsBlock
        prefixSentences={prefixSentences}
        shouldVirtualize={shouldVirtualize}
        virtualWindow={virtualWindow}
        renderRow={renderRow}
      />
      <LiveTranscriptPartialTail {...tailProps} />
    </>
  );
});
