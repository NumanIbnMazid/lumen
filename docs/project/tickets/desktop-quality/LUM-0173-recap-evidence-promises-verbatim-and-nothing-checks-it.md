# LUM-0173 — Recap evidence is contracted as "verbatim quotes" and nothing checks it

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P2
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-07-29
**Issue:** #230
**Landed:**
**Related:** `docs/project/handoffs/session7/W26-recap-fabrication.md`,
`docs/project/handoffs/session7/W31-REFUTE-recap.md`,
`docs/project/handoffs/session8/W35-recap-integrity.md`, LUM-0167, LUM-0171, LUM-0172

## Problem

`apps/desktop/src-tauri/prompts/summarize/json_contract.md:23` contracts the recap's evidence
field as:

> `"transcript_evidence": string | null — 1–3 short verbatim quotes supporting the section`

Nothing verifies it. The recap validator's only inputs are `&GatewayRecapOut`,
`&[RecapSectionContract]`, `Option<u64>` and `RecapSourceContext` — **none of them carries
transcript text**, so no code path can compare a quote to the source. "Grounded" in this codebase
means only that a bracketed `[MM:SS]` parses and is no later than the meeting's last timestamp.

Measured against the transcript, between **a quarter and two-fifths** of the strings shipped in
that field are not verbatim, depending on the matching convention.

### The rate, with every convention side by side

n = 1,662 quote-claims from 707 sections across the owner's real corpus. Independent
re-implementation this round; W26/W31's published values in the right column.

| convention | definition | W35 rate | W26/W31 |
|---|---|---|---|
| **A1** | ellipsis-split, fragments < 3 tokens dropped | **23.4 % [21.4, 25.5]** | 24.1 % |
| **A2** | ellipsis-split, all fragments tested | **23.6 % [21.7, 25.7]** | 23.9 % |
| **A3** | no ellipsis split, whole quote token-contiguous | **37.9 % [35.6, 40.3]** | 38.3 % |
| **A4** | character-level containment, no split | **37.8 % [35.5, 40.2]** | 36.3 % |

**The number must never be quoted without its convention.** The same corpus yields 23.4 % or
37.9 % depending on one decision: whether `…` is honoured as an elision marker. State it as
"between a quarter and two-fifths, depending on whether `…` is read as elision".

### Why the obvious fix is not cheap — confirmed

A parse-time substring check against the transcript **is** convention A4. On the corpus it would
reject **37.8 % [35.5, 40.2]** of the quotes the product ships today. Broken down by elision:

| | rejected by a strict substring check |
|---|---|
| quotes containing an elision marker (317 of 1,662 = 19.1 %) | **298/317 = 94.0 % [90.8, 96.1]** |
| quotes with no elision marker | 331/1,345 = 24.6 % [22.4, 27.0] |

The brief's phrasing "including *every* legitimate elision" is **corrected to 94.0 %**: about 6 %
of ellipses elide nothing — decorative markers whose surrounding text still matches once the
marker is stripped. The substance stands. Enforcement is not a cheap check; it requires deciding
elision policy first, and shipping it unchanged would delete a fifth of the evidence in the
product.

### Why a `coverage < 0.2` gate must not be built

Two independent reasons, both measured:

1. W31: **50.7 %** of deliberate paraphrases of genuine quotes score as "supported" under
   `coverage ≥ 0.2`. The gate is half-blind to the dominant failure mode it claims to catch.
2. `coverage` is not a stable quantity. Its `MIN_TOK` parameter — the minimum matched run that
   earns credit — was never justified and is hard-coded to 3:

| MIN_TOK | `coverage < 0.8` | `coverage < 0.2` |
|---|---|---|
| 2 | 7.6 % [6.5, 9.0] | **1.5 % [1.0, 2.2]** |
| **3 (published)** | 14.1 % [12.5, 15.9] | **5.6 % [4.6, 6.8]** |
| 4 | 25.5 % [23.4, 27.6] | **14.3 % [12.7, 16.0]** |
| 5 | 36.7 % [34.4, 39.0] | **25.0 % [22.9, 27.1]** |

A 17× swing on one undocumented free parameter, entirely outside the published Wilson interval.
Any quality gate built on this would report whatever its author chose for `MIN_TOK`.

### The promise is contradicted inside its own prompt

`prompts/summarize/system_role.md:50` already says:

> `transcript_evidence` contains only 1–3 short **supporting excerpts**, never a transcript dump
> or hidden reasoning.

