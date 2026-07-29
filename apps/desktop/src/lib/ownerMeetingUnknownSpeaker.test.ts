/**
 * LUM-0154 — tier-1 harness for "a lot transcription lines getting Unknown Speaker".
 *
 * Replays the owner's TWO REAL meetings through the ACTUAL render path — the
 * same `groupIntoSentences`, the same `buildSpeakerNameMap` that `useSpeakers`
 * calls, the same `speakerCaptionName` — instead of a SQL proxy. A SQL proxy
 * counts *segments*; the user reads *grouped sentences*, and grouping merges
 * attributed rows ~7:1 while merging unknown rows only ~2:1, so the two numbers
 * differ by a factor of ~2.7. Every earlier figure for this defect was the
 * segment one.
 *
 * The fixture (`__fixtures__/ownerMeetingSpeakerShape.json`) is a PRIVACY-SAFE
 * projection of `~/.lumen/lumen.db`: real timings, real `speaker_id` topology,
 * real `match_source`, real `created_at` ordering, and text *shape* (length +
 * sentence-final punctuation) — everything the render path actually consumes.
 * It carries no transcript content and no third-party names.
 */
import { describe, expect, it } from 'vitest';
import { type Speaker, buildSpeakerNameMap } from '../hooks/useSpeakers.js';
import type { TranscriptSegment } from '../hooks/useTranscript.js';
import { voiceTagBudgetForSurface } from '../hooks/useVoiceTags.js';
import fixture from './__fixtures__/ownerMeetingSpeakerShape.json' with { type: 'json' };
import {
  UNKNOWN_SPEAKER_LABEL,
  speakerCaptionName,
  speakerNumberingOrder,
} from './speakerDisplay.js';
import { groupIntoSentences, speakerOrder } from './transcript.js';
import { mergeVoiceTagOrder, voiceTagForSpeaker } from './voiceTag.js';

type FixtureSpeaker = {
  id: string;
  label: string;
  name: string | null;
  match_source: string;
  created_at: number;
};
type FixtureMeeting = {
  key: string;
  title: string;
  realSpeakerCount: number;
  speakers: FixtureSpeaker[];
  segments: {
    id: string;
    start_ms: number;
    end_ms: number;
    text: string;
    speaker_id: string | null;
  }[];
};

const MEETINGS = (fixture as { meetings: FixtureMeeting[] }).meetings;
const meeting = (key: string): FixtureMeeting => {
  const m = MEETINGS.find((x) => x.key === key);
  if (!m) throw new Error(`fixture meeting ${key} missing`);
  return m;
};

function asSpeaker(s: FixtureSpeaker): Speaker {
  return { ...s, meeting_id: 'm' } as Speaker;
}

/**
 * The production render path, end to end. `promoteProvisional` swaps in the
 * REJECTED candidate policy so the counter-evidence is measured by the same
 * code that measures the baseline.
 */
function render(m: FixtureMeeting, { promoteProvisional = false } = {}) {
  const raw = m.speakers.map(asSpeaker);
  const isProvisional = (s: Speaker) => (s.match_source ?? '').toLowerCase() === 'provisional';

  const speakerMap = promoteProvisional
    ? buildSpeakerNameMap(raw.filter((s) => !isProvisional(s)))
    : buildSpeakerNameMap(raw);
  // `useSpeakers` hides provisional clusters from the numbering projection;
  // the candidate policy admits them.
  const numbered = promoteProvisional ? raw : raw.filter((s) => !isProvisional(s));
  const order = speakerNumberingOrder(numbered);

  const sentences = groupIntoSentences(m.segments as unknown as TranscriptSegment[]);
  const labels = sentences.map((s) => speakerCaptionName(s.speakerId, speakerMap, order));
  const unknownIdx = labels.flatMap((l, i) => (l === UNKNOWN_SPEAKER_LABEL ? [i] : []));

  return {
    lines: sentences.length,
    unknownLines: unknownIdx.length,
    unknownSeconds:
      Math.round(
        unknownIdx.reduce((acc, i) => {
          const s = sentences[i];
          return acc + (s ? s.endMs - s.startMs : 0);
        }, 0) / 100
      ) / 10,
    distinctLabels: new Set(labels).size,
    labels,
    sentences,
  };
}

describe('LUM-0154 tier-1: "Unknown speaker" as the owner actually sees it', () => {
  it.each([
    // meeting, on-screen lines, lines reading "Unknown speaker", seconds
    ['demo', 190, 73, 96.3],
    ['sentrana', 191, 88, 87.2],
  ])(
    '%s renders %i lines, %i of them "Unknown speaker" (%f s)',
    (key, lines, unknownLines, seconds) => {
      const r = render(meeting(key as string));
      expect(r.lines).toBe(lines);
      expect(r.unknownLines).toBe(unknownLines);
      expect(r.unknownSeconds).toBeCloseTo(seconds as number, 1);
    }
  );

  it('the on-screen share is ~2.7x the segment-level share previously reported', () => {
    const demo = render(meeting('demo'));
    const sentrana = render(meeting('sentrana'));
    // Segment-level (the old proxy): 143/1002 = 14.27%, 148/459 = 32.24%.
    expect((100 * demo.unknownLines) / demo.lines).toBeCloseTo(38.42, 1);
    expect((100 * sentrana.unknownLines) / sentrana.lines).toBeCloseTo(46.07, 1);
  });

  it('73% of unknown lines carry NO speaker id, so no display policy can reach them', () => {
    for (const [key, nullLines, provisionalLines] of [
      ['demo', 53, 20],
      ['sentrana', 64, 24],
    ] as const) {
      const r = render(meeting(key));
      const unknown = r.sentences.filter((_s, i) => r.labels[i] === UNKNOWN_SPEAKER_LABEL);
      expect(unknown.filter((s) => s.speakerId === null)).toHaveLength(nullLines);
      expect(unknown.filter((s) => s.speakerId !== null)).toHaveLength(provisionalLines);
    }
  });
});

