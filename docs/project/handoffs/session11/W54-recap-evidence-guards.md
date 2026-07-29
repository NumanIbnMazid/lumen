# W54 — Recap evidence guards (LUM-0173 / LUM-0172 / LUM-0167 + new classification defect)

Status: IN PROGRESS (written incrementally; assume the session may be killed mid-round).

Isolation: all editing and all `cargo` runs happen in the APFS clone at
`$SCRATCH/clone`. `~/.lumen` is never written. Baseline recorded at session start:
`lumen.db` mode 0600, size 66985984, mtime Jul 29 18:45:43; `~/.lumen/tmp` = 128 files.

---

## Phase 1 — independent verification of the four claims (before any edit)

All four were verified against the code rather than accepted from the brief. Result: **all
four are real**, and the two path corrections in the brief are confirmed correct.

### Defect 1 — LUM-0173 pin test does not cover the manifest (CONFIRMED)

The brief's corrected path is right. The manifest is at
`apps/desktop/meeting-intelligence/recap_builtin_manifest.json`, embedded by
`db/summary_custom_template.rs:79` and `ipc/recap_summary.rs:49` via `include_str!` with
`concat!(env!("CARGO_MANIFEST_DIR"), "/../meeting-intelligence/recap_builtin_manifest.json")`.
There is no manifest under `src-tauri/prompts/`.

**The load-bearing question the brief asked me to establish — do both really reach the same
prompt — is YES, and here is the chain:**

`assemblyai_gateway_recap.rs:461` `let contract = format_builtin_template_contract(settings, recap_template_id);`
→ `:483-486` pushes `contract_text` onto `user_guidance_block`
→ `:495-503` builds `let sys = vec![system_role_block(), json_schema_instructions(), detail_block(),
language_instruction(), format!("... Emphasis:\n{user_guidance_block}")].join("\n\n")`

So `json_schema_instructions()` (which the pin test asserts is verbatim-free) and the manifest
section titles (one of which *is* literally "Verbatim evidence") are concatenated into the **same
single system-prompt string**. The guard is asserting on one summand of a sum.

Manifest occurrences of the promise (found by scanning every template, not just the cited line):

| template | idx | required | title | details |
|---|---|---|---|---|
| `user_research` | 3 | **true** | **"Verbatim evidence"** | "Short attributed excerpts with citations." |
| `customer_discovery` | 3 | **true** | "Customer evidence" | "Short attributed excerpts and counterexamples." |

