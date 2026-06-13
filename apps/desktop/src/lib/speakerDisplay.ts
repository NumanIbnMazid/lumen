import type { Speaker } from '../hooks/useSpeakers.js';

export type SpeakerMatchStatus = 'auto' | 'manual' | 'unknown';

function speakerCreatedAtMs(speaker: Speaker): number {
  return speaker.created_at ?? speaker.createdAt ?? 0;
}

/**
 * Speaker ids ordered by when each voice first appeared in the meeting.
 * Unlike raw API order (sorted by diarization label `L1`…`S8`), this keeps
 * "Speaker 3" on the same person even as new clusters land later.
 */
export function stableSpeakerOrder(speakers: Speaker[]): string[] {
  return [...speakers]
    .sort((a, b) => {
      const byCreated = speakerCreatedAtMs(a) - speakerCreatedAtMs(b);
      if (byCreated !== 0) return byCreated;
      return a.id.localeCompare(b.id);
    })
    .map((s) => s.id);
}

/**
 * Numbering order that never leaves a transcript line unnumbered.
 *
 * {@link stableSpeakerOrder} only knows about speakers the backend has already
 * projected into `speakers_list`. During a brand-new speaker's first live
 * partial / first final, the transcript line already carries that speaker's id
 * while the speaker-strip refresh (debounced behind the `speaker-updated`
 * event) is still in flight, so the id is momentarily absent from the list and
 * the line would render as a bare "Speaker" with no number. Appending any
 * transcript-present ids (in first-seen order) keeps existing "Speaker N"
 * indices fixed and gives the newcomer the next number immediately; the chip
 * lands a beat later once the strip catches up — at the same index, because
 * the backend also orders speakers by first appearance.
 */
export function speakerNumberingOrder(
  speakers: Speaker[],
  transcriptSpeakerIds: Array<string | null | undefined>
): string[] {
  const order = stableSpeakerOrder(speakers);
  const seen = new Set(order);
  for (const sid of transcriptSpeakerIds) {
    if (!sid || seen.has(sid)) continue;
    seen.add(sid);
    order.push(sid);
  }
  return order;
}

export function speakerMatchStatus(speaker: Speaker): SpeakerMatchStatus {
  const raw = (speaker.matchSource ?? speaker.match_source ?? 'unknown').toLowerCase();
  if (raw === 'auto' || raw === 'voice_library') return 'auto';
  if (raw === 'manual') return 'manual';
  return 'unknown';
}

/** Human-readable display name — never falls back to raw diarization label when a name exists. */
export function speakerDisplayName(speaker: Speaker): string {
  const name = speaker.name?.trim();
  if (name) return name;
  return speaker.label;
}

/** True when the speaker still shows only a diarization label (S1, S2, …). */
export function speakerIsUnidentified(speaker: Speaker): boolean {
  const name = speaker.name?.trim();
  return !name || name === speaker.label;
}

/** Chip / caption label — "Speaker 1" for unnamed, display name otherwise. */
export function speakerChipLabel(speaker: Speaker, order: string[]): string {
  if (!speakerIsUnidentified(speaker)) return speakerDisplayName(speaker);
  const idx = order.indexOf(speaker.id);
  return idx >= 0 ? `Speaker ${idx + 1}` : speaker.label;
}

/**
 * Transcript row / caption speaker label — mirrors {@link speakerChipLabel}
 * numbering so the speaker strip and transcript lines always agree.
 */
export function speakerCaptionName(
  speakerId: string | null,
  speakerMap: Map<string, string>,
  order: string[]
): string {
  if (!speakerId) return 'Speaker';
  const name = speakerMap.get(speakerId)?.trim();
  if (name) return name;
  const idx = order.indexOf(speakerId);
  return idx >= 0 ? `Speaker ${idx + 1}` : 'Speaker';
}

export function matchStatusLabel(status: SpeakerMatchStatus): string {
  switch (status) {
    case 'auto':
      return 'Recognised';
    case 'manual':
      return 'Confirmed';
    default:
      return 'Unidentified';
  }
}

export function matchStatusPillClass(status: SpeakerMatchStatus): string {
  switch (status) {
    case 'auto':
      return 'lumen-pill lumen-pill-info';
    case 'manual':
      return 'lumen-pill lumen-pill-success';
    default:
      return 'lumen-pill lumen-pill-neutral';
  }
}
