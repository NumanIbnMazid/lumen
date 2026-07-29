# W45 — speaker-identity work that is NOT blocked on the owner's listening pass (session 10)

Agent: speaker-identity workstream (W45). Branch `feat/lum-0119-speaker-harness`, HEAD `cb3637d`.
**Read-only git throughout.** `~/.lumen` read-only inspection only. No server bound.

Written incrementally — a killed session must not lose the findings.

---

## Scope decision taken at start (from the record, not re-derived)

Read: `core-hardening-handoff.md` CURRENT TRUTH + sessions 6/7/8 checkpoints,
`session8/W36-open-tickets.md`, `session8/W37-lum0161-truth-harness.md`,
`session9/W39-lum0163-0165-0166-tests.md`, status-board rows for
LUM-0146/0154/0161/0163/0165/0166.

| ticket | blocked? | on what |
|---|---|---|
| LUM-0161 | **BLOCKED** | owner's own 88-clip listening pass (W37); also confounded by LUM-0163 |
| LUM-0163 | partly | AC1/AC2/AC3 addressed in tree; the native-replay/WER gate is the open item |
| LUM-0146 | **NOT blocked** | pure durability defect — correctness inherited from the live engine |
| LUM-0154 | **NOT blocked** | presentational half shipped; engine-side half is LUM-0161/0146 |
| LUM-0165 | done-ish | W36 negative result confirmed by W39; SOCKET-arm regime uncovered |
| LUM-0166 | done | W39 tier-1 on the owner's real files |

**LUM-0161 task is limited to a harness health check.** No scoring, no WhisperX/MFA
substitution, no `manual_*` corpus.

**Hazard adopted mid-session (relayed by the orchestrator, LUM-0179):** the owner has a live
`tauri dev` watcher; ANY write under `apps/desktop/src-tauri/src/` rebuilds and relaunches his
real app against his real `~/.lumen`. **This workstream made ZERO Rust edits.** All Rust work
below is read-only analysis plus one test run that another agent had already produced.

---

## 1. LUM-0146 — it is SHIPPED, its ticket says `Todo`, and its user-visible cost was never measured

### 1a. The fix is in HEAD, pushed, and is NOT half-wired

