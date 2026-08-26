/**
 * LUM-0186 — synthetic regression coverage for unknown and provisional
 * speaker display.
 *
 * This fixture is deliberately small and invented. It exercises the production
 * grouping, naming, numbering, and voice-tag paths without retaining the shape
 * of a real meeting.
 */
import { describe, expect, it } from 'vitest';
import { type Speaker, buildSpeakerNameMap } from '../hooks/useSpeakers.js';
import type { TranscriptSegment } from '../hooks/useTranscript.js';
import { voiceTagBudgetForSurface } from '../hooks/useVoiceTags.js';
import fixture from './__fixtures__/syntheticSpeakerDisplayShape.json' with { type: 'json' };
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
  expectedSpeakerCount: number;
  speakers: FixtureSpeaker[];
  segments: {
    id: string;
    start_ms: number;
    end_ms: number;
    text: string;
    speaker_id: string | null;
  }[];
};

const meetings = (fixture as { meetings: FixtureMeeting[] }).meetings;
const scenario = meetings[0];

if (!scenario) {
  throw new Error('synthetic speaker-display fixture is empty');
}

function asSpeaker(speaker: FixtureSpeaker): Speaker {
  return { ...speaker, meeting_id: 'synthetic-meeting' } as Speaker;
}

function render(meeting: FixtureMeeting, { promoteProvisional = false } = {}) {
  const raw = meeting.speakers.map(asSpeaker);
  const isProvisional = (speaker: Speaker) =>
    (speaker.match_source ?? '').toLowerCase() === 'provisional';
  const speakerMap = promoteProvisional
    ? buildSpeakerNameMap(raw.filter((speaker) => !isProvisional(speaker)))
    : buildSpeakerNameMap(raw);
  const numbered = promoteProvisional ? raw : raw.filter((speaker) => !isProvisional(speaker));
  const order = speakerNumberingOrder(numbered);
  const sentences = groupIntoSentences(meeting.segments as unknown as TranscriptSegment[]);
  const labels = sentences.map((sentence) =>
    speakerCaptionName(sentence.speakerId, speakerMap, order)
  );
  const unknown = sentences.filter((_sentence, index) => labels[index] === UNKNOWN_SPEAKER_LABEL);

  return {
    sentences,
    labels,
    unknown,
    distinctLabels: new Set(labels).size,
  };
}

describe('synthetic speaker-display regression', () => {
  it('groups adjacent finals and keeps null and provisional rows honest', () => {
    const result = render(scenario);

    // Re-derived under LUM-0205, where an unattributed segment continues the
    // turn on screen instead of opening a row. Seven rows become five and the
    // two null-speaker rows are gone — that disappearance is the fix, not a
    // casualty of it: those were the "Unknown speaker" lines people watched
    // words appear in and then leave.
    //
    // The rows carrying a provisional *cluster* are untouched. Those have an
    // identity the engine actually asserted, so they still stand alone.
    expect(result.sentences).toHaveLength(5);
    // The unattributed "Okay." now continues this turn rather than starting an
    // "Unknown speaker" row after it.
    expect(result.sentences[0]?.text).toBe('Opening context continues. Okay.');
    expect(result.unknown).toHaveLength(2);
    expect(result.unknown.filter((sentence) => sentence.speakerId === null)).toHaveLength(0);
    expect(result.unknown.filter((sentence) => sentence.speakerId !== null)).toHaveLength(2);
  });

  it('does not invent identities for provisional clusters', () => {
    const baseline = render(scenario);
    const promoted = render(scenario, { promoteProvisional: true });

    // The property this guards is unchanged: promoting provisional clusters
    // still multiplies the labels on screen rather than resolving anyone, which
    // is why the product does not do it. Only the counts move, because the
    // null-speaker rows they were counted against no longer exist (LUM-0205).
    expect(baseline.distinctLabels).toBe(3);
    expect(promoted.distinctLabels).toBe(4);
    expect(promoted.unknown).toHaveLength(0);
    expect(promoted.distinctLabels).toBeGreaterThan(baseline.distinctLabels);
  });

  it('adds stable tags only where a diarization id exists', () => {
    const result = render(scenario);
    const order = mergeVoiceTagOrder(
      [],
      speakerOrder(result.sentences),
      new Set(scenario.speakers.map((speaker) => speaker.id)),
      voiceTagBudgetForSurface({
        isLiveCapture: false,
        configuredMaxSpeakers: scenario.expectedSpeakerCount,
      })
    );
    const tagged = result.unknown.filter(
      (sentence) => voiceTagForSpeaker(sentence.speakerId, order) !== null
    );

    // The property is unchanged: a tag appears exactly where a diarization id
    // exists and nowhere else. What moved is the untagged side — the two
    // null-speaker rows that had no id to tag are gone, because unattributed
    // words now continue the turn on screen (LUM-0205).
    expect(tagged).toHaveLength(2);
    expect(result.unknown.length - tagged.length).toBe(0);
  });

  it('keeps the live voice-tag budget bounded', () => {
    const order = mergeVoiceTagOrder(
      [],
      speakerOrder(render(scenario).sentences),
      new Set(scenario.speakers.map((speaker) => speaker.id)),
      voiceTagBudgetForSurface({
        isLiveCapture: true,
        configuredMaxSpeakers: scenario.expectedSpeakerCount,
      })
    );

    expect(order.length).toBeLessThanOrEqual(scenario.expectedSpeakerCount);
  });

  it('never demotes or renames a confirmed identity', () => {
    const result = render(scenario);
    const namedIds = new Set(
      scenario.speakers
        .filter((speaker) => (speaker.name ?? '').trim().length > 0)
        .map((speaker) => speaker.id)
    );
    const offenders = result.sentences.filter(
      (sentence, index) =>
        sentence.speakerId !== null &&
        namedIds.has(sentence.speakerId) &&
        result.labels[index] === UNKNOWN_SPEAKER_LABEL
    );

    expect(offenders).toHaveLength(0);
    expect(result.labels).toContain('Avery');
  });

  it('keeps the non-provisional projection unchanged', () => {
    const visible = scenario.speakers.filter((speaker) => speaker.match_source !== 'provisional');

    expect(visible).toHaveLength(scenario.expectedSpeakerCount);
  });
});
