import { describe, expect, it } from 'vitest';
import type { Speaker } from '../hooks/useSpeakers.js';
import type { TranscriptSegment } from '../hooks/useTranscript.js';
import { stableSpeakerOrder } from '../lib/speakerDisplay.js';
import { currentLiveSpeaker } from './LiveActiveSpeaker.js';

const spk = (id: string, extra: Partial<Speaker> = {}): Speaker =>
  ({
    id,
    meeting_id: 'm',
    label: id.toUpperCase(),
    name: null,
    match_source: 'auto',
    ...extra,
  }) as Speaker;

const seg = (speaker_id: string | null): TranscriptSegment =>
  ({ id: 's', meeting_id: 'm', text: 'hi', speaker_id }) as TranscriptSegment;

describe('currentLiveSpeaker (LUM-0034 phase F wiring)', () => {
  const speakers = [
    spk('a', { match_source: 'auto', name: 'Rashid' }),
    spk('b', { match_source: 'unknown' }),
  ];
  const order = stableSpeakerOrder(speakers);

  it('returns null when not live', () => {
    expect(currentLiveSpeaker([seg('a')], speakers, false, order)).toBeNull();
  });

  it('returns null when there are no speakers yet', () => {
    expect(currentLiveSpeaker([seg('a')], [], true, order)).toBeNull();
  });

  it('maps the latest turn to a named, recognised speaker', () => {
    const r = currentLiveSpeaker([seg('b'), seg('a')], speakers, true, order);
    expect(r).toEqual({ name: 'Rashid', status: 'auto', speakerId: 'a' });
  });

  it('shows "Speaker N" + Unidentified for an unnamed cluster', () => {
    const r = currentLiveSpeaker([seg('b')], speakers, true, order);
    expect(r?.status).toBe('unknown');
    expect(r?.name).toMatch(/^Speaker \d+$/);
  });

  it('returns null when the latest turn has no resolved speaker', () => {
    expect(currentLiveSpeaker([seg(null)], speakers, true, order)).toBeNull();
  });
});
