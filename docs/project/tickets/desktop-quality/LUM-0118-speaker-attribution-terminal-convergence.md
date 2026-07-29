# LUM-0118 — Speaker attribution terminal convergence

**Status:** In Review
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-22
**Updated:** 2026-07-26
**Issue:** #163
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
- `apps/desktop/src-tauri/src/db/mod.rs` — share the terminal-visible speaker
  projection/count across meeting read models, including empty and dangling
  ownership edges.
- `apps/desktop/src-tauri/src/ipc/pipeline.rs` — expose the same durable
  projection to session detail.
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
- [x] Meeting cards and detail headers report the same terminal-visible speaker
      count: no provisional or transcript-unused internal cluster may inflate
      the list count.
- [x] Fresh isolated replay measures the reopened stop-time convergence change
      against the reported 10/88 visible-unknown baseline.
- [x] A vendor that emits two separate substantial finals for one acoustic
      owner does not hide that owner solely because it emitted fewer than three
      final fragments.

## Verification

- [x] Focused Rust and Vitest regression suites pass.
- [x] Desktop typecheck, lint, and formatting checks pass.
- [x] Fresh replay produces no permanent `Identifying…` rows.
- [x] Exact deterministic replay preserves all three durable speakers with
      7/87 (8.0%) visible unknowns; fresh native Soniox replay passes at 2/86
      (2.3%).
- [x] Captured ElevenLabs replay converges from 2/3 to 3/3 durable speakers and
      0/8 visible-unknown rows; the rebuilt native app exposes all three
      readers, with only the separate 480 ms tail left unknown.

## Risks / edge cases

- Do not inflate the visible speaker count with provisional internal clusters.
- Do not fold ambiguous boundary speech into a named person without an explicit
  manual alias or matching acoustic evidence.

## Notes / updates

- 2026-07-26 — The ElevenLabs-specific root cause was the durability projection,
  not missing audio, embeddings, threshold margin, or random timing. Reader 1
  owned two independent 7.18 s and 7.72 s finals with eight observations, but
  the projection required either three finals or one contiguous 8 s final.
  Speechmatics and Soniox happened to fragment the same speech into at least
  three finals. A new precision-preserving path confirms one owner after two
  non-overlapping finals that each carry at least five seconds of unique local
  acoustic evidence. The existing three-fragment, continuous-eight-second,
  overlap-deduplication, sparse-phantom, and boundary-conflict gates remain
  unchanged.
- 2026-07-26 — The exact captured ElevenLabs replay now passes with three
  durable speakers and 0/8 visible-unknown rows in 2.29 s. The rebuilt native
  product path (`52e61eb5-cb68-4433-b031-d1bc90cf49d6`,
  `/tmp/lumen-3speaker-elevenlabs-postfix-4Pwe0o`) persisted A1/A2/A3 as
  durable anonymous speakers and A4 as an honest 480 ms provisional tail. The
  saved UI showed three speaker chips; only the final word `moment` remained
  Unknown. Transcript scoring was 0 WER / 0 CER. Full Rust passed 776/776 with
  10 ignored; JS/TS passed 1,519 with one expected skip; typecheck passed 14/14.
- 2026-07-26 — Reopened by a fresh isolated all-vendor three-speaker desktop
  replay. Speechmatics exposed three durable speakers plus one honest
  provisional tail; Soniox converged to 3/3 with no unknown saved rows.
  ElevenLabs persisted three distinct acoustic owners with 8/8/7 embedding
  observations, but only two were terminally visible: both 7+ second turns from
  the first reader stayed `Unknown speaker`. Its long timestamped commits also
  crossed one physical handoff. A captured-final, no-vendor-cost replay
  reproduces the exact 2/3 failure deterministically in 2.2 seconds with
  2/8 visible-unknown rows. The promotion gate currently requires three
  finalized fragments or one continuous eight-second fragment; two separate
  substantial turns therefore remain provisional solely because ElevenLabs
  emits fewer, longer finals. Fix must retain the existing sparse-phantom and
  mixed-boundary precision gates.
- 2026-07-26 — Root cause of the reopened coverage failure was not global
  cadence or threshold tuning. The local acoustic clusterer correctly abstains
  on rapid handoffs, but local-first mode discarded the provider's ephemeral
  session label after commit, so stop-time reconciliation could not split a
  mixed short cluster by segment. The live buffer now retains that label only
  in memory and uses it at terminal flush after the label has independently
  anchored to exactly one substantial durable local speaker. Labels are never
  persisted or treated as cross-session identity. Two substantial local owners
  conflict and fail closed; an authority-grade acoustic contradiction still
  vetoes a repair.
- 2026-07-26 — The first rebuilt native run exposed an over-strict conflict
  rule: one 60 ms durable boundary acknowledgment vetoed several seconds of
  otherwise unique provider/local correlation. It finished with three durable
  speakers but 17/96 (17.7%) visible unknown rows and only two correlated
  repairs. The rule now ignores sub-threshold durable outliers while continuing
  to reject two substantial owners. A regression pins both the 60 ms outlier
  case and the substantial-conflict refusal.
- 2026-07-26 — Fresh post-fix native Soniox acceptance
  `d9ca1acd-e47b-4d6a-9a9b-b336d0e91a9b` replayed the same exact 270.24-second
  source through the signed managed route and production local-speaker path.
  Stop resolved 16 provider-correlated fragments. SQLite persisted 86 rows,
  zero null speaker references, two honest provisional rows (2.3%), and exactly
  three durable speakers. The rebuilt Transcript UI showed three speaker chips,
  `3 speakers` in Conversation insights, and only two terminal `Unknown
  speaker` correction controls. The unchanged deterministic gate also passes
  at 7/87 (8.0%) with all three physical speakers preserved.
- 2026-07-26 — Live desktop QA found the newest completed meeting reporting
  `20 voices` on Home while its detail header exposed only the durable speakers.
  Root cause: all meeting-list/read-model queries count every `speaker` row,
  whereas `speakers_list` removes transcript-unused rows and the UI removes
  provisional clusters. The four meeting read models now share the same
  terminal-visible count semantics. A focused database regression proves list,
  search, detail, and Trash parity while excluding provisional and unused
  internal rows. A shared backend projection also proves zero-segment meetings
  show zero speakers and dangling transcript ownership renders as one honest
  unknown in both count and detail. Fresh isolated replay remains required for
  overall terminal convergence.
- 2026-07-26 — The fresh isolated native Soniox replay used the exact exported
  270.24-second source from the reported 10/88 meeting (PCM16 mono, 48 kHz,
  SHA-256 `df7d0a5d2fdb79cec1f924da4f114d9e166c0af929b7c0f66e4d06ca8cde6bc7`).
  It **did not pass** the convergence gate: 16/87 rows (18.4%) were terminally
  visible as unknown versus the 10/88 baseline (11.4%). Six rows remained null
  and ten rows belonged to seven short provisional clusters; three durable
  speakers remained visible. Several rapid-turn provider finals were only
  60–1,620 ms, including punctuation-only rows, so the conservative repair
  correctly refused unsafe adjacency guesses but did not improve coverage.
  The same run exposed and then verified a separate 3-versus-10 analytics count
  fix under LUM-0124. At that checkpoint LUM-0118 remained In Progress; the
  later provider/local correlation acceptance below closed this gate without
  weakening false-merge safety.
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