So the same system prompt asks for "supporting excerpts" in one block and "verbatim quotes" in
another. The rename is not a weakening — it removes a self-contradiction and makes
`json_contract.md` agree with the block that is already honest.

### The field reaches no user

`summary_section.transcript_context` is persisted and synced, but it is **not rendered**
(`SessionRecapTab.tsx:121-127` normalises it and nothing downstream reads it) and **not exported**
(no reference in `export.rs`). No "verbatim" claim exists anywhere in the dashboard or landing
copy. The over-strong promise is therefore made only to the model — which is precisely why it
survived: there was no user-visible surface to falsify it.

### A 1,157-line verbatim checker exists and is wired to nothing

`apps/desktop/src-tauri/src/recap_outcome_ledger.rs` implements exactly this check —
`validate_candidate:274-281` rejects a candidate whose quote is not contained in its own source
span, error text *"evidence quote is not verbatim in its source span"*. Its only reference in the
entire tree is `mod recap_outcome_ledger;` at `main.rs:24`. Nothing constructs a
`RecapOutcomeLedger`, and no recap path calls it. The codebase already paid for the capability
and never connected it.

## Goals

- The contract states what the product actually delivers and verifies.
- The claim becomes decidable, so any future enforcement has a stated convention rather than one
  chosen after seeing the results.
- No quality gate is built on a metric that passes half of all paraphrases.

## Non-goals

- Enforcing verbatim quoting at parse time. Rejected on measurement: 37.8 % rejection, 94 % of
  elided quotes.
- Rendering the evidence field. Separate product decision (see LUM-0172).
- Wiring up `recap_outcome_ledger`. Recorded here; its own decision.

## User stories

- As a maintainer, I want the recap contract to promise only what is checked, so that a future
  reader cannot cite "verbatim" as a guarantee the code never provided.

## Scope

### In scope

- Rename the field's description from "verbatim quotes" to "supporting excerpts" in
  `json_contract.md:23`, matching `system_role.md:50`.
- State the elision convention explicitly in the contract, so the claim is decidable.
- Record in-repo that the field is unverified.

### Out of scope

- Any `coverage`-based quality gate.
- Changing what the model is asked to *do* — it is still asked to quote the transcript.

## Implementation plan

- `apps/desktop/src-tauri/prompts/summarize/json_contract.md:23` — reword to "supporting
  excerpts", add the elision convention, and state that excerpts are not verified against the
  transcript.

## Data model / migrations

None.

## Decision — rename and make decidable, do not enforce

Enforcement was measured and rejected. The rename is the honest fix, and it is cheaper than the
brief assumed: one line, and the target wording already exists in the same prompt.

Adding the elision convention goes slightly beyond a rename and is justified: the entire
23.4 %-vs-37.9 % gap is elision handling. Naming the convention in the contract converts an
undecidable promise into a decidable one and removes the temptation to pick a favourable
convention later — the exact failure that sank a ceiling table in this project before.

## Acceptance criteria

- [ ] `json_contract.md` no longer promises "verbatim" anywhere.
- [ ] `json_contract.md` and `system_role.md` describe the field consistently.
- [ ] The contract states the elision convention.
- [ ] The contract states that excerpts are not verified against the transcript.
- [ ] No `coverage`-based gate is introduced.
- [ ] Any rate quoted in this repo for this field carries its convention.

## Verification

- [ ] `cargo test` — read the `test result:` line, not the exit code.
- [ ] A test pins the contract wording so the promise cannot silently regrow.

## Risks / edge cases

- **Behavioural drift.** Asking for "supporting excerpts" rather than "verbatim quotes" could
  make the model paraphrase more freely. **This cannot be measured offline** — it needs live
  generation across models. Mitigation: the contract still explicitly asks for text quoted from
  the transcript; only the unverifiable adjective is dropped. The risk is stated, not resolved.
- **Perceived weakening.** A reader may see this as lowering the bar. It is not: the bar was
  never enforced, and 23–38 % of output already failed it.

## Notes / updates

- 2026-07-29 — Filed from W35. Brief's two relayed claims tested: the 36 % substring-rejection
  cost is **confirmed** (37.8 % [35.5, 40.2] independently); "every legitimate elision" is
  **corrected to 94.0 % [90.8, 96.1]**. Full convention table published above per the standing
  requirement that this figure never travel without its convention.
