import { type Speaker, speakerIsProvisional } from '../hooks/useSpeakers.js';

export type SpeakerMatchStatus = 'auto' | 'manual' | 'unknown';

/**
 * The single label every not-yet-promoted speaker shares.
 *
 * It is deliberately identical for all of them — a provisional cluster must not
 * be presented as an identity (LUM-0128/0129). That also means the label alone
 * cannot tell two live speakers apart, which is why rows carry a voice tag
 * keyed on the diarization id instead (LUM-0134).
 */
export const UNKNOWN_SPEAKER_LABEL = 'Unknown speaker';

/** True when a resolved row label carries no distinguishing information. */
export function isUnknownSpeakerLabel(name: string): boolean {
  return name === UNKNOWN_SPEAKER_LABEL;
}

/**
 * The one rule that decides whether a transcript row's speaker is still
 * unresolved, for `coalesceTrailingProvisionalTurn` (LUM-0191).
 *
 * It keys off the **resolved label**, not the speaker id, and that is the
 * decision rather than an implementation detail. A row is provisional exactly
 * when the reader sees no identity on it. An id-keyed test
 * (`speakerId == null || provisionalSpeakerIds.has(id)`) answers a different
 * question and got a different answer: a transcript-only acoustic hypothesis is
 * absent from the speaker projection entirely, so it is neither null nor
 * provisional by id while still rendering as `Unknown speaker`, and the id test
 * left it on screen as a permanent unknown row.
 *
 * Two surfaces used to fold with two predicates over the same transcript. Call
 * this from both, or they will diverge again.
 *
 * **Invariant this rests on:** `buildSpeakerNameMap` resolves *every*
 * provisional cluster to the shared sentinel before it looks at the speaker's
 * name, so a provisional id can never carry an identity here. The two surfaces
 * invalidate their folds on different signals — the pane on `speakerMap`, which
 * includes provisional clusters, the layer on a revision built from the
 * promoted speakers only — and they agree today solely because no
 * provisional-only change can flip this predicate. If that ever stops being
 * true, the folds desynchronise and the row counts index a longer list than the
 * one on screen. `speakerDisplay.test.ts` pins it.
 */
export function isProvisionalRowSpeaker(
  speakerId: string | null,
  speakerName: (id: string | null) => string
): boolean {
  return isUnknownSpeakerLabel(speakerName(speakerId));
}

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
 * Authoritative numbering order for live speakers.
 *
 * Transcript rows can carry an internal acoustic hypothesis before the backend
 * has enough stable evidence to promote it. Numbering such ids optimistically
 * caused Pulse to flash Speaker 4/5 for hypotheses the speaker rail correctly
 * kept provisional. Only the backend speaker projection may reserve a number;
 * transcript-only ids render as `Identifying…` until that projection arrives.
 */
export function speakerNumberingOrder(speakers: Speaker[]): string[] {
  return stableSpeakerOrder(speakers);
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
  if (speakerIsProvisional(speaker)) return UNKNOWN_SPEAKER_LABEL;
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
  if (!speakerId) return UNKNOWN_SPEAKER_LABEL;
  const name = speakerMap.get(speakerId)?.trim();
  if (name) return name;
  const idx = order.indexOf(speakerId);
  return idx >= 0 ? `Speaker ${idx + 1}` : UNKNOWN_SPEAKER_LABEL;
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
