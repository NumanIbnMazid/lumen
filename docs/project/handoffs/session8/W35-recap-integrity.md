# W35 — Recap output integrity (LUM-0171, LUM-0172, LUM-0173)

**Session:** 8 **Branch:** `feat/lum-0119-speaker-harness` **HEAD at start:** `cb3637d`
**Date:** 2026-07-29
**Prior rounds:** `session7/W26-recap-fabrication.md`, `session7/W31-REFUTE-recap.md`,
`session7/W21-summary-path-audit.md`

Nothing is merged. `main` is `95b44b8`; HEAD is not a descendant. All three tickets are
**In Progress** and stay there.

---

## 0. Corpus and method

Read-only copy of the owner's live store at `~/.lumen/lumen.db`, taken to the session scratchpad
at 0600 **including the `-wal` and `-shm` files**. This matters: W26/W31 worked from a copy
without the WAL and therefore saw a slightly older population.

| | this round (W35) | W26 / W31 |
|---|---|---|
| summaries | **179** | 181 |
| sections | **892** | 899 |
| action items | **410** (all on transcript-bearing meetings) | 426 / 410 |
| key timestamps | **761** | 773 |
| transcript segments | **95,187** | 95,187 |
| speaker rows | **1,754** (1,571 with `name` NULL) | 1,754 |

`PRAGMA quick_check` = `ok`. `~/.lumen` was opened read-only and never written. The measurement
scripts live in the scratchpad and are **not** committed (they read real meeting content).