Note the second row: `customer_discovery` carries the same unenforceable *promise* ("short
attributed excerpts") without using the word "verbatim". A test that greps only for the token
"verbatim" would pass that row even after the fix. This matters for how the guard is written.

### Defect 2 — LUM-0172 misclassified, wrong paid repair instruction (CONFIRMED, NEW P1)

`recap_validation_class()` at `assemblyai_gateway_recap.rs:782` is an ordered if/else chain.
Branch 6 (`:797`) is `error.contains("no supported content")`.

- LUM-0132 error (`:1528`): `"Recap invalid response: no supported content was produced for a
  substantive transcript."` → correctly `NoSupportedContent`.
- LUM-0172 error (`:1536`): `"Recap invalid response: no supported content anchor was produced —
  no citation, key timestamp, section anchor or quote ties this recap to the recording."`

The LUM-0172 string contains the substring `no supported content` (as the prefix of "no supported
content **anchor**"), and contains none of the five earlier branch substrings — I checked each
one. So it falls into `NoSupportedContent` and the single **paid** repair retry is sent:

> "The transcript contains substantive speech, so the recap must not be entirely empty. Populate
> every section the transcript can support…"

That instruction is wrong for LUM-0172: the failing recap is *not* empty — it is full of prose
with nothing tying it to the recording. The model is told to add content when it needs to add
evidence.

### Defect 3 — LUM-0172's predicate is trivially satisfiable (CONFIRMED)

`recap_has_evidence_anchor()` at `:299`. It returns true if **any** of:
- any section has `anchor_time_s.is_some()` or `end_time_s.is_some()`, or non-blank
  `transcript_context`; or
- any section `content` satisfies `mentions_timestamp`; or
- any `key_timestamps` entry has a non-blank **label** (the time is not examined at all); or
- any action item satisfies `mentions_timestamp`.

`mentions_timestamp` (`:300-320`) is a character scan that returns true on the first `[` … digit …
`]`. So the bare footnote marker `[1]` satisfies it. Nothing in the predicate compares any value
against the transcript.

### Defect 4 — LUM-0167 unfixed (CONFIRMED)

`:1559-1561`:

```rust
if let Some(contract) = contract {
    validate_builtin_recap_output(&out, contract, source_max_s)?;
}
```

When `contract` is `None` there is no structural validation at all.

---

## Phase 2 — three findings the brief did not contain

### 2a. The verbatim promise has THREE prompt carriers, not one

The pin test guards carrier 1 only. All three are static, compile-time content:

| # | carrier | reaches prompt via | state |
|---|---|---|---|
| 1 | `prompts/summarize/json_contract.md` | `json_schema_instructions()` | **clean** (LUM-0173 fixed it) — and the only one the pin test checks |
| 2 | manifest `user_research[3].title` = `"Verbatim evidence"` | `format_builtin_template_contract()` → `user_guidance_block` → `sys` | **BROKEN** |
| 3 | `prompts/recap_template_catalog_seed.json` `user_research.sessionContext` (`"…counterexamples, and verbatim evidence; never generalize…"`) | seeded into each user's template row `instructions` by `db/summary_custom_template.rs:108`, then `custom_guidance()` → `sys` for `custom:` ids | **BROKEN** |

Carrier 3 was not in the brief. `default_recap_template_seed_rows()` runs
`build_instructions_from_custom_template` over the seed at seed time and stores the result in
the `instructions` column, so the phrase is baked into per-user DB rows.

There is a **fourth, user-visible** copy in `apps/desktop/src/lib/summaryTemplateCatalog.ts:957`
(`title: 'Verbatim evidence'`). I checked for a manifest↔catalog parity test: there is none. The
shared fixture `apps/desktop/fixtures/recap-template-contract-fixtures.json` pins the *formatting
function* (`buildInstructions` vs `build_instructions_from_custom_template`), not the catalog
contents — it contains zero occurrences of the string. So the two lists can drift silently, and
renaming only the Rust side would create exactly that drift.

### 2b. A verbatim verifier already exists in the codebase — and is unwired

`recap_outcome_ledger.rs` takes `transcript: &[TranscriptLineJson]` and enforces
`"recap outcome candidate {id:?} evidence quote is not verbatim in its source span"` (:278) by
normalising and substring-matching the quote against the text of its own time span.

`grep` for external callers returns exactly one line — `main.rs:24: mod recap_outcome_ledger;`.
Every call to `parse_and_validate_recap_outcome_ledger` is from its own `#[cfg(test)]` module.

This qualifies the LUM-0173 comment at `assemblyai_gateway_recap.rs:1429` ("No validator input
carries transcript text"). That is true **of the recap parse path**, which is what the comment
scopes itself to — but it is not true of the codebase. The capability is built and unused. This
is the "designed but never wired" shape, and it is the only thing that could close the residual
gap in defect 3 (see below). Reporting, not fixing: wiring it is a much larger change than W54.

### 2c. Defects 3 and 4 interlock — and the clamp launders bad anchors

`normalize_anchor_time_s` (:1029) runs during section mapping at :1454, i.e. **before**
`recap_has_evidence_anchor` at :1536. A section `start_time_s` of `999999.0` is *clamped to
`source_max_s`* and then satisfies the anchor predicate as a normal `Some`. So the normaliser
converts an out-of-range invention into a valid-looking anchor before the guard ever sees it.
(Negative values are dropped to `None` instead, which is why `atk_2` has to use `key_timestamps`
to get through.) The in-file comment at :1223 already says the anchor backstop inside
`validate_builtin_recap_output` is unreachable for this reason; the same reasoning had not been
applied to the LUM-0172 predicate.

---

## Phase 3 — measurement on real data (tier: labelled corpus of the owner's real recaps)

Source: `recap-corpus.json`, **179 real recaps** from the owner's own meetings (the same corpus
the code comment at :1544 cites as "observed once in 179 real recaps"). Harness:
`$SCRATCH/w54_measure.py`, a faithful Python port of `parse_timestamp_s`,
`valid_recap_citation`, `unit_ends_with_recap_citation`, `mentions_timestamp`,
`safe_empty_evidence_statement` and the markdown-unit splitter.

Negative controls: the five fabricated recaps `atk_0..atk_4.json` (bare `[1]` footnote,
`time_s: 999999.0`, `time_s: -3600.0`, `[Q3 2026]`, in-range anchor with invented prose).

`source_max_s` per real recap is the **most permissive** value available (the largest time the
recap itself mentions). That biases every range test *toward passing*, so a real recap failing
under it is a genuine well-formedness failure and never a duration artifact — the correct
direction for a false-rejection test.

### Result

| predicate | real recaps accepted | fabricated accepted |
|---|---|---|
| current `recap_has_evidence_anchor` | 179/179 | **5/5** |
| tightened, bare anchor still sufficient | 179/179 | 1/5 (`atk_4` survives) |
| **tightened, bare anchor NOT sufficient** | **179/179** | **0/5** |

The chosen predicate rejects all five fabricated recaps and rejects **zero** of the owner's 179
real recaps. A bare `start_time_s` number is not accepted as evidence: the recap must contain
something that points *into* the transcript — a well-formed, in-range `[MM:SS]` / `[HH:MM:SS]`
citation (reusing the file's existing `valid_recap_citation`, not a second notion of validity),
or a labelled, in-range `key_timestamps` entry.

### Contract-independent checks, measured (defect 4)

Two of the rules inside `validate_builtin_recap_output` never read `contract` at all — the
action-item citation rule (:1244) and the key-timestamp range rule (:1254). If hoisted out of the
`if let Some(contract)` branch:

- key-timestamp range rule: **0/179** real recaps rejected.
- action-item citation rule: 8/179 rejected — but **6 of those 8 also fail the section
  `all-factual-claims` evidence policy**, so they would already be rejected today by any
  contract-bearing builtin template. True incremental cost is **2/179 (1.1 %)**, and one of those
  two is a genuine contract violation (`… (51:10-51:18).` — parentheses instead of the mandated
  square brackets), not a missing citation.

### What this corpus does NOT support — stated explicitly

**80 of 179 (44.7 %) of these real recaps fail today's section `all-factual-claims` evidence
policy.** The corpus is therefore largely *historical* and is not a clean sample of what the
current validator accepts. It is sound evidence for the false-rejection floor test above (a
human-accepted real recap contains at least one well-formed citation — 179/179), and it is
**not** sound evidence for extrapolating repair-success rates or steady-state rejection rates.
The repair success rate remains not measurable offline, exactly as the comment at :852 states.

---

## Phase 4 — two corrections to the brief

**The brief said "Every LUM-0172 test asserts only that parse is `Err` — none asserts the
classification." That is wrong.** `assemblyai_gateway_recap.rs`, test
`prose_with_no_anchor_of_any_kind_is_rejected_on_a_substantive_transcript`, asserted:

```rust
assert_eq!(recap_validation_class(&error), RecapValidationClass::NoSupportedContent);
```

The classification *was* asserted — and the asserted value was the buggy one. This is worse than
no assertion: the test actively pinned the misclassification, so any future correction would have
looked like a regression. I changed that assertion rather than adding a parallel test.

**The brief's isolation instruction named a shared clone that is not safe.** The path
`$SCRATCH/clone` is contended: at 23:33, mid-session, its
`assemblyai_gateway_recap.rs` was replaced with an older 67 749-byte revision (the current file is
103 108 bytes) and the directory mtime moved. My first parity check passed because it ran before
that. I abandoned that directory and worked in `$SCRATCH/w54-clone`, a fresh copy with parity
re-verified against the live worktree. **Anything another agent built in the shared clone this
session should be re-verified.**

---

## Phase 5 — the gate baseline is not deterministic

The stated gate is `test result: ok. 947 passed; 0 failed; 14 ignored`. My first full run in the
verified clone produced **946 passed; 1 failed**:

```
crypto::plaintext_exposure_tests::decrypted_output_is_never_world_readable
assertion `left == right` failed: decrypted meeting audio was observable at []
  left: []   right: [384]
```

`[]` means the `ModeObserver` polling thread never sampled the file — the 300 KB decrypt finished
before its first poll. Re-run in isolation it passes **5/5**. It is a load-sensitive flake, not a
regression, and 946 + 1 = the stated 947. Its sibling test guards the same hazard explicitly
(`assert!(!fixed_modes.is_empty(), "observer never saw the file; the experiment did not run")`);
this one folds "observer saw nothing" into the equality assert, so the flake reports as a
security failure. Not mine to fix (`crypto/mod.rs`) — reporting.

---

## Phase 6 — what shipped

Five files, all inside my ownership except one noted below.

| file | change |
|---|---|
| `apps/desktop/meeting-intelligence/recap_builtin_manifest.json` | `user_research[3].title`: `"Verbatim evidence"` → `"Participant evidence"` (one line) |
| `apps/desktop/src-tauri/prompts/recap_template_catalog_seed.json` | `user_research.sessionContext`: `verbatim evidence` → `attributed evidence` (one line) |
| `apps/desktop/src/lib/summaryTemplateCatalog.ts` | same title rename (one line) — **outside my listed ownership**, see below |
| `apps/desktop/src-tauri/src/assemblyai_gateway_recap.rs` | defects 2, 3, 4 + 4 tests |
| `apps/desktop/src-tauri/src/db/summary_custom_template.rs` | the comprehensive prompt guard + its self-coverage test |

`summaryTemplateCatalog.ts` is not on my ownership list and not on any other agent's. I changed it
because the Rust manifest and the TS catalog carry the *same* section-title list with **no parity
test between them**, so renaming only the Rust side would introduce silent drift in a
byte-for-byte-compared field. The TS titles are covered by no test at all — the shared fixture
pins only `buildInstructions`/`sanitizeRecapTemplateId`. I verified the change by exact diff; I
could **not** execute the TS suite against it, because pnpm's workspace symlinks do not resolve
from a copied tree. **Flagging for a second pair of eyes.**

### Naming

`"Participant evidence"` parallels the existing `customer_discovery` section `"Customer
evidence"`, keeps the `Evidence` group and the honest `details` ("Short attributed excerpts with
citations"), and drops the one claim nothing can check.

---

## Phase 7 — verification, and the tier reached for each defect

Gates, all in `$SCRATCH/w54-clone` with a private `CARGO_TARGET_DIR`:

| gate | baseline | after |
|---|---|---|
| `cargo test --bin lumen` | 947 / 0 failed / 14 ignored | **953 passed / 0 failed / 14 ignored** (+6 new tests, none broken) |
| `recap` group | 64 | **69** |
| `assemblyai_gateway_recap` group | 32 | **36** |
| `cargo fmt --check` | clean | **clean** |
| dead-code SET (`cargo check`, non-test) | 4 known | **exactly the same 4** — `build_system_prompt`, `complete_chat_raw`, `flush_live_transcript_buffer`, variant `Session` |

The new `NoEvidenceAnchor` variant is constructed by the classifier, so it does not add a
never-constructed variant.

### Negative controls — every one is valid

Each reverts exactly one fix and re-runs only that fix's guard. Script: `$SCRATCH/w54_negctl.py`.

| control | test | result without the fix |
|---|---|---|
| restore manifest title `"Verbatim evidence"` | `no_recap_prompt_source_promises_verbatim_reproduction` | **FAILED** |
| restore seed `verbatim evidence` | same | **FAILED** |
| remove the specific LUM-0172 classifier arm | `the_paid_repair_tells_lum_0172_to_cite_and_lum_0132_to_populate` | **FAILED** |
| restore the loose anchor predicate | `the_five_fabricated_recaps_are_all_rejected` | **FAILED** |
| move the source-bound rules back inside `if let Some(contract)` | `source_bound_rules_apply_when_there_is_no_contract` | **FAILED** |

One caveat on the harness: `shutil.copy2` restores the snapshot's original mtime, which is older
than the build artefacts, so cargo skipped the rebuild and the post-restore re-run showed a
spurious red. After `touch` + rebuild the suite is **953 / 0**. Recording it because it is the
same class of error the controls exist to catch — a result produced by the tooling rather than
the code.

### Evidence tier reached, per defect — stated plainly

| defect | tier reached | honest limit |
|---|---|---|
| **1 — LUM-0173 guard coverage** | **unit only** | The guard proves the promise is absent from every static prompt source and that it really reads the manifest and the seed. It cannot prove the *assembled runtime* prompt is clean, because assembly happens inside a function that makes a network call. Nothing here was measured against a real recap. |
| **2 — misclassified paid repair** | **unit only** | Classification and instruction selection are pinned both ways. Whether the corrected instruction actually *repairs* a real LUM-0172 failure is **not measurable offline** — it needs a live gateway call, exactly as the comment at `:852` already says. I did not measure repair success and no number here should be read as if I had. |
| **3 — weak evidence predicate** | **labelled corpus (179 real recaps) + 5 negative controls** | Strongest result of the round: 0 false rejections on real data, 5/5 fabrications rejected. Limit: a well-formed in-range citation attached to invented prose is still accepted, and **no offline predicate on this path can do better** — the validator receives no transcript text. |
| **4 — LUM-0167 contract-absent** | **labelled corpus, partial** | The key-timestamp rule costs 0/179. The action-item rule costs 8/179 gross, 2/179 (1.1 %) incremental. But 80/179 of that corpus already fails today's section policy, so it is largely historical and does **not** support a steady-state estimate. |

**None of the four reached the real-user-data tier.** The recap path was not exercised end to end
against a live meeting in this round — no recap was generated, because that needs a paid gateway
call and the owner's live app, which isolation forbids. Unit-green is explicitly not the bar for
this path, and for defects 1 and 2 unit-green is all I have.

---

## Phase 8 — what I did NOT do, and what should happen next

1. **`recap_outcome_ledger` is implemented and unwired.** It is the only code in the repo that can
   compare a quote to its source span. Wiring it is the only path to catching the `atk_4` class
   (well-formed citation, invented prose). Needs its own ticket; it is a design change, not a patch.
2. **`crypto::plaintext_exposure_tests::decrypted_output_is_never_world_readable` is flaky under
   load** and should get the same `!modes.is_empty()` pre-assert its sibling has, so a scheduling
   miss stops reporting as a plaintext-exposure failure. Not my file.
3. **`json_contract.md` contradicts itself on action-item citations** — "omit when the action is
   implied across multiple moments" versus "confirm its final characters are a valid citation".
   The validator implements the strict reading. One of the two sentences should go; I did not
   touch it because it is settled LUM-0173 territory and changing it changes model behaviour on
   every template.
4. **No manifest ↔ TS catalog parity test exists.** Two hand-maintained copies of a
   byte-for-byte-compared field. Worth a ticket.
5. **Copy-back was NOT performed** — see the report. Everything is staged and verified in
   `$SCRATCH/w54-clone`.