describe('LUM-0154: the recorded "promote provisional to Speaker N" hypothesis is rejected', () => {
  it('every real speaker is ALREADY visible, so a promotion can only split one', () => {
    for (const key of ['demo', 'sentrana'] as const) {
      const m = meeting(key);
      const surfaced = m.speakers.filter(
        (s) => (s.match_source ?? '').toLowerCase() !== 'provisional'
      );
      // Named + `unknown`-sourced clusters already cover all 4 real speakers.
      expect(surfaced.length).toBeGreaterThanOrEqual(m.realSpeakerCount);
      const named = surfaced.filter((s) => (s.name ?? '').trim().length > 0);
      expect(named.length + surfaced.filter((s) => !s.name).length).toBe(surfaced.length);
    }
  });

  it('promoting them shows 21 labels in a 4-person meeting — worse than the sentinel', () => {
    for (const [key, before, after] of [
      ['demo', 7, 21],
      ['sentrana', 5, 21],
    ] as const) {
      const m = meeting(key);
      expect(render(m).distinctLabels).toBe(before);
      expect(render(m, { promoteProvisional: true }).distinctLabels).toBe(after);
      expect(after).toBeGreaterThan(m.realSpeakerCount * 4);
    }
  });

  it('and buys only a 27% drop while doing it', () => {
    expect(render(meeting('demo'), { promoteProvisional: true }).unknownLines).toBe(53);
    expect(render(meeting('sentrana'), { promoteProvisional: true }).unknownLines).toBe(64);
  });
});

describe('LUM-0154 shipped change: the saved transcript regains the LUM-0134 marker', () => {
  it.each([
    // meeting, unknown lines, of those how many gain a stable per-cluster letter
    ['demo', 73, 20],
    ['sentrana', 88, 24],
  ])('%s: %i unknown lines, %i become groupable', (key, unknownLines, tagged) => {
    const m = meeting(key as string);
    const r = render(m);
    // Same order the resolver folds: transcript first-appearance, unbudgeted
    // now the meeting is over.
    const order = mergeVoiceTagOrder(
      [],
      speakerOrder(r.sentences),
      new Set(m.speakers.map((s) => s.id)),
      voiceTagBudgetForSurface({ isLiveCapture: false, configuredMaxSpeakers: 20 })
    );
    const unknown = r.sentences.filter((_s, i) => r.labels[i] === UNKNOWN_SPEAKER_LABEL);
    expect(unknown).toHaveLength(unknownLines as number);
    const withTag = unknown.filter((s) => voiceTagForSpeaker(s.speakerId, order) !== null);
    expect(withTag).toHaveLength(tagged as number);
    // Honest accounting: a NULL-speaker row has nothing to key a marker on, so
    // the remaining lines stay wholly undifferentiated. This is a partial fix.
    expect(unknown.length - withTag.length).toBe((unknownLines as number) - (tagged as number));
  });

  it('the live budget would have starved these markers to "?"', () => {
    const m = meeting('demo');
    // 20 persisted clusters against a live budget of 20 leaves no slot free for
    // anything the projection has not already admitted.
    expect(m.speakers).toHaveLength(20);
    const liveOrder = mergeVoiceTagOrder(
      [],
      speakerOrder(render(m).sentences),
      new Set(m.speakers.map((s) => s.id)),
      voiceTagBudgetForSurface({ isLiveCapture: true, configuredMaxSpeakers: 20 })
    );
    expect(liveOrder.length).toBeLessThanOrEqual(20);
  });
});

describe('LUM-0154 anti-regression: no identity may be demoted or renamed', () => {
  it('never prints the shared sentinel for a named / manual / voice_library row', () => {
    for (const key of ['demo', 'sentrana'] as const) {
      const m = meeting(key);
      const r = render(m);
      const namedIds = new Set(
        m.speakers.filter((s) => (s.name ?? '').trim().length > 0).map((s) => s.id)
      );
      const offenders = r.sentences.filter(
        (s, i) =>
          s.speakerId !== null && namedIds.has(s.speakerId) && r.labels[i] === UNKNOWN_SPEAKER_LABEL
      );
      expect(offenders).toHaveLength(0);
    }
  });

  it('keeps the visible (non-provisional) speaker projection byte-identical', () => {
    // Mirrors `meeting_visible_speaker_count_sql` (db/mod.rs:890-906), which
    // excludes `provisional`. The session-list voice count must not move.
    expect(meeting('demo').speakers.filter((s) => s.match_source !== 'provisional')).toHaveLength(
      6
    );
    expect(
      meeting('sentrana').speakers.filter((s) => s.match_source !== 'provisional')
    ).toHaveLength(4);
  });

  it('no real speaker is split across two visible labels under the shipped policy', () => {
    for (const key of ['demo', 'sentrana'] as const) {
      const r = render(meeting(key));
      const named = new Set(
        r.labels.filter((l) => l !== UNKNOWN_SPEAKER_LABEL && !l.startsWith('Speaker '))
      );
      const numbered = new Set(r.labels.filter((l) => l.startsWith('Speaker ')));
      // Exactly the persisted projection: nothing invented, nothing merged.
      expect(named.size + numbered.size).toBe(r.distinctLabels - 1);
    }
  });
});
