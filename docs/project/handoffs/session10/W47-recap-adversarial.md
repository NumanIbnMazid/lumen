# W47 — Adversarial verification of LUM-0171 / 0172 / 0173

**Session:** 10 **Branch:** `feat/lum-0119-speaker-harness` **HEAD:** `cb3637d`
**Date:** 2026-07-29
**Role:** refute, not confirm.

**Isolation.** `~/.lumen/lumen.db` copied with `-wal`/`-shm` to the session scratchpad at 18:51.
Source verified unchanged after copy: `Jul 29 18:45:43`, `66985984`, mode `600`. No writes to
`~/.lumen`. **No Rust source file was touched** — LUM-0179 is live (the owner's `tauri dev`
watcher, PID 62306, rebuilds and relaunches his running app on any `src/` mtime change). Every
attack below was executed through the **already-committed** env-gated corpus harnesses
(`LUMEN_RECAP_CORPUS`, `LUMEN_RECAP_ACTION_CORPUS`), which read arbitrary JSON from a path in an
env var — so the *shipped* guard ran against adversarial input with zero source edits. Build used
an isolated `CARGO_TARGET_DIR` in the scratchpad so it could not contend with the live watcher.

**Evidence tiers:** 1 = owner's real meeting data · 2 = labelled corpus with timing truth ·
3 = native replay · 4 = unit tests.

---

## Verdicts

| ticket | verdict | tier | one line |
|---|---|---|---|
| **LUM-0171** | **HOLDS for what it claims — but the claim is narrower than the problem** | 1 | Detection reproduces exactly (60/410) on the real corpus. It reaches **20 of the 30 real recaps** that carry a diarization token; the other 10 are untouched and unflagged. |
| **LUM-0172** | **HOLDS as a floor, is satisfiable by evidentially empty tokens** | 1 + 3 | Rejects 0/180 real recaps (no regression) and does reject a fully unanchored recap. But five fabricated recaps engineered to satisfy it were all **accepted** by the shipped code. |
| **LUM-0173** | **BROKEN — the rename is incomplete** | 1 | `json_contract.md` is clean, but a **user-visible built-in section is still titled "Verbatim evidence"** and is `required: true`. The strongest verbatim promise in the product survived the fix. |
| **LUM-0167** | **still unfixed, and it is load-bearing for the other three** | 1 | `validate_builtin_recap_output` is still behind `if let Some(contract)`. All five LUM-0172 attacks pass on that path. The owner has **1 real custom-template recap already**. |

**New defects (§4):** D1 (P1) LUM-0172's new error string collides with LUM-0132's in
`recap_validation_class`, so the one paid repair attempt is sent the wrong instruction and the two
conditions the ticket split apart are re-merged in diagnostics. D2 (P2) degrading collapses
distinct owners to one word and leaves a real name in the owner slot on 6/60 real items.
D3 (P2) LUM-0167's own verification instruction makes 9 tests fail.

**Ship call:** LUM-0171 and LUM-0172 are safe to ship — neither regresses the real corpus and both
strictly improve on `cb3637d`. **D1 should be fixed before ship** (it is ~10 lines and it wastes a
paid call on every anchor rejection). LUM-0173 should not be closed: its goal is unmet while
`"Verbatim evidence"` ships as a required, rendered section title.

---

## 1. LUM-0171 — shape guard

### 1a. What holds (tier 1, shipped code vs the owner's real corpus)

The shipped `diarization_token_ranges` was run over all **410 real action items** exported
read-only from the owner's DB:

```
LUMEN_RECAP_ACTION_CORPUS=<410 real items> LUMEN_RECAP_ACTION_EXPECT_HITS=60
  -> test result: ok. 1 passed; 0 failed
```

60/410 reproduces W35 and the ticket exactly, against the shipped implementation rather than a
re-derivation. Degradation is idempotent and leaves no residual token on any of the 60. **The
settled constraint was honoured**: the guard is genuinely shape-based — it never reads
`speaker.label` — so it cannot be fooled into validating an invented-but-well-formed token. That
was the specific failure mode the brief demanded, and it is not present.

### 1b. Evasion probes, run through the shipped guard (tier 3)

