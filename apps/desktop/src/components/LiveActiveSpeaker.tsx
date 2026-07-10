import { useMemo } from 'react';
import type { Speaker } from '../hooks/useSpeakers.js';
import type { TranscriptSegment } from '../hooks/useTranscript.js';
import { useTranscript } from '../hooks/useTranscript.js';
import {
  type SpeakerMatchStatus,
  speakerChipLabel,
  speakerMatchStatus,
  stableSpeakerOrder,
} from '../lib/speakerDisplay.js';
import { ActiveSpeakerIndicator } from './ActiveSpeakerIndicator.js';

/**
 * Pure derivation: the current live speaker (name + acoustic identity state)
 * from the most recent finalized transcript turn. Exported for tests — no hooks
 * so the mapping logic is verifiable without a store. Returns null when not
 * live, no speakers yet, or the latest turn has no resolved speaker.
 */
export function currentLiveSpeaker(
  finalSegments: TranscriptSegment[],
  speakers: Speaker[],
  isLive: boolean,
  order: string[]
): { name: string; status: SpeakerMatchStatus; speakerId: string } | null {
  if (!isLive || speakers.length === 0) return null;
  const last = finalSegments.at(-1);
  const sid = last?.speaker_id ?? last?.speakerId ?? null;
  if (!sid) return null;
  const spk = speakers.find((s) => s.id === sid);
  if (!spk) return null;
  return { name: speakerChipLabel(spk, order), status: speakerMatchStatus(spk), speakerId: sid };
}

/**
 * Live "who is speaking now" chip for the Live Meeting surface (LUM-0034 phase
 * F). Derives the current speaker from the most recent finalized turn and
 * renders {@link ActiveSpeakerIndicator}.
 *
 * Kept as its own component so subscribing to the transcript store re-renders
 * ONLY this chip on each new final — never the whole transcript tab (the
 * perf-sensitive path; see the useTranscript store-design notes). It reads
 * `finalSegments` (referentially stable) not the ~3x/sec partial, so it updates
 * on speaker turns rather than on every partial event.
 */
export function LiveActiveSpeaker({
  meetingId,
  speakers,
  isLive,
}: {
  meetingId: string | null;
  speakers: Speaker[];
  isLive: boolean;
}) {
  const { finalSegments } = useTranscript(meetingId, { isActive: isLive });
  const order = useMemo(() => stableSpeakerOrder(speakers), [speakers]);
  const current = useMemo(
    () => currentLiveSpeaker(finalSegments, speakers, isLive, order),
    [finalSegments, speakers, isLive, order]
  );

  if (!current) return null;
  return (
    <ActiveSpeakerIndicator
      name={current.name}
      status={current.status}
      speaking={isLive}
      speakerId={current.speakerId}
      order={order}
    />
  );
}
