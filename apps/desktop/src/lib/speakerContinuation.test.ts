import { describe, expect, it } from 'vitest';
import { type Sentence, markSpeakerContinuations } from './transcript.js';

/**
 * LUM-0207. One person talking continuously rendered as several rows, each
 * stamped with their name and avatar, so it read as several turns:
 *
 *   00:00  KP  Known person: [opening phrase]
 *   00:16  KP  Known person: [same monologue continues]
 *   00:41  KP  Known person: [same monologue continues]
 *
 * The break itself is wanted — an unbounded row is the wall of text LUM-0203
 * was about. What is not wanted is the repeated identity.
 */

const row = (id: string, speakerId: string | null): Sentence => ({
  id,
  speakerId,
  startMs: 0,
  endMs: 1_000,
  text: `words ${id}`,
  speakerUpdatedAt: null,
  speakerUpdateReason: null,
  isComplete: true,
});

describe('marking rows that continue the same speaker', () => {
  it("marks every row after the first in one speaker's run", () => {
    const marked = markSpeakerContinuations([
      row('a', 'spk-a'),
      row('b', 'spk-a'),
      row('c', 'spk-a'),
    ]);
    expect(marked.map((r) => !!r.continuesSpeaker)).toEqual([false, true, true]);
  });

  it('never marks the row where the speaker changes', () => {
    const marked = markSpeakerContinuations([
      row('a', 'spk-a'),
      row('b', 'spk-a'),
      row('c', 'spk-b'),
      row('d', 'spk-b'),
      row('e', 'spk-a'),
    ]);
    expect(marked.map((r) => !!r.continuesSpeaker)).toEqual([false, true, false, true, false]);
  });

  it('marks different cluster ids linked to one saved profile as one visual paragraph', () => {
    const identities = new Map([
      ['cluster-a', 'profile:known-person'],
      ['cluster-b', 'profile:known-person'],
    ]);
    const marked = markSpeakerContinuations(
      [row('a', 'cluster-a'), row('b', 'cluster-b')],
      identities
    );

    expect(marked.map((r) => !!r.continuesSpeaker)).toEqual([false, true]);
  });

  it('does not merge two people merely because their displayed names match', () => {
    const identities = new Map([
      ['cluster-a', 'profile:person-a'],
      ['cluster-b', 'profile:person-b'],
    ]);
    const marked = markSpeakerContinuations(
      [row('a', 'cluster-a'), row('b', 'cluster-b')],
      identities
    );

    expect(marked.map((r) => !!r.continuesSpeaker)).toEqual([false, false]);
  });

  it('an honestly unknown interruption ends the paragraph in both directions', () => {
    const identities = new Map([
      ['cluster-a', 'profile:known-person'],
      ['cluster-b', 'profile:known-person'],
    ]);
    const marked = markSpeakerContinuations(
      [row('a', 'cluster-a'), row('unknown', null), row('b', 'cluster-b')],
      identities
    );

    expect(marked.map((r) => !!r.continuesSpeaker)).toEqual([false, false, false]);
  });

  it('a late profile heal changes only chrome, never row identity or text', () => {
    const rows = [row('a', 'cluster-a'), row('b', 'cluster-b')];
    const before = markSpeakerContinuations(
      rows,
      new Map([
        ['cluster-a', 'speaker:cluster-a'],
        ['cluster-b', 'speaker:cluster-b'],
      ])
    );
    const after = markSpeakerContinuations(
      rows,
      new Map([
        ['cluster-a', 'profile:known-person'],
        ['cluster-b', 'profile:known-person'],
      ])
    );

    expect(before.map((r) => !!r.continuesSpeaker)).toEqual([false, false]);
    expect(after.map((r) => !!r.continuesSpeaker)).toEqual([false, true]);
    expect(after.map(({ id, text, speakerId }) => ({ id, text, speakerId }))).toEqual(
      rows.map(({ id, text, speakerId }) => ({ id, text, speakerId }))
    );
  });

  it('never marks an unattributed row, which continues nobody', () => {
    // Saying an unattributed row continues the speaker above would assert an
    // identity nothing established — the defect LUM-0205 and LUM-0206 are about.
    const marked = markSpeakerContinuations([row('a', 'spk-a'), row('b', null), row('c', null)]);
    expect(marked.map((r) => !!r.continuesSpeaker)).toEqual([false, false, false]);
  });

  it('returns the same array when nothing needs marking', () => {
    const rows = [row('a', 'spk-a'), row('b', 'other')];
    expect(markSpeakerContinuations(rows)).toBe(rows);
  });
});