15 crafted items, each run individually. `DETECTED` = the shipped guard flagged it.

| probe | verdict |
|---|---|
| `S1 to send the deck.` | DETECTED |
| `S1: send the deck.` | DETECTED |
| `S4/Priya to send the deck.` | DETECTED |
| `**S1** to send the deck.` | DETECTED |
| `` `S1` to send the deck.`` | DETECTED |
| `S1's team to send the deck.` | DETECTED |
| `S01 to send the deck.` | DETECTED |
| `Speaker S1 to send the deck.` | DETECTED |
| `Migrate the export to S3 before Friday.` | **DETECTED — false positive** |
| `s1 to send the deck.` (lowercase) | MISSED |
| `Speaker 1 to send the deck.` | MISSED |
| `SPEAKER_00 to send the deck.` | MISSED |
| `1 to send the deck.` (bare-digit label) | MISSED |
| `S1234 to send the deck.` | MISSED |
| `S-1 to send the deck.` | MISSED |

The `Speaker 1` / `SPEAKER_00` misses are the vendor-drift gap the ticket already states — no new
information. Two are **not** in the ticket:

- **Bare-digit labels are a real family in this corpus, not a hypothetical.** `speaker.label`
  contains 7 bare-digit labels (`1`…`7`) alongside `A`(66) / `S`(50) / `L`(19) / `M`(2). A leaked
  bare-digit owner is undetectable by a `[A-Z]\d{1,3}` shape and, unlike the `S` family, is not
  distinguishable from ordinary prose. This is a genuine *undecidable* gap, and I think the right
  disposition is to say so in the ticket rather than widen the shape.
- One `speaker.label` in the corpus is the literal string `'Jay Swain'`. Nothing depends on it
  here, but any future "label-shaped" reasoning should not assume labels are machine-shaped.

### 1c. The measured gap the ticket scopes out — quantified for the first time (tier 1)

The ticket defers section prose with "Measured separately; not this ticket". W35 published a
*shape census* of section content but never the affected-row count. Running the shipped
`diarization_token_ranges` over every persisted recap surface:

| surface | guarded? | rows hit | summaries |
|---|---|---|---|
| `action_items` | **yes** | 60/410 (14.6 %) | **20**/180 |
| section `content` | no | 38/897 (4.2 %) | 28/180 |
| key-timestamp `label` | no | 7/766 (0.9 %) | 5/180 |
| recap `title` | no | 1/180 (0.6 %) | 1/180 |
| section `title` | no | 0/897 | 0 |

- summaries with a token in `action_items` (reached by the fix): **20/180 = 11.1 %**
- summaries whose only token contamination is **outside** `action_items`: **10/180 = 5.6 %**
- summaries with a token anywhere: **30/180 = 16.7 %**

So the shipped fix reaches **two thirds** of the affected population. The remaining third gets no
degradation, no `fallback_notice`, and no log line. The un-reached content is not cosmetic — it is
commitment-shaped prose in the same voice as the guarded items. Real examples from the owner's
recaps (section `content`, unguarded):

- `- S2 to finish toggle ticket PRs today, test locally, and raise to Hassan/offsho…`
- `- S1: Start building automated regression suite (after rate sheet work); aim to …`
- `- S3 to run the proposed one-word team name (“enrichment”) by David DeSanto. [03…`
- `- S4 (Cormac): aggregate Plan stage shipped items (last ~12 months) and propose …`
- recap **title**: `Sparse Transcript Recap — Fragmentary lines from S1`
- key-timestamp **label**: `Stripe keys needed; S1 to provide access/keys`

**Consequence for the "loud, not silent" design claim.** `fallback_notice` is set only when an
*action item* carried a token. For 10/180 recaps the contamination is on a rendered surface and
the banner never appears — so the banner cannot be read as "this recap is free of token
contamination". That is a weaker guarantee than the ticket's user story implies.

### 1d. …but naive extension to prose is measurably unsafe (tier 1)

I checked the obvious remedy before recommending it, and it fails. `S3` occurs in a storage sense
in the owner's real recaps:

