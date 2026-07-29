# LUM-0172 — The recap content gate has no evidence predicate, so an unanchored recap can persist silently

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P2
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-07-29
**Issue:** #229
**Landed:**
**Related:** `docs/project/handoffs/session7/W26-recap-fabrication.md`,
`docs/project/handoffs/session7/W31-REFUTE-recap.md`,
`docs/project/handoffs/session8/W35-recap-integrity.md`, LUM-0129, LUM-0132, LUM-0171

## Problem

`recap_has_supported_content`
(`apps/desktop/src-tauri/src/assemblyai_gateway_recap.rs:264-273`) is the only gate standing
between a model's output and persistence for the "is this recap worth keeping" question. It reads:

```rust
fn recap_has_supported_content(out: &GatewayRecapOut) -> bool {
    out.sections.iter().any(|section| !section.content.trim().is_empty())
        || out.action_items.iter().any(|item| !item.trim().is_empty())
        || out.key_timestamps.iter().any(|(label, _)| !label.trim().is_empty())
}
```

**It has no predicate on evidence or anchors at all.** Four non-empty sections of prose satisfy
the first clause. A recap carrying confident prose and *nothing* a reader could verify — no
inline `[MM:SS]` citation, no key timestamp, no section anchor, no quote — passes this gate and
is written to the database as a normal, undegraded recap.

That is the durable finding, and it is a code fact rather than an inference from a count.

### What the population actually shows — and where this ticket's brief was wrong

Measured across the owner's complete corpus (179 summaries with content):

| shape | count | rate |
|---|---|---|
| zero user-visible anchoring (no inline citation anywhere, no key timestamp) | **0** | 0/179 = 0.0 % [0.0, 2.1] |
| zero anchoring of any kind, visible or structural | **0** | 0/179 |
| zero structural evidence (no `anchor_time_s` **and** no `transcript_context` on any section) | **1** | 1/179 = 0.6 % |
| every section's `transcript_context` NULL | 5 | 5/179 = 2.8 % |

**This ticket was briefed as "five summaries affected" with "every evidence anchor NULL". That
overstates it in two ways and must not be repeated:**

1. The five summaries lost `transcript_context` only; four of the five kept **every** anchor.
   Exactly **one** summary has both NULL across every section.
2. `summary_section.transcript_context` and `summary_section.anchor_time_s` are **parsed into the
   frontend model and never rendered**. `SessionRecapTab.tsx:121-127` normalises them onto the
   section object and nothing downstream reads them
   (`grep -rn '\.transcriptContext' apps/desktop/src` returns that single assignment). The
   user-facing traceability affordances are the inline `[MM:SS]` citations — turned into
   clickable badges by `lib/tiptap/summaryCitationBadges` — and `key_timestamps`. The one
   affected recap retained 6 key timestamps and inline citations in 4 of its 5 sections, so its
   user-visible traceability was intact.

The honest statement is therefore: **the guard that would catch a fully unanchored recap does not
exist, and it has not yet been needed.** A latent hole at 0/179 [0.0, 2.1], not an active bleed.
Severity is P2 on that basis, not P1. Nothing prevents the failure — the model simply has not
produced it yet, and a prompt change, model change or new template could produce it tomorrow.

### Adjacent confirmed defect: the section-anchor validation branch is unreachable

`validate_builtin_recap_output:957-975` rejects a section whose anchor is non-finite, negative,
beyond the source, or reversed. It can never fire. `normalize_anchor_time_s:768-807` runs first
and already drops non-finite and negative values to `None` and **clamps** anything beyond
`source_max_s`; the reversed case is swapped at `:1178-1186`. Every surviving `Some` value is
finite, non-negative and in range by construction, so `anchor_valid` is always true. The error
string *"section {:?} has an invalid or out-of-range evidence anchor"* is dead code, and
`RecapValidationClass::Timestamp` is reachable only through `key_timestamps`. Confirmed by
reading this round; first recorded as W21 F10.

