# LUM-0118 — Speaker attribution terminal convergence

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-22
**Updated:** 2026-07-25
**Related:** LUM-0091, LUM-0103, LUM-0089

## Problem

The `Egg Fund integration – pre-screen redirect` replay persisted 56 of 212
segments without a speaker. Forty-two had already received local acoustic
attribution, but final snapshot filtering removed their provisional speaker and
nulled the segment reference. The UI renders null/provisional attribution as
`Identifying…` forever, guesses adjacent ownership for some unresolved speech,
and can retain an unnamed fork even after the same diarization alias has been
manually assigned to a named speaker.

## Goals

- Never present a terminal transcript row as if identity work is still running.
- Preserve attributed turn boundaries when weak identities are hidden from the
  speaker rail.
- Make manual speaker identity authoritative over later duplicate forks and
  transcript labels.

## Non-goals

- Inventing a person identity where acoustic evidence is genuinely ambiguous.
- Treating provider diarization labels as cross-session identity.

## Scope

### In scope

- Live-buffer snapshot projection and persisted transcript invariants.
- Transcript labeling and provisional-turn coalescing.
- Manual alias/fork convergence.
- Regression and exact-recording replay verification.

### Out of scope

- Replacing the acoustic embedding model.

## Implementation plan

- `apps/desktop/src-tauri/src/db/transcript_document.rs` — preserve safe turn
  ownership and canonicalize manual alias conflicts before persistence.
- `apps/desktop/src/lib/speakerDisplay.ts` — use an honest terminal label.
- `apps/desktop/src/lib/transcriptTailView.ts` — stop guessing ownership across
  different-speaker boundaries.
- Relevant Rust/Vitest suites — encode the persisted and visible invariants.

## Data model / migrations

None; repair uses the existing document schema and alias metadata.

## Acceptance criteria

- [x] No persisted segment that references an evidence-bearing local cluster
      is nulled solely because that cluster is provisional.
- [x] Unresolved rows use a terminal `Unknown speaker` label, never permanent
      `Identifying…`.
- [x] Unresolved speech between different speakers remains its own turn.
- [x] A named/manual alias wins over a duplicate anonymous fork, including all
      transcript rows.
- [x] Exact Sentrana replay is verified after the changes.
- [ ] Fresh isolated replay measures the reopened stop-time convergence change
      against the reported 10/88 visible-unknown baseline.

## Verification

- [x] Focused Rust and Vitest regression suites pass.
- [x] Desktop typecheck, lint, and formatting checks pass.
- [x] Fresh replay produces no permanent `Identifying…` rows.

## Risks / edge cases

- Do not inflate the visible speaker count with provisional internal clusters.
- Do not fold ambiguous boundary speech into a named person without an explicit
  manual alias or matching acoustic evidence.

## Notes / updates

- 2026-07-25 — Reopened after the owner reported a high volume of terminal
  `Unknown speaker` rows. Read-only inspection of the newest completed session
  found 10/88 visible-unknown rows (11.4%): six truly unattributed rows plus
  four rows attached to valid but provisional local clusters. The 2026-07-23
  relay-affected session had 125/466 (26.8%). Work in progress separates
  unattributed from unnamed/provisional presentation, adds bounded stop-time
  acoustic reconciliation, and verifies the same coverage contract across all
  implemented live vendors.
- 2026-07-25 — Implemented the bounded stop-time repair. Null rows may consume
  late acoustic evidence only when every overlapping observation agrees and
  covers at least half the row. A short null/provisional run inherits a speaker
  only when close neighbours on both sides agree. Tests prove conflicting
  evidence, different-speaker handoffs, one-sided tails, and long runs remain
  unknown. The newest session's one 120 ms same-speaker interjection is now
  repairable; startup and genuine-boundary fragments remain honest abstentions.
- 2026-07-22 — Exact persisted meeting inspected: 56 null speaker references,
  42 carrying prior local-attribution reasons; Imran’s manual row aliases A19
  while a separate anonymous A19 row still owns 21 segments.
- 2026-07-22 — Post-fix 468.1-second local-first replay consumed all 212 real
  finals and converged to exactly 3 durable speakers with zero dangling speaker
  references. An independent Speechmatics enhanced batch run on the same WAV
  returned exactly S1/S2/S3 (1,209 words). The affected stored meeting was
  repaired through the product UI: Speaker 3 merged into Imran and the meeting
  now exposes exactly Numan, Abheek, and Imran.
- 2026-07-22 — The original recording retains 56 genuinely unresolved legacy
  rows because the prior snapshot already discarded their cluster references.
  They now render terminal `Unknown speaker` labels with an accessible correction
  control; no identity is fabricated from one-sided adjacency.