| surface | token occurrences | genuine AWS-`S3` (verified by reading) |
|---|---|---|
| `action_items` | 69 | 0 — the ticket's "zero false positives" claim **stands** |
| section `content` | 97 | **8 (8.2 %)** — e.g. *"uploads PDF to S3, and returns S3 directory link"*, *"### Third-party API + S3 retrieval clarification"* |
| key-ts `label` | 7 | **2 (28.6 %)** — e.g. *"prod restarted; S3 download page mentioned"* |

So extending the same guard to prose would rewrite *"uploads PDF to S3"* into *"uploads PDF to
Unassigned"* — corrupting correct content on a rendered surface. **The ticket's scoping decision
is correct; its published false-positive rate is not transferable to the unguarded surfaces.** The
gap is real and the cheap fix is wrong; this needs a different mechanism (owner-slot position, or
degrade-only-when-the-token-is-the-grammatical-subject), not a wider regex.

Probe P12 above confirms the mechanism directly: the shipped guard already flags
`Migrate the export to S3 before Friday.` It only escapes consequence today because that sentence
happens never to appear in an `action_items` row in this corpus. **`NON_SPEAKER_TOKEN_SHAPES`'s
"cost today: zero" is a property of one owner's action items, not of the guard.**

---

## 2. LUM-0172 — evidence predicate

### 2a. The settled constraint was honoured (tier 1 + reading)

The missing predicate is real and the fix is where the brief said it should be.
`recap_has_supported_content` was split into `recap_has_readable_content`
(`assemblyai_gateway_recap.rs:274`) and the new `recap_has_evidence_anchor` (`:299`), and the new
predicate is enforced at `:1534` — **before** the `if let Some(contract)` branch at `:1560`, so it
is reached on the custom-template path too. It is not gated on n=1: the justification is a
population rate (0/179), and I re-derived that population independently.

### 2b. It does not regress the real corpus, and it does fire (tier 1 + tier 3)

- All **180** real recaps reconstructed into the gateway's own response shape and replayed
  through the shipped predicate: **0 rejections**. `test result: ok`.
- Control payload (four confident sentences, no bracket, no key timestamp, no anchors):
  **rejected** — `the evidence predicate rejected 1 of 1`. The guard is live, not decorative.

### 2c. The predicate is over-determined on real data, so "0/180" is weak evidence (tier 1)

Clause-satisfaction census over the 180 real recaps (a recap may satisfy several):

| clause | satisfied |
|---|---|
| bracketed digit in section `content` | 179/180 (99.4 %) |
| non-blank key-timestamp label | 178/180 (98.9 %) |
| non-empty `transcript_context` | 175/180 (97.2 %) |
| `anchor_time_s` present | 170/180 (94.4 %) |
| `end_time_s` present | 164/180 (91.1 %) |
| bracketed digit in an action item | 103/180 (57.2 %) |

**Leave-one-out: deleting *any single clause* still leaves 180/180 anchored.** Every clause is
redundant on the real population. "Rejects none of the 179" is therefore not evidence that the
predicate is well-calibrated — it is evidence that it never engages. That is the exact shape this
project has retracted before (a mechanism inferred from an aggregate that is trivially true), and
the handoff's own "latent guard, not an active bleed" framing is the honest reading. I am
confirming that framing, not the stronger one.

### 2d. Attack: five fabricated recaps, all ACCEPTED by the shipped code (tier 3)

Each payload contains a **fabricated decision** and an **uncited action item**. Run through
`parse_recap_json_response_with_contract_and_source` with `contract: None`, `source_max_s: None`,
substantive source, `SpeakerTokenPolicy::Degrade` — i.e. the custom-template configuration.

| # | satisfying token | verdict |
|---|---|---|
| A1 | markdown footnote `[1]` — *"The board approved the acquisition of Northwind Systems for $4.2M and authorised the wire transfer on Friday [1]."* | **ACCEPTED** |
| A2 | key-timestamp label with `time_s = 999999.0` (277 h) | **ACCEPTED** |
| A3 | key-timestamp label with `time_s = -3600.0` | **ACCEPTED** |
| A4 | `[Q3 2026]` — a bracketed year, not a citation | **ACCEPTED** |
| A5 | an arbitrary `start_time_s` on a wholly invented section | **ACCEPTED** |

Two properties of the predicate make this work, and both are visible in the code:

