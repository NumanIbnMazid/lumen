// @vitest-environment happy-dom
/**
 * LUM-0191 — the guard that was missing, twice.
 *
 * `transcriptTailView.coalesceBoundary.test.ts` pins the library composition:
 * given a folded render list and a raw commit boundary, the tail lands where
 * the final will. It says so in its own header, and it is not enough. Both
 * regressions on this ticket were *wiring*: the first fix was inert on the two
 * panes it was written for because `LiveTranscript` had already folded the list
 * before the layer saw it, and the library tests were green throughout.
 *
 * This file exercises the component. It renders the real
 * `LiveTranscriptPartialLayer` with the raw grouped finals a pane hands down,
 * and asserts the layer folds them itself and decides the lane against the
 * boundary it was given — the two halves that have to happen in the same place
 * for the words not to move.
 *
 * The second test is the guard, and it was executed red: with the boundary
 * taken from the folded row instead of the prop it reports one prefix row where
 * there must be none. The first is fixture validation — a comparison whose
 * input does not reach the code under test proves nothing, and this ticket has
 * shipped that mistake twice.
 */
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { TranscriptSegment } from '../hooks/useTranscript.js';
import { UNKNOWN_SPEAKER_LABEL, isProvisionalRowSpeaker } from '../lib/speakerDisplay.js';
import { type Sentence, appendSegmentsToSentences, speakerColor } from '../lib/transcript.js';
import { coalesceTrailingProvisionalTurn } from '../lib/transcriptTailView.js';
import { LIVE_TURN_MAX_CHARS } from '../lib/transcriptTurns.js';

const IN_FLIGHT: TranscriptSegment = {
  meeting_id: 'm',
  id: 'partial:m',
  text: 'and then the next thing I wanted to say',
  language: null,
  speaker_id: 'sp1',
  start_ms: 6_100,
  end_ms: 7_000,
};

vi.mock('../hooks/useTranscript.js', () => ({
  useTranscriptPartial: () => IN_FLIGHT,
  subscribeToPartialText: () => () => {},
}));

const { LiveTranscriptPartialLayer } = await import('./LiveTranscriptPartialLayer.js');

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let container: HTMLDivElement;
let root: Root;

beforeEach(() => {
  container = document.createElement('div');
  document.body.appendChild(container);
  root = createRoot(container);
});
afterEach(() => {
  act(() => root.unmount());
  container.remove();
});

function sentence(
  partial: Pick<Sentence, 'id' | 'startMs' | 'endMs' | 'text'> & Partial<Sentence>
): Sentence {
  return {
    speakerId: null,
    isComplete: true,
    speakerUpdatedAt: null,
    speakerUpdateReason: null,
    ...partial,
  };
}

/** Unfinished opening of a turn: no terminal punctuation, so coalescing merges. */
const OPENING = 'a '.repeat(75).trim();
/** The turn that lands after the hole. Short on its own — that is the point. */
const AFTER_HOLE = `${'b '.repeat(40).trim()}.`;

/**
 * The raw grouped finals a pane hands down: one turn, a short unattributed
 * hole, then the same speaker again. Folded they are a single row long enough
 * to trip {@link LIVE_TURN_MAX_CHARS}; the raw final the next words are
 * appended to is well under it.
 */
const RAW_FINALS: Sentence[] = [
  sentence({
    id: 'turn-1',
    text: OPENING,
    speakerId: 'sp1',
    startMs: 1_000,
    endMs: 4_000,
    isComplete: false,
  }),
  sentence({ id: 'hole', text: 'um', speakerId: null, startMs: 4_200, endMs: 4_600 }),
  sentence({ id: 'turn-2', text: AFTER_HOLE, speakerId: 'sp1', startMs: 4_800, endMs: 6_000 }),
];

/** The pane's resolver: `sp1` is a named person, everything else is unresolved. */
const speakerName = (speakerId: string | null) =>
  speakerId === 'sp1' ? 'Ada Lovelace' : UNKNOWN_SPEAKER_LABEL;

function renderLayer(finalSentences: Sentence[], commitBoundarySentences: Sentence[]) {
  const scrollRef = { current: null } as { current: HTMLDivElement | null };
  const atBottomRef = { current: false };
  const suppressScrollHandlerUntilRef = { current: 0 };
  act(() =>
    root.render(
      <LiveTranscriptPartialLayer
        meetingId="m"
        isActive={true}
        finalSentences={finalSentences}
        commitBoundarySentences={commitBoundarySentences}
        scrollRef={scrollRef}
        atBottomRef={atBottomRef}
        isLiveTailFollowMode={false}
        suppressScrollHandlerUntilRef={suppressScrollHandlerUntilRef}
        shouldVirtualize={false}
        virtualWindow={{ firstIndex: 0, endIndex: 0, topSpacerPx: 0, bottomSpacerPx: 0 }}
        renderRow={(s) => (
          <p key={s.id} data-testid="prefix-row">
            {s.text}
          </p>
        )}
        speakerName={speakerName}
        color={(speakerId) => speakerColor(speakerId, ['sp1'])}
        formatTime={() => '00:00'}
        speakerMetaTitle={() => 'Unidentified speaker'}
      />
    )
  );
  return {
    prefixRows: Array.from(container.querySelectorAll('[data-testid="prefix-row"]')),
    text: container.textContent ?? '',
  };
}

