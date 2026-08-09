import { type Speaker, speakerIsProvisional } from '../hooks/useSpeakers.js';

export type SpeakerMatchStatus = 'auto' | 'manual' | 'unknown';

/**
 * Why a transcript row shows no person's name. `null` means it shows one.
 *
 * One string used to answer three different questions, and a reader could not
 * tell which one it was answering:
 *
 * - `unattributed` — `speakerId === null`. The engine attributed these words to
 *   no voice at all. "Nobody has been identified here."
 * - `unpromoted` — a cluster exists and the promotion gate has not cleared it
 *   (`buildSpeakerNameMap` in `useSpeakers.ts` maps every provisional cluster
 *   onto this entry). "A voice is here and we are still working out whose."
 * - `unnumbered` — a cluster exists, is not provisional, carries no assigned
 *   name, and is absent from the numbering order, so no `Speaker N` slot is
 *   reserved for it. Same sentence a reader hears as `unpromoted`, different
 *   subsystem behind it: the backend speaker projection has not arrived yet.
 *
 * **All three entries deliberately hold the same words today.** The owner made
 * that call in `e3897fce` (2026-07-25), which replaced `Identifying…` with
 * `Unknown speaker` at exactly these three sites. The two tests named
 * "labels a low-evidence voice honestly without promising background work" and
 * "labels an unassigned row as unknown instead of showing a permanent progress
 * state" pin it: a progress-flavoured label promises work that, for a cluster
 * the gate never clears, never arrives. So the split here is structural, not a
 * copy change — it separates the three questions in code and leaves the answer
 * where the owner put it. Changing one entry is now a one-line edit, and
 * {@link isUnknownSpeakerLabel} records exactly what that edit is and is not
 * measured to be safe from.
 *
 * The labels are identical for all not-yet-promoted speakers on purpose — a
 * provisional cluster must not be presented as an identity (LUM-0128/0129) —
 * which also means the label alone cannot tell two live speakers apart. That is
 * why rows carry a voice tag keyed on the diarization id instead (LUM-0134).
 */
export type SpeakerIdentityGap = 'unattributed' | 'unpromoted' | 'unnumbered';

const SPEAKER_IDENTITY_GAP_LABELS: Readonly<Record<SpeakerIdentityGap, string>> = Object.freeze({
  unattributed: 'Unknown speaker',
  unpromoted: 'Unknown speaker',
  unnumbered: 'Unknown speaker',
});

/** The words a row shows for one kind of identity gap. */
export function speakerIdentityGapLabel(gap: SpeakerIdentityGap): string {
  return SPEAKER_IDENTITY_GAP_LABELS[gap];
}

/**
 * The label for a row the engine attributed to no voice at all.
 *
 * Kept as a named export because several surfaces and evidence tests import it,
 * but it is the **narrowest** of the three gaps. Code asking "does this row show
 * a name?" must call {@link isUnknownSpeakerLabel}, not compare against this
 * constant: the two questions have the same answer only while all three entries
 * share one string, and the whole point of the table is that they need not.
 */
export const UNKNOWN_SPEAKER_LABEL = SPEAKER_IDENTITY_GAP_LABELS.unattributed;

/**
 * Every string that means "this row shows no identity", derived from the label
 * table rather than hand-listed.
 *
 * Exported taking the table as an argument so a test can prove the derivation
 * instead of restating the current strings — a hand-written set is exactly how a
 * copy change silently stops folding a row.
 */
export function noIdentityLabelSet(
  labels: Readonly<Record<SpeakerIdentityGap, string>>
): ReadonlySet<string> {
  return new Set(Object.values(labels));
}

// Computed once: `isUnknownSpeakerLabel` runs per row per frame on the live
// caption path, so this must not allocate a Set on every call.
const NO_IDENTITY_LABELS = noIdentityLabelSet(SPEAKER_IDENTITY_GAP_LABELS);

/**
 * True when a resolved row label carries no distinguishing information —
 * whichever of the three gaps produced it.
 *
 * This is set membership over {@link noIdentityLabelSet}, not equality with one
 * constant, which is what keeps row grouping tied to the classification instead
 * of to the words on screen. `isProvisionalRowSpeaker` folds on this predicate.
 * Today all three entries share one string, so this returns exactly what the old
 * equality test returned; the guard is for the edit after the next one.
 *
 * **What is measured and what is not.** Measured in this tree on 2026-08-08,
 * twice: giving the `unpromoted` entry different words moves no row figure on any
 * of the three committed captures — `meetingRowTruth` stays at rows 17/13/10 and
 * `captionRowStability` at 10 events / 506 chars and 1 / 50. Not because the fold
 * is insensitive but because neither gate can express the case: both build their
 * own name map instead of calling `buildSpeakerNameMap`, and the row captures
 * hold no unpromoted cluster row. So the decoupling is a structural guarantee
 * pinned by `speakerDisplay.test.ts`, NOT a regression anybody has watched this
 * predicate prevent. Do not report it as one.
 *
 * What the same mutation does move, measured: the soniox `.fails` acceptance test
 * for the owner's second complaint (`meetingCaptionQuality.test.ts:592`) stops
 * failing — `Expect test to fail` — because it selects rows by
 * `label === UNKNOWN_SPEAKER_LABEL` and the dwell it reports collapses from
 * `worst=38 frames (9120ms) unknownRowFrames=46` to `6 frames (1440ms)` and 7.
 * A copy edit can green that gate with no behaviour change at all. That test is
 * not this file's to fix; it needs this predicate in place of the equality.
 *
 * It does NOT cover labels invented outside the table. `speakerMetaTitle`'s
 * tooltip text ("Unidentified speaker", `stableSpeakerChrome.ts:41`) is outside
 * it and does not fold. Raw provider/local labels are deliberately never a
 * fallback: they are transport evidence, not reader-facing identity.
 */
