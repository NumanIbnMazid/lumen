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

    expect(result.sentences).toHaveLength(7);
    expect(result.sentences[0]?.text).toBe('Opening context continues.');
    expect(result.unknown).toHaveLength(4);
    expect(result.unknown.filter((sentence) => sentence.speakerId === null)).toHaveLength(2);
    expect(result.unknown.filter((sentence) => sentence.speakerId !== null)).toHaveLength(2);
  });

  it('does not invent identities for provisional clusters', () => {
    const baseline = render(scenario);
    const promoted = render(scenario, { promoteProvisional: true });

    expect(baseline.distinctLabels).toBe(3);
    expect(promoted.distinctLabels).toBe(5);
    expect(promoted.unknown).toHaveLength(2);
    expect(promoted.distinctLabels).toBeGreaterThan(scenario.expectedSpeakerCount * 2);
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

    expect(tagged).toHaveLength(2);
    expect(result.unknown.length - tagged.length).toBe(2);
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