`git log -- db/transcript_document.rs` → the fix landed in **`510e286`** ("fix(desktop): live
capture reliability, recovery, and plaintext hardening"), one of the four pushed commits.
`git show HEAD:…` confirms the old nulling expression `visible_speaker_ids.contains(&canonical)`
is **absent from HEAD**; the replacement `transcript_json_from_live_buffer_with_budget` persists
every evidence-bearing cluster and demotes out-of-budget anonymous ones to `provisional`.

**Single-funnel check (the half-wired hypothesis — REFUTED by tracing, not by reading the diff).**
I enumerated every `INSERT INTO transcript_segment` in the tree:

| site | verdict |
|---|---|
| `db/materialised_view.rs:141` | **the only document-driven writer** — inserts `seg.speaker_id` straight from `doc.segments` |
| `db/mod.rs:6323` | `insert_transcript_segment`, writes `speaker_id` literal `NULL` at creation, before attribution — correct |
| `db/mod.rs:10693/10752/10778/13891` | all inside `#[cfg(test)]` |
| `sync/turso.rs:3452` | trigger on `meeting`, not a speaker writer |

`db/mod.rs:6400 flush_live_transcript_buffer` → `transcript_json_from_live_buffer` →
`apply_transcript_document_with_rebuild` → `materialised_view`. So the document is the sole
source of both the SQLite table and the gzip blob. **The fix covers both. Not half-wired.**

Status of the whole Rust suite (run by another agent at 18:47, log
`scratchpad/cargo-test.log`): `test result: ok. 947 passed; 0 failed; 14 ignored`.

### 1b. Ticket status is wrong in the *inverse* of the LUM-0147 direction

`LUM-0146-…md` says **`Status: Todo`**, `Updated: 2026-07-28`, `Landed:` empty, and **all five
acceptance criteria unchecked**. The status board row says **"Todo 2026-07-28."** The code has
been shipped and pushed since `510e286`.

`check-ticket-status.mjs` catches *"claims done without a merged commit"*. It cannot catch
**"shipped while claiming Todo"**, which is the same provenance failure pointing the other way,
and it hides completed work from every later session. LUM-0146 was ranked **P0 item 2** in the
session-3 fix mandate and has been sitting in the record as un-started ever since.

### 1c. Tier-1 re-measurement on the owner's real DB — the published numbers reproduce exactly

Read-only copy of `~/.lumen/lumen.db` (+`-wal`,`-shm`) into the scratchpad; the live file was
never opened writable.

| | `a6ee2513` | `0e2e0bee` |
|---|---:|---:|
| rows (not deleted) | 1002 | 459 |
| `speaker_id IS NULL` | 97 | 94 |
| **LUM-0146 fingerprint** (`reason` NOT NULL, `speaker_id` NULL) | **33** | **36** |
| never attributed (both NULL) | 64 | 58 |
| **control** (`reason` NULL, `speaker_id` NOT NULL) | **0** | **0** |
| `speaker` rows persisted | **20** | **20** |
| …of which `provisional` / `unknown` / `voice_library` | 14 / 2 / 4 | 16 / 1 / 3 |

All 33 and 36 fingerprint rows carry reason `local_first_window`. The control is 0 in both,
so the fingerprint is clean exactly as the ticket claims. Both meetings persisted **exactly 20**
speakers — the `2..=20` clamp was binding in both.

### 1d. ⛔ ACCEPTANCE CRITERION 2 IS UNACHIEVABLE AS WRITTEN — it must be rewritten

AC2: *"Re-persisting the owner's two real meetings recovers 33 and 36 rows."*

**It cannot be satisfied.** The lost `speaker_id` survives nowhere:

- the **SQLite table** carries the 33/36 nulls (measured above);
- the **gzip `transcript_document.content` blob** — decompressed read-only — carries the
  **identical** 33 and 36 nulls (1002 segments / 20 speakers and 459 / 20). Both artifacts were
  written from the same nulled document, so there is no second copy to recover from;
- the segment schema has no field below `speaker_id`;
- the `LiveTranscriptBuffer` that held the answer is gone with the process;
- the pre-meeting `.bak` files are from **May**, months before these July meetings.

The fix is **write-path only**. It repairs future meetings. **The owner's two real meetings keep
those 69 rows as NULL permanently**, and no code change can undo it. AC2 should be restated as a
forward criterion (e.g. "a meeting recorded after the fix persists zero rows with `reason` NOT
NULL and `speaker_id` NULL"), which the existing unit test
`live_document_never_nulls_a_row_the_engine_attributed` already asserts.

### 1e. ⭐ THE FINDING THAT IS NOT ANYWHERE IN THE RECORD — the fix makes the owner's headline complaint WORSE

Reported in the mandated order. **Validation gate passed first:** my reimplementation of
`groupIntoSentences` + `speakerCaptionName` reproduces LUM-0154's published denominators
**exactly — 73/190 and 88/191 — before anything new was computed.**

**(a) rows repaired:** 69 (33 + 36), for future meetings only; **0** for the owner's existing two.

**(b) rows attributed:** the same 69 — each regains the cluster id the engine gave it live.

**(c) fraction CORRECT: 0 of the 69 gains a printed NAME, so 0 can gain a WRONG one.**
This is **true by construction, not by measurement**, and it is what puts LUM-0146 in a different
risk class from LUM-0161. `snapshot_speakers_for_ui_limited`
(`live_transcript_buffer.rs:1960-1975`) only ever evicts rows failing `has_identity` — no name,
no `voice_profile_id`, not `manual`. Named and voice-library clusters are **protected from the
budget**. So every one of the 69 rows belonged to an **anonymous** cluster, persists as
`provisional`, and `speakerCaptionName` (`speakerDisplay.ts:118-124`) returns `UNKNOWN_SPEAKER_LABEL`
for an id that is not in the visible `order`. **The visible label is "Unknown speaker" before the
fix and "Unknown speaker" after it. LUM-0146 cannot manufacture a falsehood.**

**But it has a cost nobody measured, and the sign is the wrong way round:**

| world | `a6ee2513` Unknown lines | `0e2e0bee` Unknown lines |
|---|---:|---:|
| **today** (validated against LUM-0154) | **73** / 190 | **88** / 191 |
| post-fix, best case (all 69 rows share one cluster) | 82 / 199 (**+9**) | 97 / 200 (**+9**) |
| post-fix, worst case (every row a distinct cluster) | 89 / 206 (**+16**) | 106 / 209 (**+18**) |

**Mechanism:** today those rows are `speaker_id = NULL`, and `shouldStartNewTurn`
(`transcript.ts:27`) splits only when `current.speakerId !== speakerId` — so `null === null`
makes them **merge** with adjacent NULL rows into one "Unknown speaker" line. Giving them a real
provisional cluster id **splits** them away from their NULL neighbours at both edges. This is the
same absorption mechanism LUM-0161 documented, running in the opposite direction.

The true value sits between the bounds and near the worst: the engine held **74 and 61** clusters
against a budget of 20, so the 69 rows are spread over ~54 and ~41 evicted clusters, i.e. mostly
distinct.

**Honest reading, and it mirrors LUM-0161 exactly:** the split is *more* truthful — merging two
different anonymous people's backchannels into one line asserts that one person said all of it —
but it **looks worse**, on precisely the metric the owner complains loudest about. LUM-0161's
resolution was "do not ship abstention alone; pair it with demotion". **The same applies here, and
LUM-0146 has already shipped without the pairing.**

**What LUM-0146 genuinely buys** (and this is worth keeping): the saved transcript stops
contradicting the engine, and each of the 69 rows becomes **groupable and correctable** —
`useVoiceTags.ts:78` returns null for a NULL id, so pre-fix these rows were literally unfixable
in review mode. Post-fix, naming the cluster once names every row it owns.

### 1f. Rail invariance — upgraded from "argument" to verified

I flagged this as unverified and then settled it. `meeting_visible_speaker_count_sql`
(`db/mod.rs:1317-1333`) counts distinct non-empty `speaker_id`s whose speaker row is **either
missing** (`visible_s.id IS NULL`) **or** not `provisional`. LUM-0146's extra persisted clusters
are all forced `provisional`, so they are excluded and the count cannot move. My own query of the
owner's DB returns **6 and 4** non-provisional speakers — the exact figures LUM-0154 published
independently for this projection. **The rail, the session-list voice count and the recap prompt
are unchanged.**

A second-order benefit falls out: the `visible_s.id IS NULL` branch counts a **dangling**
speaker id as visible. Pre-fix the budget produced NULLs rather than dangling ids, so this never
fired — but by persisting every cluster LUM-0146 removes the possibility of a dangling id
entirely, which is why the new code can treat one as "a defect worth seeing".

---

## 2. LUM-0163 — two of its three verification items can be closed now; the third cannot

The fix (`final_acoustic_wakeup`) is in the **working tree, uncommitted**
(`live_transcript_buffer.rs`, +240 lines with its two tests). I read and ran it; **I never edited
it** (do-not-touch list).

| verification item | state |
|---|---|
| `cargo test`, read from the `test result:` line | ✅ **`test result: ok. 947 passed; 0 failed; 14 ignored; 0 measured; 0 filtered out; finished in 66.22s`** (`scratchpad/cargo-test.log`, run 18:47 by another agent this session) |
| dead-code set unchanged (exactly the sanctioned four) | ✅ confirmed by W39 after it wired `write_settings_file` |
| **native replay + WER before/after** | ⛔ **still open** — and the conditional applies, because the shipped fix *does* remove the off-grid enqueue |

**Acceptance criterion 4** — *"A production-faithful timeline can be reconstructed offline, so
LUM-0161 becomes measurable"* — is **met by demonstration**: W22 replayed both worlds through the
production seam on the owner's decrypted audio (0.0% vs 83.3%/66.9% self-overlap) and the
capability is committed as `subfloor_probe.rs::dump_subfloor_turn_timeline` +
`LUMEN_W8_CONTEXTS`. The *artifacts* are gone from `/tmp`; the *instrument* is not.

**Readiness check for that instrument (cheap, and it is good news):** both ONNX models are
present and unchanged on disk — `~/.lumen/models/speaker-embedding-wespeaker-resnet34-lm.onnx`
(26.5 MB) and `pyannote-segmentation-3.0.onnx` (6.0 MB), both dated Jul 20. So the ten
`#[ignore]`d speaker harnesses (`subfloor_probe.rs:141`, nine in `der_eval.rs`) are runnable the
moment a WAV is supplied. **The only missing input is decrypted audio, not code and not models.**

**I did not run the WER gate and will not claim it.** It needs a live vendor session. Nothing
short of that closes it, and this is the exact path where a unit-green change regressed WER
0.0253 → 0.0823.

---

## 3. LUM-0161 — HARNESS HEALTH CHECK ONLY (no scoring, as mandated)

**Verdict: the harness has NOT bit-rotted. It is intact and runnable.** But there is one real
defect in its runbook, introduced by the environment rather than by the code.

### 🔴 The runbook's port now collides with the owner's live API — the runbook must be corrected

`harness/start.sh` line 10: `PORT="${1:-8787}"`, and `serve.mjs:18` defaults to 8787.
W37's runbook says *"Then open **http://127.0.0.1:8787**."*

`lsof -nP -iTCP:8787 -sTCP:LISTEN` → **`node 62249 … TCP *:8787 (LISTEN)`** — that is the owner's
real API, running right now. `start.sh` has `set -euo pipefail`, so it will die on `EADDRINUSE`
rather than do damage; the failure is loud, not silent. **But the runbook as written cannot be
followed today.** `start.sh` already accepts a port as `$1`, so the fix is documentation only:
`./start.sh 8861` and open `http://127.0.0.1:8861`. **I did not edit W37** — flagging it here so
the correction is a deliberate decision.

### What I actually ran, and its output

**1. Blinding verifier** (the gate `start.sh` runs before serving anything):

```
$ node verify-blinding.mjs data
items=88  strata={"D_one":31,"C_control":21,"D_boundary":7,"D_isolated":12,"D_same":17}
degenerate share in first half of sequence: 52% (want 35-65%)

BLINDING: PASS
```

Strata sum to 88 and reconcile with W37's design (80 sampled + 8 repeats). All **88/88** clip
files present under `data/public/clips`. `data/items.json` intact (seed, built_at, roster,
items).

**2. Scorer, end to end** — exercised against the **synthetic dry-run labels** that ship with the
harness, on an allowed port-free path:

```
$ node score.mjs data data/labels.SYNTHETIC-DRYRUN.json
```

It printed all **five** conventions side by side, the stratum-weighted estimate with FPC, the
control contrast, and the instrument checks — including correctly firing
`*** LOW SELF-CONSISTENCY — label noise is large; treat the point estimate as soft. ***`
on the synthetic repeats. The scorer's own "WHAT THIS DOES AND DOES NOT ESTABLISH" block is
intact, including its refusal to merge with the AMI tier-2 figures.

> ⛔ **The numbers that run printed are SYNTHETIC and are NOT a LUM-0161 result.** They come from
> `labels.SYNTHETIC-DRYRUN.json`, not from the owner. **Do not quote, cite or carry them
> forward.** LUM-0161 remains unscored and blocked on the owner's own listening pass.

**3. Server** — started on **8861** (checked free with `lsof` first), verified, and stopped:
`/` → HTTP 200 (10,569 B), `/items.json` → HTTP 200 (220,890 B, the *public* redacted copy),
a clip → HTTP 200 (386,958 B). Then killed; `lsof -nP -iTCP:8861 -sTCP:LISTEN` → **no listener**.
**8787 was never bound, probed or signalled**; re-checked after the run and the owner's API is
still up on the same PID 62249.

---

## 4. Isolation receipts

- **Zero Rust edits.** Zero edits to `Pulse.tsx`, `PulseTranscriptPanel.tsx`,
  `PulseCaptureProgress.tsx`, `LiveTranscript.tsx`, `lib/captureProgress.ts`.
  `live_transcript_buffer.rs` read and run, never written.
- **No git state-changing command.** Only `git log`, `git show`, `git status --porcelain`,
  `git diff --stat`.
- **`~/.lumen` never written.** The DB was copied out and every query ran against the copy with
  `file:…?mode=ro`. After all work: `stat` → `-rw------- 66985984 Jul 29 18:45:43` (mtime
  predates this workstream) and `find ~/.lumen -type f -newermt '-5 minutes'` → **empty**.
- **Ports:** only 8861, checked free before binding and confirmed stopped after.

---

## 5. What I changed

| file | change |
|---|---|
| `docs/project/tickets/desktop-quality/LUM-0146-….md` | `Todo` → `In Progress`; `Landed: 510e286`; provenance + cost block; **AC2 retired as unachievable** and replaced with a forward criterion; two criteria checked with their evidence tier; one new criterion for the cost decision |
| `docs/project/status-board.md` | moved the LUM-0146 row from `## Todo` into `## In Progress` and rewrote its status cell |
| this file | the record |

**No source file was touched.** `node scripts/check-ticket-status.mjs` after the edits →
**`OK — 177 tickets evaluated, no new unbacked status claims`** (124 known violations baselined;
the count rose from 101 because the baseline grew across sessions 8–9, not from this work — the
guard reports zero *new* claims).

## 6. What remains blocked, and precisely on what

| item | blocked on |
|---|---|
| **LUM-0161** scoring | the **owner's own 88-clip listening pass**. Not substitutable: WhisperX/MFA are pyannote-based, i.e. the same architecture as the mechanism under test; the `manual_*` corpus is the engine's own output byte-for-byte. Harness verified healthy (§3); runbook port needs correcting first. |
| **LUM-0161** magnitude | additionally confounded by LUM-0163 until a production-faithful timeline is scored |
| **LUM-0163** WER gate | a **live vendor session**. Models and probe are ready; only decrypted audio + a vendor stream are missing. |
| **LUM-0146** forward criterion | **one real recording made after `510e286`.** Cheap — the owner's next meeting settles it. |
| **LUM-0146** cost decision | a **product decision**: accept +9…+18 Unknown lines, or pair it with a presentational remedy as LUM-0161 did. |
| **LUM-0154** last two criteria | a live app run with the owner's meetings open; and the Unknown-count drop, which is engine-side (LUM-0103/0161), not display-side |

## 7. The one thing I would do next

**Decide LUM-0146's cost pairing before the branch merges.** It is the only item here that has
already shipped, is already pushed, and has a measured user-visible regression on the owner's
loudest complaint (+9 to +18 Unknown lines per meeting) that nobody had costed. It is safe in the
sense that matters most — it cannot put a wrong name on a line — but it is not free, and the
project has a standing rule against shipping the truthful half of this trade-off without the half
that pays for it.