/** Where the committed final actually lands, folded the same way the layer folds. */
function committedRowIndex(): number {
  const committed = coalesceTrailingProvisionalTurn(
    appendSegmentsToSentences(RAW_FINALS, [{ ...IN_FLIGHT, id: 'final-of-partial' }]),
    (speakerId) => isProvisionalRowSpeaker(speakerId, speakerName)
  );
  return committed.findIndex((row) => row.text.includes(IN_FLIGHT.text));
}

describe('LiveTranscriptPartialLayer wiring across the provisional coalesce (LUM-0191)', () => {
  it('the fixture is the one that separates the two decisions', () => {
    const merged = coalesceTrailingProvisionalTurn(RAW_FINALS, (speakerId) =>
      isProvisionalRowSpeaker(speakerId, speakerName)
    );
    expect(merged).toHaveLength(1);
    expect(merged[0]?.text.length).toBeGreaterThanOrEqual(LIVE_TURN_MAX_CHARS);
    expect(AFTER_HOLE.length).toBeLessThan(LIVE_TURN_MAX_CHARS);
    // The committed final joins the merged row. The live tail must agree.
    expect(committedRowIndex()).toBe(0);
  });

  it('folds the raw finals itself and keeps the in-flight words on the committed row', () => {
    const { prefixRows, text } = renderLayer(RAW_FINALS, RAW_FINALS);

    // The merged row is the tail, not a stable prefix row: the in-flight words
    // continue it. A prefix row here means the layer opened a second row that
    // the final would then take away — the reflow this ticket exists to remove.
    expect(prefixRows).toHaveLength(committedRowIndex());
    expect(text).toContain(AFTER_HOLE);
    expect(text).toContain(IN_FLIGHT.text);
  });
});

/**
 * The test above renders the layer with props this file writes, so it cannot
 * see which list a *pane* chooses to hand down — and that choice is the whole
 * of both prior regressions on this ticket. No test renders `LiveTranscript`
 * (`HomeLiveCaptions.test.tsx` mocks it away), so revert the one line that
 * feeds the layer and nothing goes red.
 *
 * A source lock closes it for the cost of one test, the same way
 * `useVoiceTags.test.tsx` locks the voice-tag order's source list. It asserts
 * the rule rather than the identifier: neither list a pane passes may be a
 * coalesced view, because the layer folds and a folded input makes its own fold
 * a no-op and its boundary the merged row.
 */
describe('no pane hands the layer a pre-folded list (source lock)', () => {
  const here = dirname(fileURLToPath(import.meta.url));

  for (const file of ['LiveTranscript.tsx', 'LiveTranscriptCaptionCore.tsx']) {
    it(`${file} passes raw grouped finals and a raw commit boundary`, () => {
      const source = readFileSync(join(here, file), 'utf8');
      const element = source.slice(source.indexOf('<LiveTranscriptPartialLayer'));
      expect(element, `${file} must render <LiveTranscriptPartialLayer`).not.toBe('');

      for (const prop of ['finalSentences', 'commitBoundarySentences']) {
        const match = element.match(new RegExp(`${prop}=\\{([A-Za-z0-9_]+)\\}`));
        expect(match, `${file}: <LiveTranscriptPartialLayer needs an explicit ${prop}`).not.toBe(
          null
        );
        const identifier = match?.[1] ?? '';

        const declarationStart = source.indexOf(`const ${identifier} =`);
        expect(
          declarationStart,
          `${file}: cannot find where ${identifier} is declared`
        ).toBeGreaterThan(-1);
        const nextDeclaration = source.indexOf('\n  const ', declarationStart + 1);
        const declaration = source.slice(
          declarationStart,
          nextDeclaration > declarationStart ? nextDeclaration : source.length
        );

        expect(
          declaration.includes('coalesce'),
          `${file}: ${prop} is ${identifier}, which is already coalesced. The layer folds; giving it a folded list makes its own fold a no-op and its commit boundary the merged row, which is the reflow this ticket exists to remove.`
        ).toBe(false);
      }
    });
  }
});