**Every headline below was re-derived with an independent implementation before being used.**
That is not ceremony: my first-pass quote extractor reproduced W26's *retracted* v1 behaviour
almost exactly (88.6 % strict failure vs W26's self-caught 76.2 % — "three-quarters my own
regex"). Had I published that, it would have been the fifth retraction in this project.

### Reproduction results

| prior figure | source | W35 independent value | verdict |
|---|---|---|---|
| action items with a bare `S<n>` token | W31 57/410 = 13.9 % [10.9, 17.6] | **57/410 = 13.9 % [10.9, 17.6]** | exact |
| (item, token) pairs matching no speaker row | W31 21/64 = 33 % | **21/64 = 32.8 % [22.6, 45.0]** | exact |
| summaries with every section's `transcript_context` NULL | W31 5 | **5** | exact |
| summaries with every section `transcript_context` **and** `anchor_time_s` NULL | W31 1 | **1** | exact |
| quotes not verbatim, convention A1 | W26 24.1 % | **23.4 % [21.4, 25.5]** | reproduced |
| convention A2 (all fragments) | W31 23.9 % | **23.6 % [21.7, 25.7]** | reproduced |
| convention A3 (no ellipsis split) | W31 38.3 % | **37.9 % [35.6, 40.3]** | reproduced |
| convention A4 (character containment) | W31 36.3 % | **37.8 % [35.5, 40.2]** | reproduced |
| C `coverage < 0.2`, MIN_TOK=3 | W26 5.6 % | **5.6 % [4.6, 6.8]** | exact |
| B `coverage < 0.8`, MIN_TOK=3 | W26 13.9 % | **14.1 % [12.5, 15.9]** | reproduced |

Residual differences on the quote conventions come from a 1,662 vs 1,688 claim denominator
(different abstention and short-fragment handling, plus the two WAL-deleted summaries). Direction
and magnitude agree throughout.

---

## 1. LUM-0171 — action items addressed to diarization tokens

**Ticket:** `docs/project/tickets/desktop-quality/LUM-0171-recap-action-items-are-addressed-to-diarization-tokens.md`
**Issue:** #228 **Status:** In Progress

### Measurement

- **57/410 = 13.9 % [10.9, 17.6]** of action items carry a bare `S<n>` token.
- **60/410 = 14.6 % [11.5, 18.4]** carry any `[A-Z]<n>`-shaped token.
- **19/179 = 10.6 %** of summaries carry at least one.
- **43 of 60** items have the token in the owner slot itself.
- Occurrence census over the affected items: **44 bare, 13 colon (`S1:`), 9 slash (`S4/…`)**.

### Two design constraints, both confirmed against data

**(a) Shape guard, not label cross-check.** 21 of 64 (item, token) pairs — **32.8 %
[22.6, 45.0]** — correspond to no `speaker.label` row in that meeting. A cross-check would pass
a third of real cases. Confirmed independently this round.

**(b) Colon and slash forms.** A guard that splits on whitespace and compares whole tokens
**misses 17 of the 57 affected items (29.8 %)** — 11 colon-only, 8 slash-only. The boundary must
be non-alphanumeric.

### Extension the brief did not have

The brief specified `S<n>`. The real label space is wider: **145 distinct labels in four
families — `A` (66), `S` (50), `L` (19), `M` (2)**, plus 7 bare-digit labels, minted by
`speaker_engine/mod.rs` as `L{n}` (wire ordinal, :437), `S{n}` (:500) and `A{n}` (acoustic
ordinal, :796). Shipped action items contain `A1`, `A3`, `A4` alongside the `S` family, and all
three A-tokens **do** match real speaker rows in their meetings — genuine leaks, not paper sizes.
A guard hard-coded to `S` would have been correct for one vendor and wrong for the others.

### False-positive control

Full census of `[A-Z]\d{1,3}` across the corpus:

- **action items (410):** `S2:18 S3:16 S1:12 S4:7 S6:5 S5:4 S7:2 S9:1 S28:1 A3:1 A4:1 A1:1` —
  **zero** non-speaker shapes.
- **section content (892):** the same families plus a single `Q3` (a real calendar quarter).

`Q`, `P` and `H` are never minted as speaker labels, so `NON_SPEAKER_TOKEN_SHAPES` excludes
`Q1–Q4`, `P0–P4`, `H1–H2`. Cost today: zero. Benefit: the guard cannot turn "ship by Q3" into
"ship by Unassigned" and raise a false banner.

### Decision — repair once, then degrade

Hard-rejecting was rejected. 10.6 % of recaps carry an affected item, and **the bounded repair's
success rate is not measurable offline** — it needs a live gateway round-trip. A design whose
worst case depends on that unknown is the wrong bet; the worst case of degrading is one mangled
owner slot, the worst case of rejecting is 10.6 % of recaps failing to generate. Every other
hard-failing class is structural (schema, template shape); this one is localised to single items.

Degrade replaces each token with `Unassigned` and leaves the rest byte-identical. It does **not**
promote the parenthetical of the `TOKEN (Name):` shape (5 of 60 items) to a real owner — that
parenthetical is model-emitted and unverified. Real names already in the item survive.

Loud, not silent: the degrade sets `summary.fallback_notice`.

### Correction to W21 F11

W21 recorded that `fallback_notice` is *"read by nothing in the UI"*. **That is wrong.**
`apps/desktop/src/components/SessionRecapTab.tsx:1572-1583` renders it as a warning banner, and
`SummaryRow` serialises it as `fallbackNotice` (camelCase). The column is **written**, not read,
that was dead: `post_meeting.rs:425` was a literal `let fallback = None::<String>;`. The whole
degradation channel — schema, both sync directions, IPC, UI render — was already built and
starved of input.

### Code

- `apps/desktop/src-tauri/src/assemblyai_gateway_recap.rs` — `diarization_token_ranges`,
  `degrade_diarization_tokens`, `NON_SPEAKER_TOKEN_SHAPES`, `SpeakerTokenPolicy`,
  `RecapValidationClass::ActionSpeakerToken` + its repair instruction; enforcement placed beside
  `validate_recap_identity_certainty` and **before** the contract branch so the custom-template
  path (LUM-0167) is covered; `GatewayRecapOut.degradation_notice`; chunk-notice propagation in
  `finish_chunked_chat` so long meetings do not degrade silently.
- `apps/desktop/src-tauri/src/post_meeting.rs:425` — writes the notice to `fallback_notice`.

### Evidence tier reached: **1 (owner's real meeting data), for detection only**

`cargo test assemblyai_gateway_recap` → `test result: ok. 24 passed; 0 failed`.

The corpus replay is the load-bearing evidence, not the unit tests. `corpus_replay_matches_the_measured_detection_count`
runs the **shipped guard** over all 410 real action items exported read-only from the owner's
database and asserts the detection count. It flags **exactly 60**, matching the independent Node
measurement, and degrading is idempotent with no residual token on any of the 60. The test is
env-gated (`LUMEN_RECAP_ACTION_CORPUS`, `LUMEN_RECAP_ACTION_EXPECT_HITS`) and skips when unset,
so no meeting content enters the repository.

**Not verified:** the end-to-end behaviour through a live gateway — whether the model actually
complies with the repair instruction, and therefore how often the degrade path is taken rather
than the repair succeeding. That needs a live round-trip and cannot be estimated offline.

---

## 2. LUM-0172 — the content gate has no evidence predicate

**Ticket:** `docs/project/tickets/desktop-quality/LUM-0172-recap-content-gate-has-no-evidence-predicate.md`
**Issue:** #229 **Status:** In Progress

### The missing predicate, confirmed by reading

`recap_has_supported_content:264-273` tested only for a non-blank section body, a non-blank
action item, or a non-blank timestamp label. **No predicate on evidence or anchors of any kind.**
Four non-empty sections of prose satisfy the first clause, so a recap a reader cannot verify
against anything persists as a normal, undegraded recap. The brief was right to rest the ticket
here rather than on the anecdote.

### Two corrections to the brief

**(a) The population is 1, not 5, and the shape is different.**

| shape | count |
|---|---|
| zero user-visible anchoring (no inline citation anywhere, no key timestamp) | **0/179** [0.0, 2.1] |
| zero anchoring of any kind, visible or structural | **0/179** |
| zero structural evidence (no `anchor_time_s` **and** no `transcript_context` on any section) | **1/179** |
| every section's `transcript_context` NULL | 5/179 |

The five lost `transcript_context` only; four of them kept every anchor.

**(b) The NULL columns are not rendered.** `summary_section.transcript_context` and
`anchor_time_s` are normalised onto the frontend section object at
`SessionRecapTab.tsx:121-127` and **nothing downstream reads them** — `grep -rn '\.transcriptContext'
apps/desktop/src` returns that single assignment. User-facing traceability comes from the inline
`[MM:SS]` citations (rendered as clickable badges via `lib/tiptap/summaryCitationBadges`) and
from `key_timestamps`. The one affected recap kept 6 key timestamps and inline citations in 4 of
5 sections, so its user-visible traceability was intact.

**Honest statement:** the guard that would catch a fully unanchored recap does not exist and has
not yet been needed. A latent hole at **0/179 [0.0, 2.1]**, not an active bleed. Severity P2 on
that basis. This is the kind of claim this project has retracted before by reading a mechanism
out of an aggregate — the count of NULL columns is not the count of broken recaps.

### Adjacent defect confirmed: dead anchor validation

`validate_builtin_recap_output:957-975` can never fire. `normalize_anchor_time_s:768-807` drops
non-finite and negative anchors to `None` and **clamps** out-of-range ones; reversed pairs are
swapped at parse time. Every surviving `Some` is in range by construction. The error string
*"has an invalid or out-of-range evidence anchor"* is unreachable, and
`RecapValidationClass::Timestamp` is reachable only via `key_timestamps`. Confirmed by reading;
first recorded as W21 F10. Kept as a backstop with a comment saying plainly that it is inert, so
it cannot be cited as evidence that anchors are validated.

### Decision — reject, not degrade

Opposite call to LUM-0171, deliberately. Here the population rate is **0/179**, so a rejection
cannot regress the corpus and buys the stronger guarantee. There the rate is 10.6 % and rejection
would have destroyed real work. The rate decides the branch, not a general preference.

Structural-evidence loss gets a `log::warn!`, not a banner: the user cannot see the columns that
were lost, and a warning about invisible data on a recap that reads and jumps correctly would be
crying wolf.

### Code

- `assemblyai_gateway_recap.rs` — split `recap_has_supported_content` into
  `recap_has_readable_content` **and** the new `recap_has_evidence_anchor`; enforcement now
  rejects unanchored prose with its own message; `log::warn!` on total structural-evidence loss;
  honest comment on the dead anchor branch.

### Evidence tier reached: **1 (owner's real meeting data)**

`cargo test assemblyai_gateway_recap` → `test result: ok. 28 passed; 0 failed`.

`corpus_replay_of_the_evidence_predicate_rejects_no_real_recap` replays **all 179 real recaps**,
reconstructed into the gateway's own response shape from the database, through the new gate and
asserts **zero rejections**. That is the claim the whole design rests on, and it is executed
rather than asserted. Env-gated on `LUMEN_RECAP_CORPUS`; skips when unset.

**Not verified:** that the model ever actually emits a fully unanchored recap. It has not in 179
attempts, so the new predicate's real-world firing rate is unknown and may be zero indefinitely.
That is the honest description of a latent guard.