1. `mentions_timestamp` (`:300`) is a pure shape scan — *any* `[`…digit…`]` run counts. A footnote
   marker, a year, an issue number all qualify. It never calls `parse_timestamp_s` and never
   compares against `source_max_s`.
2. The key-timestamp clause (`:331-333`) tests **only that the label is non-blank** and discards
   `time_s` entirely. It is byte-identical to the third clause of `recap_has_readable_content`
   (`:279-282`), so on that route the "evidence" predicate adds no constraint over readability.

**A2/A3 are the mangled-timestamp case the brief asked for**: a key timestamp 277 hours into a
37-minute meeting, or at −1 h, satisfying the *evidence* gate and never being range-checked,
because the range check lives in `validate_builtin_recap_output` which the custom path skips.

### 2e. What holds against 2d

On the **built-in** path these five all die — but not because of LUM-0172. Every one of the **80**
sections in `recap_builtin_manifest.json` carries `evidence_policy: "all-factual-claims"`, so
`markdown_units_have_evidence` rejects a `[1]` footnote (`parse_timestamp_s("1")` returns `None`),
and `:1245` rejects the uncited action item. The pre-existing contract validator is doing that
work; LUM-0172 contributes nothing to it. So the honest statement is: **LUM-0172's user-visible
value is confined to the path where the contract validator does not run — and on that path it is
satisfiable by a footnote.**

### 2f. NEW: the corpus replay structurally cannot cover the chunked path (tier 1 for reachability)

`finish_chunked_chat:585-594` calls `finish_chat` **per chunk** with the same `contract`,
`source_max_s` and — critically — the same whole-meeting `source_context`. So every chunk
candidate is put through `recap_has_readable_content` **and now `recap_has_evidence_anchor`** with
`is_substantive() == true`, and a single chunk failing either aborts the entire recap via `?`.

Chunk candidates are a different population from final recaps. Their own prompt says *"Empty
sections are expected"* and *"Do not infer a whole-meeting outcome"* — they are deliberately
weaker documents, therefore strictly more likely to fail an anchoring gate than the finals the
replay measured. **The replay replays 180 persisted final recaps and zero chunk candidates**, so
the "rejects nothing real" claim does not extend to this path at all.

Reachability is not hypothetical: reconstructing `transcript_lines_to_timestamped_transcript`
exactly over the owner's store, **4 of 239 real meetings exceed the 100 000-char chunk threshold**
(157 835 / 110 020 / 102 288 / 101 662 chars) and take the chunked path today.

I could not measure the chunk-candidate rejection rate offline — it requires live gateway
round-trips, because the chunk candidates are never persisted. What would settle it: run one real
recap on `e8bd124e` through the live path and log whether any chunk candidate fails either gate.

---

---

## 3. LUM-0173 — "supporting excerpts" rename: **BROKEN, incomplete** (tier 1)

### 3a. What holds

`json_contract.md:23` now reads *"1–3 short supporting excerpts from the transcript"*, matching
`system_role.md:50`. The elision convention is stated. `recap_prompt.rs:181` pins it, and pins the
**negative** — `assert!(!json.to_lowercase().contains("verbatim"))`. No substring check was left
enforcing an impossible contract: the only verbatim checker in the tree,
`recap_outcome_ledger.rs:278` (*"evidence quote is not verbatim in its source span"*), is still
referenced by exactly one line — `mod recap_outcome_ledger;` at `main.rs:24` — and no recap path
constructs it. The non-goal was honoured.

### 3b. The refutation: the strongest verbatim promise in the product survived

`apps/desktop/meeting-intelligence/recap_builtin_manifest.json:408`

```json
{ "group": "Evidence", "title": "Verbatim evidence", "required": true,
  "max_words": 220, "evidence_policy": "all-factual-claims", "empty_behavior": "empty-string" }
```

