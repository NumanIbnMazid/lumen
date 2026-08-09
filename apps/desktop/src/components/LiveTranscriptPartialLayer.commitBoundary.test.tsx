// @vitest-environment happy-dom
/**
 * LUM-0191 — component wiring for immutable backend turn membership.
 *
 * The layer receives already-grouped current-format rows. It may mark
 * continuation chrome, but it must never fold an unresolved row into either
 * neighbour. A partial with the last row's key stays in that one row from live
 * text through finalization.
 */
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { TranscriptSegment } from '../hooks/useTranscript.js';
import { UNKNOWN_SPEAKER_LABEL } from '../lib/speakerDisplay.js';
import {
  type Sentence,
  appendSegmentsToSentences,
  groupIntoSentences,
  speakerColor,
} from '../lib/transcript.js';
import { coalesceTrailingProvisionalTurn } from '../lib/transcriptTailView.js';

const TURN_ONE = 'turn-11111111111111111111111111111111';
const TURN_HOLE = 'turn-22222222222222222222222222222222';
const TURN_TWO = 'turn-33333333333333333333333333333333';

const IN_FLIGHT: TranscriptSegment = {
  meeting_id: 'm',
  id: 'partial:m',
  text: 'and then the next thing I wanted to say',
  language: null,
  speaker_id: 'sp1',
  turn_key: TURN_TWO,
  start_ms: 6_100,
  end_ms: 7_000,
};

let currentPartial: TranscriptSegment = IN_FLIGHT;

vi.mock('../hooks/useTranscript.js', () => ({
  useTranscriptPartial: () => currentPartial,
  subscribeToPartialText: () => () => {},
}));

const { LiveTranscriptPartialLayer } = await import('./LiveTranscriptPartialLayer.js');

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let container: HTMLDivElement;
let root: Root;

beforeEach(() => {
  currentPartial = IN_FLIGHT;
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

/** Unfinished opening of a turn. */
const OPENING = 'a '.repeat(75).trim();
/** The current turn after the interruption. */
const AFTER_HOLE = `${'b '.repeat(40).trim()}.`;

/**
 * The raw keyed finals a pane hands down: one turn, a short unresolved
 * interruption, then the first speaker again. Membership keeps all three rows.
 */
const RAW_FINALS: Sentence[] = [
  sentence({
    id: TURN_ONE,
    turnKey: TURN_ONE,
    text: OPENING,
    speakerId: 'sp1',
    startMs: 1_000,
    endMs: 4_000,
    isComplete: false,
  }),
  sentence({
    id: TURN_HOLE,
    turnKey: TURN_HOLE,
    text: 'um',
    speakerId: null,
    startMs: 4_200,
    endMs: 4_600,
  }),
  sentence({
    id: TURN_TWO,
    turnKey: TURN_TWO,
    text: AFTER_HOLE,
    speakerId: 'sp1',
    startMs: 4_800,
    endMs: 6_000,
  }),
];

/** The pane's resolver: `sp1` is a named person, everything else is unresolved. */
const speakerName = (speakerId: string | null) =>
  speakerId === 'sp1' ? 'Ada Lovelace' : UNKNOWN_SPEAKER_LABEL;

function renderLayer(
  finalSentences: Sentence[],
  commitBoundarySentences: Sentence[],
  speakerContinuationMap: ReadonlyMap<string, string> = new Map()
) {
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
        speakerContinuationMap={speakerContinuationMap}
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

/** Where the committed final lands when its backend key matches the last row. */
function committedRowIndex(): number {
  const committed = appendSegmentsToSentences(RAW_FINALS, [
    { ...IN_FLIGHT, id: 'final-of-partial' },
  ]);
  return committed.findIndex((row) => row.text.includes(IN_FLIGHT.text));
}

describe('LiveTranscriptPartialLayer keyed membership wiring (LUM-0191)', () => {
  it('display-time provisional handling leaves every settled keyed row untouched', () => {
    const displayed = coalesceTrailingProvisionalTurn(RAW_FINALS, () => true);
    expect(displayed).toBe(RAW_FINALS);
    expect(displayed.map((row) => [row.id, row.text])).toEqual([
      [TURN_ONE, OPENING],
      [TURN_HOLE, 'um'],
      [TURN_TWO, AFTER_HOLE],
    ]);
    expect(committedRowIndex()).toBe(2);
  });

  it('keeps the matching in-flight words on the committed keyed row', () => {
    const { prefixRows, text } = renderLayer(RAW_FINALS, RAW_FINALS);

    // The matching last row is the mutable tail, so only the two rows before it
    // are stable prefix rows. Finalization keeps the same row index/key.
    expect(prefixRows).toHaveLength(committedRowIndex());
    expect(text).toContain(AFTER_HOLE);
    expect(text).toContain(IN_FLIGHT.text);
  });

  it('keeps a new keyed partial under one canonical-person paragraph', () => {
    const firstTurn = sentence({
      id: TURN_ONE,
      turnKey: TURN_ONE,
      text: 'The person begins a longer thought.',
      speakerId: 'cluster-a',
      startMs: 1_000,
      endMs: 3_000,
    });
    currentPartial = {
      ...IN_FLIGHT,
      id: 'partial:new-turn',
      turn_key: TURN_TWO,
      speaker_id: 'cluster-b',
      start_ms: 3_200,
      end_ms: 4_000,
    };
    const identities = new Map([
      ['cluster-a', 'profile:known-person'],
      ['cluster-b', 'profile:known-person'],
    ]);

    renderLayer([firstTurn], [firstTurn], identities);

    const tail = container.querySelector('article');
    expect(tail?.classList.contains('lumen-transcript-turn--continuation')).toBe(true);
    expect(tail?.querySelector('.lumen-transcript-speaker-name')).toBeNull();
    expect(tail?.querySelector('.lumen-transcript-turn-colon')).toBeNull();
    expect(tail?.textContent).toContain(IN_FLIGHT.text);
  });

  it('keeps neighbour inference only in the wholly keyless legacy grouper', () => {
    const legacy = groupIntoSentences([
      {
        id: 'legacy-a',
        meeting_id: 'm',
        text: 'Alpha.',
        language: null,
        speaker_id: 'sp-a',
        start_ms: 0,
        end_ms: 1_000,
      },
      {
        id: 'legacy-hole',
        meeting_id: 'm',
        text: 'three opening words',
        language: null,
        speaker_id: null,
        start_ms: 1_000,
        end_ms: 1_600,
      },
      {
        id: 'legacy-b',
        meeting_id: 'm',
        text: 'Beta.',
        language: null,
        speaker_id: 'sp-b',
        start_ms: 1_600,
        end_ms: 2_500,
      },
    ]);
    expect(legacy.map((row) => [row.speakerId, row.text])).toEqual([
      ['sp-a', 'Alpha.'],
      ['sp-b', 'three opening words Beta.'],
    ]);
  });
});

/**
 * The test above renders the layer with props this file writes, so it cannot
 * see which list a *pane* chooses to hand down — and that choice is the whole
 * of both prior regressions on this ticket. No test renders `LiveTranscript`
 * (`HomeLiveCaptions.test.tsx` mocks it away), so revert the one line that
 * feeds the layer and nothing goes red.
 *
 * A source lock keeps pane inputs raw. Backend-key grouping is the only
 * current-format membership authority, so no pane may pre-fold the list by
 * display names before it reaches the layer.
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
          `${file}: ${prop} is ${identifier}, which is already coalesced. Current-format membership comes from backend turn keys, not display-time neighbours.`
        ).toBe(false);
      }
    });
  }
});