export function isUnknownSpeakerLabel(name: string): boolean {
  return NO_IDENTITY_LABELS.has(name);
}

/**
 * Which of the three questions a row's missing name is answering, for callers
 * that need to tell them apart. `null` when the row shows an identity.
 *
 * Deliberately a separate function from {@link speakerCaptionName} rather than a
 * second return value: the caption resolver is on the per-row per-frame path and
 * must stay a single pass with no allocation. `speakerDisplay.test.ts` pins that
 * the two agree on every shape, which is the invariant that keeps this from
 * drifting into a second, disagreeing copy of the resolution order — two
 * surfaces folding the same transcript with two predicates is what LUM-0191 was.
 */
export function speakerIdentityGap(
  speakerId: string | null,
  speakerMap: Map<string, string>,
  order: string[]
): SpeakerIdentityGap | null {
  if (!speakerId) return 'unattributed';
  const name = speakerMap.get(speakerId)?.trim();
  // `buildSpeakerNameMap` writes the `unpromoted` label for every provisional
  // cluster instead of trusting provider/local identity material. Production
  // voice-library matches are durable, non-provisional rows, so a mapped
  // no-identity label here means "unpromoted", not "somebody named Unknown
  // speaker".
  if (name) return isUnknownSpeakerLabel(name) ? 'unpromoted' : null;
  return order.indexOf(speakerId) >= 0 ? null : 'unnumbered';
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
 * "The resolved label" now means **any** of the three
 * {@link SpeakerIdentityGap} labels, not one hard-coded string. The signature
 * stays `(speakerId, speakerName)` because six call sites across two surfaces
 * and four evidence tests build that closure over their own `speakerMap` and
 * `order`; taking the map and order directly would let the fold and the row it
 * folds resolve through different data, which is the same class of bug as the
 * two-predicate fold this function replaced.
 *
 * Two surfaces used to fold with two predicates over the same transcript. Call
 * this from both, or they will diverge again.
 *
 * **Invariant this rests on:** the resolved label, not rail admission, decides
 * whether the row is unresolved. Every provisional cluster resolves to the
 * shared sentinel and folds. A production voice-library match is durable and
 * resolves to its known identity instead. Neither transition changes the row's
 * keyed owner. `speakerDisplay.test.ts` pins both cases.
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
 * transcript-only ids fall through to the `unnumbered`
 * {@link SpeakerIdentityGap} until that projection arrives.
 *
 * This line said "render as `Identifying…`" until 2026-08-08. That was false:
 * `e3897fce` (2026-07-25) removed the last `Identifying…` literal from the app,
 * and `grep -rn Identifying apps/desktop/src apps/desktop/src-tauri/src` now
 * matches comments only — measured twice in this tree. Three more comments still
 * carry the same stale claim and are outside this file:
 * `LiveTranscript.tsx:345`, `LiveTranscriptCaptionCore.tsx:85`,
 * `transcriptTailView.ts:83`.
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

/**
 * A reader-facing assigned name, or null when the value is empty or merely a
 * case/whitespace variant of the raw provider/local diarization label.
 */
export function assignedSpeakerName(speaker: Pick<Speaker, 'name' | 'label'>): string | null {
  const name = speaker.name?.trim();
  if (!name) return null;
  const rawLabel = speaker.label.trim();
  return name.toLowerCase() === rawLabel.toLowerCase() ? null : name;
}

/** Human-readable display name without exposing raw provider/local labels. */
export function speakerDisplayName(speaker: Speaker): string {
  const name = assignedSpeakerName(speaker);
  if (name) return name;
  return speakerIdentityGapLabel(speakerIsProvisional(speaker) ? 'unpromoted' : 'unnumbered');
}

/** True when the speaker still shows only a diarization label (S1, S2, …). */
export function speakerIsUnidentified(speaker: Speaker): boolean {
  return assignedSpeakerName(speaker) === null;
}

/** Chip / caption label — "Speaker 1" for unnamed, display name otherwise. */
export function speakerChipLabel(speaker: Speaker, order: string[]): string {
  if (speakerIsProvisional(speaker)) return speakerIdentityGapLabel('unpromoted');
  if (!speakerIsUnidentified(speaker)) return speakerDisplayName(speaker);
  const idx = order.indexOf(speaker.id);
  return idx >= 0 ? `Speaker ${idx + 1}` : speakerIdentityGapLabel('unnumbered');
}

/**
 * Transcript row / caption speaker label — mirrors {@link speakerChipLabel}
 * numbering so the speaker strip and transcript lines always agree.
 *
 * The three no-identity returns are the three {@link SpeakerIdentityGap} entries,
 * in resolution order: no voice at all, then the `unpromoted` label the speaker
 * map already holds for a provisional cluster, then no reserved number.
 * {@link speakerIdentityGap} says which one a given row hit.
 */
export function speakerCaptionName(
  speakerId: string | null,
  speakerMap: Map<string, string>,
  order: string[]
): string {
  if (!speakerId) return SPEAKER_IDENTITY_GAP_LABELS.unattributed;
  const name = speakerMap.get(speakerId)?.trim();
  if (name) return name;
  const idx = order.indexOf(speakerId);
  return idx >= 0 ? `Speaker ${idx + 1}` : SPEAKER_IDENTITY_GAP_LABELS.unnumbered;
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