This belongs to the **`user_research`** built-in template, which is user-selectable from the
desktop UI (`apps/desktop/src/lib/summaryBuiltinTemplates.ts:17`, label *"User Interview /
Research"*). Two consequences:

1. **It is back in the same system prompt the pin test declares clean.**
   `format_manifest_contract` (`ipc/recap_summary.rs:88-97`) injects `r.title` byte-for-byte into
   the TEMPLATE SECTION CONTRACT block, producing
   `` `title` must be exactly: "Verbatim evidence"; required: true; … `` The pin test only
   inspects `json_schema_instructions()`, which does not contain the template contract. The
   guarded surface and the leaking surface are different functions in the same prompt.
2. **It is user-visible**, unlike `transcript_evidence`. Section titles are rendered directly
   (`SessionRecapTab.tsx:118`, `:1306`). LUM-0173's own reasoning for why the false promise
   survived was *"the over-strong promise is made only to the model — which is precisely why it
   survived: there was no user-visible surface to falsify it."* There is one, and the fix did not
   reach it.

The TS twin carries it too (`summaryTemplateCatalog.ts:957`), plus a second instance at `:618`
(*"Verbatim concerns and impact if available."*).

**Verdict: BROKEN.** Acceptance criterion *"`json_contract.md` no longer promises verbatim
anywhere"* is met literally; the ticket's stated **goal** — *"the contract states what the product
actually delivers and verifies"* — is not. The product still promises verbatim, on a stronger
surface, with the same zero verification. Fixing it is one manifest string + the TS twin + one
assertion widened to `format_manifest_contract`'s output. Measured cost of the rename: zero real
recaps used `user_research` (template census: `meeting` 166, `smart_recap` 13, `custom:` 1).

---

## 4. NEW DEFECTS

### D1 — P1. LUM-0172's new error collides with LUM-0132's, so the model gets the wrong repair

`recap_validation_class` (`:782-808`) branches on substrings. The new anchor error is

> `"Recap invalid response: no supported content anchor was produced — no citation, key timestamp, section anchor or quote ties this recap to the recording."`

which **contains** `"no supported content"`, the branch at `:797`. Replaying the function's branch
order mechanically against both literal strings from source:

| error | class |
|---|---|
| LUM-0132 readability failure | `NoSupportedContent` |
| **LUM-0172 anchor failure (new)** | **`NoSupportedContent`** |

Two consequences:

1. **The repair instruction is wrong.** The model receives *"The transcript contains substantive
   speech, so the recap must not be entirely empty. Populate every section the transcript can
   support…"* — addressed to a recap that was **not** empty. The one bounded repair attempt, which
   costs a real paid call (LUM-0170), is spent telling the model to fix a problem it does not have.
2. **The diagnostic conflation LUM-0172 was filed to remove is reintroduced one layer up.** The
   ticket's whole point was that readability and anchoring were the same predicate; the fix split
   the predicate but not the class. `as_str()` emits `no_supported_content` for both, so logs
   cannot distinguish "the recap was empty" from "the recap was unanchored".

`recap_validation_classes_are_specific_and_content_free` (`:1973`) asserts the **old** string maps
to `NoSupportedContent` and never tests the new one. `ActionSpeakerToken` is also absent from that
test's coverage list (it is correctly classified at `:791`, ahead of the collision, so it is not
affected).

**This is the answer to "is any fix green only because its test asserts the fix's own behaviour?"**
Yes, here. Every LUM-0172 test asserts `parse(...)` is `Err`. None asserts the consequence the
user and the model actually experience — the class and the repair instruction — and that
consequence is wrong.

Fix: add `"no supported content anchor"` (or reorder) as its own `RecapValidationClass::EvidenceAnchor`
with an instruction naming citations, and extend the class test.

### D2 — P2. Degrading collapses distinct owners and leaves a name in the owner slot (tier 1)

Running the shipped `degrade_diarization_tokens` over the 60 real affected items:

- **6/60 are the `TOKEN (Name)` shape.** `S4 (Cormac) to aggregate Plan stage shipped items…`
  becomes `Unassigned (Cormac) to aggregate…`. The ticket deliberately does not promote the
  parenthetical — but the *rendered* result still shows a person's name in the owner position, so
  the user story *"the user sees that the owner is unknown"* is not met on these items. Arguably
  worse than the input: `S4 (Cormac)` reads as a guess, `Unassigned (Cormac)` reads as a
  contradiction that a reader resolves in favour of the name.
