import { describe, expect, it } from 'vitest';
import { type Sentence, markSpeakerContinuations } from './transcript.js';

/**
 * LUM-0207. One person talking continuously rendered as several rows, each
 * stamped with their name and avatar, so it read as several turns:
 *
 *   00:00  GH  Gitlab Host:  Assignment is okay. We have committe coming up...
 *   00:16  GH  Gitlab Host:  What kind of announcements do we make? Um...
 *   00:41  GH  Gitlab Host:  So it takes a while. So if you look back...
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
    const marked = markSpeakerContinuations([row('a', 'gh'), row('b', 'gh'), row('c', 'gh')]);
    expect(marked.map((r) => !!r.continuesSpeaker)).toEqual([false, true, true]);
  });

  it('never marks the row where the speaker changes', () => {
    const marked = markSpeakerContinuations([
      row('a', 'gh'),
      row('b', 'gh'),
      row('c', 'old-lady'),
      row('d', 'old-lady'),
      row('e', 'gh'),
    ]);
    expect(marked.map((r) => !!r.continuesSpeaker)).toEqual([false, true, false, true, false]);
  });

  it('never marks an unattributed row, which continues nobody', () => {
    // Saying an unattributed row continues the speaker above would assert an
    // identity nothing established — the defect LUM-0205 and LUM-0206 are about.
    const marked = markSpeakerContinuations([row('a', 'gh'), row('b', null), row('c', null)]);
    expect(marked.map((r) => !!r.continuesSpeaker)).toEqual([false, false, false]);
  });

  it('returns the same array when nothing needs marking', () => {
    const rows = [row('a', 'gh'), row('b', 'other')];
    expect(markSpeakerContinuations(rows)).toBe(rows);
  });
});
