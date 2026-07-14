import { type Speaker, speakerIsProvisional } from '../hooks/useSpeakers.js';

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
  transcriptSpeakerIds: Array<string | null | undefined>,
  provisionalSpeakerIds: ReadonlySet<string> = new Set()
): string[] {
  const order = stableSpeakerOrder(speakers);
  const seen = new Set(order);
  for (const sid of transcriptSpeakerIds) {
    // Startup hypotheses are intentionally visible as "Identifying…", but
    // they are not yet people. Letting one enter the sticky order permanently
    // reserves Speaker 1 when the hypothesis is later discarded.
    if (!sid || provisionalSpeakerIds.has(sid) || seen.has(sid)) continue;
    seen.add(sid);
    order.push(sid);
  }
  return order;
}

/**
 * Session-sticky numbering order (LUM-0055 label-churn fix).
 *
 * Positional numbering over a created_at-sorted list renumbers people
 * mid-meeting: when a fork/merge/evidence-filter removes or reorders an
 * earlier cluster, every later "Speaker N" shifts — the reported
 * "Speaker 1 … then it becomes Speaker 2" churn. This folds each new
 * snapshot into the previous order WITHOUT ever moving or removing an id:
 * ids keep their relative first-seen position while they still exist in the
 * canonical snapshot. Merged-away hypotheses are removed so the transcript
 * and visible speaker strip cannot disagree (for example, two surviving
 * people rendering as Speaker 1 and Speaker 4). Unseen ids append at the end.
 *
 * Use for LIVE views only; post-meeting views renumber compactly from the
 * persisted first-appearance order, which is stable across reloads.
 */
export function stickyNumberingOrder(previous: string[], incoming: string[]): string[] {
  if (previous.length === 0) return incoming;
  const incomingSet = new Set(incoming.filter(Boolean));
  const retained = previous.filter((id) => incomingSet.has(id));
  const seen = new Set(retained);
  const appended = incoming.filter((id) => id && !seen.has(id));
  const next = [...retained, ...appended];
  // Referential stability: callers key useMemo/useCallback chains on the order,
  // so an unchanged order must return the SAME array, not a fresh copy.
  if (next.length === previous.length && next.every((id, index) => id === previous[index])) {
    return previous;
  }
  return next;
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
  if (speakerIsProvisional(speaker)) return 'Identifying…';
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
  if (!speakerId) return 'Identifying…';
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

/**
 * CSS variable for a match status — the SAME semantic vocabulary as
 * {@link matchStatusPillClass} (auto→info, manual→success, unknown→neutral),
 * for surfaces that render raw colors (legend dots) instead of pills.
 */
export function matchStatusColorVar(status: SpeakerMatchStatus): string {
  switch (status) {
    case 'auto':
      return 'var(--lumen-status-info-text)';
    case 'manual':
      return 'var(--lumen-status-success-text)';
    default:
      return 'var(--lumen-text-muted)';
  }
}