## Goals

- A recap that a reader cannot trace to anything in the recording does not persist silently.
- The gate's name matches what it checks.
- The rare structural-evidence loss is visible in diagnostics instead of being invisible.

## Non-goals

- Rendering `transcript_context` or `anchor_time_s` in the UI. They are persisted and synced but
  unrendered; deciding whether to surface them is a product question, not an integrity fix.
- Enforcing that quotes are verbatim. That is LUM-0173.
- Raising a user-facing banner for structural-evidence loss. The user cannot see the fields that
  were lost, so a banner would misinform about a recap that reads and jumps correctly.

## User stories

- As a meeting owner, I want any recap I keep to be traceable to the recording, so that I am
  never handed confident prose with nothing behind it.

## Scope

### In scope

- Add the missing evidence predicate to the content gate.
- Log the structural-evidence-loss case so 1-in-179 events stop being invisible.
- Remove or make reachable the dead section-anchor validation branch.

### Out of scope

- Changing `normalize_anchor_time_s`'s clamping behaviour. Clamping is the intended repair
  (LUM-0132 era) and a registered test asserts it.

## Implementation plan

- `apps/desktop/src-tauri/src/assemblyai_gateway_recap.rs:264-273` — extend the gate to require
  content **and** at least one anchor of any kind: a section `transcript_context`, a section
  `anchor_time_s`/`end_time_s`, a non-empty `key_timestamps` label, or an inline `[MM:SS]`-shaped
  citation in any section body or action item.
- Same file — `log::warn!` when a recap persists with zero structural evidence.
- Same file — drop the unreachable anchor branch, or document why it is retained.

## Data model / migrations

None.

## Decision — reject, not degrade

The brief offered "either not persist, or carry a visible degradation signal the UI renders".
**Reject is the right branch here**, and it is safe precisely because the population rate is
0/179: adding a rejection that fires on nothing observed cannot regress the corpus, and the
existing bounded-repair path gives the model one chance before the user sees an error.

The contrast with LUM-0171 is deliberate and worth stating: there the failure rate is 10.6 % of
recaps and rejection would have destroyed real work, so that guard degrades. Here the rate is
zero, so rejection costs nothing and gives the stronger guarantee.

Structural-evidence loss gets a log line rather than a banner, because the affected columns are
never rendered — a warning about invisible data on a recap that reads correctly would be crying
wolf.

## Acceptance criteria

- [ ] A recap with non-empty prose and zero anchors of any kind is rejected on a substantive
      transcript.
- [ ] The LUM-0129 thin-source path is unaffected: a near-silent recording may still yield an
      honest empty recap.
- [ ] A recap with prose and only an inline `[MM:SS]` citation passes.
- [ ] A recap with prose and only a key timestamp passes.
- [ ] A recap with prose and only a section anchor or quote passes.
- [ ] Replaying all 179 real recaps through the new gate rejects **zero** of them.
- [ ] The structural-evidence-loss case emits a warning.

## Verification

- [ ] `cargo test` — read the `test result:` line, not the exit code.
- [ ] Corpus replay of all 179 real recaps confirming zero regressions.

## Risks / edge cases

- **Over-rejection on legitimately unciteable recaps.** The JSON contract explicitly permits an
  uncited bullet ("A bullet without a citation is correct and expected"). The gate therefore
  requires *one* anchor in the whole recap, not one per bullet. Verified against all 179.
- **Non-Latin recaps.** The anchor scan is on bracketed digits, not words, so it is
  language-independent — unlike the abstention allowlist flagged in LUM-0167.

## Notes / updates

- 2026-07-29 — Filed from W35. Rests on the missing predicate, per brief. Brief's "five summaries
  / every evidence anchor NULL" corrected: 1 summary has the combined shape, the five lost only
  `transcript_context`, and both columns are unrendered. Population rate of the failure the new
  predicate catches is **0/179 [0.0, 2.1]** — a latent hole, not an active bleed.
