import { describe, expect, it } from 'vitest';
import type { Sentence } from './transcript.js';
import { reflowParagraphDisplayLines } from './transcriptParagraphReflow.js';
import { projectTranscriptParagraphs } from './transcriptParagraphs.js';
import { LIVE_TURN_MAX_CHARS } from './transcriptTurns.js';

function turn(
  id: string,
  speakerId: string | null,
  text: string,
  startMs: number,
  overrides: Partial<Sentence> = {}
): Sentence {
  const endMs = startMs + 900;
  return {
    id,
    turnKey: id,
    speakerId,
    startMs,
    endMs,
    text,
    speakerUpdatedAt: null,
    speakerUpdateReason: null,
    isComplete: /[.!?](?:["'”’])?\s*$/.test(text),
    ...overrides,
  };
}

describe('reflowParagraphDisplayLines — LUM-0233', () => {
  it('merges a line into the next when the earlier line does not end on terminal punctuation', () => {
    const rows = [
      turn('turn-a', 'cluster-a', 'Sentence making are not', 1_000),
      turn('turn-b', 'cluster-a', 'correct.', 2_000),
    ];
    const [paragraph] = projectTranscriptParagraphs(rows);
    const displayLines = reflowParagraphDisplayLines(paragraph?.lines ?? []);

    expect(displayLines).toHaveLength(1);
    expect(displayLines[0]?.text).toBe('Sentence making are not correct.');
    expect(displayLines[0]?.lines.map((line) => line.key)).toEqual(['turn-a', 'turn-b']);
  });

  it('keeps two lines separate when the earlier line ends on terminal punctuation', () => {
    const rows = [
      turn('turn-a', 'cluster-a', 'First line.', 1_000),
      turn('turn-b', 'cluster-a', 'Second line.', 2_000),
    ];
    const [paragraph] = projectTranscriptParagraphs(rows);
    const displayLines = reflowParagraphDisplayLines(paragraph?.lines ?? []);

    expect(displayLines).toHaveLength(2);
    expect(displayLines[0]?.text).toBe('First line.');
    expect(displayLines[1]?.text).toBe('Second line.');
    expect(displayLines[0]?.lines).toHaveLength(1);
    expect(displayLines[1]?.lines).toHaveLength(1);
  });

  it('never merges across an owner change, however the earlier line ends', () => {
    const rows = [
      turn('turn-a', 'cluster-a', 'Mine, unfinished', 1_000),
      turn('turn-b', 'cluster-b', 'theirs.', 2_000),
    ];
    const paragraphs = projectTranscriptParagraphs(rows);

    // Two owners means two paragraphs before reflow ever runs — reflow only
    // ever sees one paragraph's own lines, so a cross-owner merge is not
    // reachable, not merely declined.
    expect(paragraphs).toHaveLength(2);
    const displayLinesPerParagraph = paragraphs.map((paragraph) =>
      reflowParagraphDisplayLines(paragraph.lines)
    );
    expect(displayLinesPerParagraph[0]).toHaveLength(1);
    expect(displayLinesPerParagraph[0]?.[0]?.text).toBe('Mine, unfinished');
    expect(displayLinesPerParagraph[1]).toHaveLength(1);
    expect(displayLinesPerParagraph[1]?.[0]?.text).toBe('theirs.');
  });

  it('never merges an unattributed line with an attributed one', () => {
    const rows = [
      turn('turn-a', 'cluster-a', 'Attributed, unfinished', 1_000),
      turn('turn-unknown', null, 'unattributed.', 2_000),
    ];
    const paragraphs = projectTranscriptParagraphs(rows);

    // Unknown ownership is already a hard paragraph boundary
    // (`transcriptParagraphs.ts`), so the unattributed row is alone in its
    // own paragraph before reflow ever sees it.
    expect(paragraphs).toHaveLength(2);
    expect(paragraphs[1]?.canonicalOwnerKey).toBeNull();
    const displayLines = reflowParagraphDisplayLines(paragraphs[1]?.lines ?? []);
    expect(displayLines).toHaveLength(1);
    expect(displayLines[0]?.lines).toHaveLength(1);
    expect(displayLines[0]?.text).toBe('unattributed.');
  });

  it('splits a long merged run at sentence ends rather than printing one wall of text', () => {
    // None of the three turns ends on terminal punctuation except the last,
    // so all three merge into one group; the group's own joined text then
    // runs well past the readable limit and must split back apart — but only
    // at the one real sentence end the merge itself created.
    const opening = 'First sentence ends here.';
    const fragmentA = 'Continued fragment without a stop';
    const fragmentB = `that keeps going here ${'padding '.repeat(12).trim()}`;
    const closer = 'and finally ends this very long second sentence right here for good now.';
    const sentenceA = `${opening} ${fragmentA}`;
    const sentenceB = fragmentB;
    const sentenceC = closer;
    const rows = [
      turn('turn-a', 'cluster-a', sentenceA, 1_000),
      turn('turn-b', 'cluster-a', sentenceB, 2_000),
      turn('turn-c', 'cluster-a', sentenceC, 3_000),
    ];
    expect(rows[0]?.isComplete).toBe(false);
    expect(rows[1]?.isComplete).toBe(false);
    expect(rows[2]?.isComplete).toBe(true);
    const joined = `${sentenceA} ${sentenceB} ${sentenceC}`;
    expect(joined.length).toBeGreaterThan(LIVE_TURN_MAX_CHARS);

    const [paragraph] = projectTranscriptParagraphs(rows);
    const displayLines = reflowParagraphDisplayLines(paragraph?.lines ?? []);

    expect(displayLines.length).toBeGreaterThan(1);
    for (const displayLine of displayLines) {
      // Cut only at terminal punctuation: every row must itself end on one.
      expect(/[.!?](?:["'”’])?\s*$/.test(displayLine.text.trim())).toBe(true);
      // Every split row still carries the full covered-turn set for correction.
      expect(displayLine.lines.map((line) => line.key)).toEqual(['turn-a', 'turn-b', 'turn-c']);
    }
    expect(displayLines.map((line) => line.text).join(' ')).toBe(joined);
  });

  it('leaves a long run with no terminal punctuation whole rather than cutting mid-clause', () => {
    const unbroken = 'word '.repeat(60).trim();
    expect(unbroken.length).toBeGreaterThan(LIVE_TURN_MAX_CHARS);
    const rows = [turn('turn-a', 'cluster-a', unbroken, 1_000, { isComplete: false })];
    const [paragraph] = projectTranscriptParagraphs(rows);
    const displayLines = reflowParagraphDisplayLines(paragraph?.lines ?? []);

    expect(displayLines).toHaveLength(1);
    expect(displayLines[0]?.text).toBe(unbroken);
  });

  it('preserves every character of every covered turn — reflow moves line breaks, not words', () => {
    const rows = [
      turn('turn-a', 'cluster-a', 'Sentence making are not', 1_000),
      turn('turn-b', 'cluster-a', 'correct, and the paragraph', 2_000),
      turn('turn-c', 'cluster-a', 'is not userfriendly.', 3_000),
      turn('turn-d', 'cluster-a', 'A fresh sentence follows.', 4_000),
    ];
    const [paragraph] = projectTranscriptParagraphs(rows);
    const displayLines = reflowParagraphDisplayLines(paragraph?.lines ?? []);

    const reconstructed = displayLines.map((line) => line.text).join(' ');
    const original = rows.map((row) => row.text).join(' ');
    expect(reconstructed).toBe(original);
  });
});