- **9/60 carry more than one distinct token**, which collapse to the same word:
  - `S1 to ping S4/Cormac…` → `Unassigned to ping Unassigned/Cormac…` (two different people)
  - `S4/S1: Post the agreed process guidelines…` → `Unassigned/Unassigned: …`
  - `S1: Send S2 examples of good vs poorly written acceptance criteria…` → `Unassigned: Send
    Unassigned examples…`

  Not discussed anywhere in the ticket. `Unassigned/Unassigned:` is degenerate output.
- The good case is real too: `Imran/S1: Confirm integration tests…` → `Imran/Unassigned: …`
  preserves the named human exactly as designed.

The degradation banner does render — `SessionRecapTab.tsx:1572-1581` reads `summary.fallbackNotice`,
and `post_meeting.rs:429/446` now writes `out.degradation_notice` into it. That channel is live.
All 180 existing rows are `fallback_notice IS NULL`, as expected for a corpus generated before the fix.

### D3 — P2. LUM-0167's own verification instruction turns 9 tests red

LUM-0167's Verification section instructs: *"with the LUM-0162 quartet set (`LUMEN_TEST_REPLAY=1`,
`LUMEN_TEST_DATA_DIR`, `LUMEN_TEST_API_TOKEN`, `LUMEN_TEST_API_USER_ID`) — never a bare
`cargo test`"*. Following that instruction:

```
cargo test --bin lumen  (quartet SET)    -> test result: FAILED. 938 passed; 9 failed; 14 ignored
cargo test --bin lumen  (quartet UNSET)  -> test result: ok.     947 passed; 0 failed; 14 ignored
```

All 9 are credential/env tests that read those exact variables
(`sync::turso::remote_credentials_tests::*` ×8, `ipc::cloud_sync::tests::unconfigured_url_reports_fully_disabled_and_calm`).
LUM-0162 already made `lumen_data_dir()` fall back to a per-process scratch root inside a test
process (`runtime_paths.rs:105-108`), so the quartet is no longer needed for isolation and now
actively breaks the suite. **I nearly reported this as a regression.** The next person following
the ticket will too. Fix the ticket's verification line.

**Baseline confirmed** (quartet unset): `recap` → `64 passed; 0 failed; 1 ignored`;
`assemblyai_gateway_recap` → `32 passed; 0 failed`; full `--bin lumen` → `947 passed; 0 failed;
14 ignored`. The parent's numbers reproduce exactly.

---

## 5. What I could not measure, and what would settle it

- **Whether the model complies with the LUM-0171 repair instruction**, and therefore how often the
  degrade path is taken rather than the repair succeeding. Needs a live gateway round-trip; the
  intermediate response is never persisted. Settled by: one real recap on a token-bearing meeting
  with the pre-repair and post-repair payloads logged.
- **The chunk-candidate rejection rate under the new anchor gate** (§2f). Chunk candidates are
  never persisted, so no offline population exists. Settled by: one live recap on `e8bd124e`
  (157 835 formatted chars, 2 chunks) with per-chunk gate outcomes logged.
- **Whether "supporting excerpts" makes the model paraphrase more freely** than "verbatim quotes"
  (LUM-0173's stated open risk). Needs live generation across models; unchanged by this round.
- **Any real custom-template recap defect rate.** n = 1 in the owner's store, and that one is
  clean: all 8 action items carry valid citations and all 6 key timestamps fall inside the
  62.2-minute meeting. One clean observation is not evidence the path is safe — §2d shows it
  accepts fabrication — it is only evidence that the path is *in use*.

---

## 6. Isolation receipts

- `~/.lumen/lumen.db` before and after: `mode=-rw------- size=66985984 mtime=Jul 29 18:45:43` —
  byte-identical to the baseline.
- `find ~/.lumen -type f -newermt '-60 minutes'` → empty.
- No Rust/TS source file written. `git status` for `apps/desktop/src-tauri/src/` shows only the
  owner's pre-existing modifications, unchanged from session start.
- No git state-changing command run. No process signalled. No port bound (8850-8899 empty; 8787
  never touched).
- Build ran in `CARGO_TARGET_DIR=<scratchpad>/cargo-target` so it could not contend with the
  owner's live `tauri dev` build lock.
