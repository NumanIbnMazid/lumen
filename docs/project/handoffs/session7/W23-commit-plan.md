# W23 — post-landing audit (session 7)

**Status: the commit plan is MOOT. The work landed before this audit began.**

Written read-only. No git state was changed, nothing was committed, no ticket file was
edited, `~/.lumen` was not touched.

---

## 0. Headline

| Question | Answer |
|---|---|
| Is `Reclaim` `ReportOnly` or `Delete` in committed code? | **`ReportOnly`** — the shipped default. The owner-gated destructive flip did NOT land. |
| How many owner-unrelated files were swept into the hardening commits? | **2** — `x/dev.key`, `x/1234.wav.enc`. Not ~40. The "~40 owner files" premise is **refuted**. |
| Do the gates still pass on the landed tree? | **vitest PASS, typecheck PASS, ticket-guard PASS. `cargo fmt` and `cargo test` failures are BOTH attributable to non-landed causes** — see §5. |
| Can any ticket move to In Review? | **No.** None of the 4 commits is an ancestor of `main`. Every ticket must stay In Progress until this branch merges. |

**Single biggest residual risk:** the four commits are **already pushed** to
`origin/feat/lum-0119-speaker-harness` (0 ahead / 0 behind). Nothing here is a
"decide whether to land" question any more; it is all remediate-forward.

---

## 1. What actually happened

HEAD moved from `28e5da4` to `46ae469`. Four commits, authored **and** committed by
`Numan Ibn Mazid <numanibnmazid@gmail.com>`:

| # | SHA | Subject | Files | Insertions |
|---|---|---|---|---|
| 1 | `510e286` | `fix(desktop): live capture reliability, recovery, and plaintext hardening` | 45 | 16,167 |
| 2 | `7b0920c` | `fix(desktop): assistant false refusals, recovery UI, honest empty states` | 47 | 3,977 |
| 3 | `4855cc0` | `fix(api): batch submit multipart, language auto, truncation reporting` | 26 | 1,916 |
| 4 | `46ae469` | `feat(qa): word-level truth generator and ticket-status guard` | 122 | 47,384 |

All four timestamped **2026-07-29 10:20:19 → 10:20:59 +0600** — a 40-second window.
Four commits totalling 240 file-paths in 40 seconds is **not** hunk-level staging; it is
broad `git add`. That is the mechanism behind the only real defect found (§4).

Working tree is otherwise clean. The 3 stashes are intact and untouched.

### Divergence from the planned order

The session-5 plan called for **11 commits**; **4** landed. Specifically:

- Plan commit 1 (`LUM-0147` guard, *first on purpose*) landed **last**, inside commit 4.
- Plan commit 11 ("**docs last, in one commit**, to keep code diffs reviewable") was
  **merged into commit 4 together with the QA tooling**. Commit 4 therefore mixes
  production tooling (`scripts/check-ticket-status.mjs`, `scripts/transcription-qa/**`,
  `.github/workflows/pr.yml`, `package.json`) with 94 `docs/project` files and a 11,992-line
  fixture. It is the least reviewable and least revertible commit of the four.
- Plan commits 2/3/4 (batch 422, `default_language`, `auto`) were **squashed** into commit 3.
- Plan commits 5–9 were **squashed** across commits 1 and 2.

Consequence: **granular revert is gone.** You can no longer revert "the plaintext-audio
fix" without also reverting the uplink-ring bound, the recovery path and the empty-state
fix, because they share `510e286`.

---

## 2. Did anything land that must NOT have? — adjudicated

### 2a. `Reclaim::ReportOnly` → `Delete` — **HELD. Did not land.** ✅

Highest-stakes check. Verified in the committed tree at
`apps/desktop/src-tauri/src/crypto/mod.rs`:

- `:357` — `ReportOnly,` — doc-comment reads *"Secure and count, delete nothing. **The shipped default.**"*
- `:370` — `_ => Reclaim::ReportOnly,`

`Delete` is reachable **only** via an explicit env opt-in:

```rust
fn reclaim_policy_from_env() -> Reclaim {
    match std::env::var("LUMEN_RECLAIM_DECRYPT_CACHE").ok().as_deref() {
        Some("1") | Some("true") => Reclaim::Delete,
        _ => Reclaim::ReportOnly,
    }
}
```

The committed code even carries the owner-gate rationale in-source (`:319` region):
the first real run would remove ~116 files / ~7.5 GiB, "*That is an owner decision, not
ours.*" **No action needed. Do not set `LUMEN_RECLAIM_DECRYPT_CACHE` without the owner.**

### 2b. `SignInPage.tsx:34` privacy copy — **FROZEN. Did not land.** ✅

`git diff --stat 28e5da4..HEAD -- apps/desktop/src/pages/SignInPage.tsx` → **empty**.
The file is byte-identical to `28e5da4`. The "Never trained on your data" claim
(LUM-0145, blocked on the Speechmatics ToS §10.3 / DPA question) is untouched, as required.

Note it is still **shipped and still false** — freezing the file did not fix the claim;
it only avoided churning it while the legal question is open. LUM-0145 stays Todo.

### 2c. Other user-facing copy claiming names/transcripts stay on-device — **none new.** ✅

Searched the landed diff excluding the two owner-gated files in `docs/legal/` (which
belong to the orchestrator and were deliberately not re-verified here). Every match is
**documentation warning against such copy**, not copy making the claim — e.g.
`"This does NOT make 'other people's names never leave your device' true"` and
`"no user-facing copy may claim other people's names stay on the device"`.

One product-surface string was matched and cleared:
`VoiceprintSyncSection.tsx:306-309` — *"Off — your voiceprint never leaves this device."*
This is scoped to **the owner's own voiceprint**, is rendered from the DB consent record,
and was verified true by the session-6 work. It is **not** a third-party-name claim. Cleared.

### 2d. LUM-0160 — **correctly did not land as a fix.** ✅

`LUM-0160` (third-party transcripts + names sync unencrypted) is a product/legal decision,
not a code fix, and no code closing it landed. Its ticket file landed as documentation
only, `**Status:** In Progress`, `**Landed:**` empty. `sync.rs` / `turso.rs` / `push_tick.rs`
did change — but for LUM-0149/0155/0159 (voiceprint consent + vendor-print scrubbing),
which the commit messages state explicitly. Correct outcome.

---

## 3. HARDENING vs LIKELY-OWNER inventory

**Finding: the "~40 files of the owner's own unrelated in-progress work" premise is refuted.**
I could not find them, and I looked for them specifically. Method and residual doubt below.

### The two suspicions named in the brief, both void

| Suspicion | Verdict | Signal |
|---|---|---|
| "dashboard files are suspicious as owner work" | **REFUTED — hardening** | `ModelSelectField.tsx` + `model-catalogue.ts` diffs implement fail-closed LLM pricing: catalogue now requires **both** `mtok_in` and `mtok_out` rate cards, and the UI text flips from amber "may be incomplete" to rose "The API will reject this model". That is exactly **LUM-0127** (unpriced managed LLM model fail-closed). Coherent, ticket-backed. |
| "landing files" | **VOID — no such files** | No landing/marketing/web app appears anywhere in `28e5da4..HEAD`. Path roots are only: `docs/project` (94), `apps/desktop` (92), `scripts/transcription-qa` (18), `apps/api` (17), `apps/dashboard` (9), plus 7 single files and `x/` (2). |

### Classification method

1. mtime histogram across all 143 committed code files → **no separation available.**
   mtimes run continuously 2026-07-26 06:13 → 2026-07-29. The hardening arc itself ran
   07-26 → 07-29 (its own decision-log files are dated `2026-07-26`), so mtime cannot
   distinguish owner work from hardening work here. **This signal was discarded, not used.**
2. Reference test: does the file's basename — or its non-test counterpart's basename —
   appear anywhere under `docs/project/`? 143 files → **11 unmapped.**
3. Subject-matter coherence check on all 11 residuals.

### The 11 residuals, all resolved to HARDENING

| File | Maps to | Confidence |
|---|---|---|
| `apps/dashboard/src/components/config/ModelSelectField.tsx` | LUM-0127 | **High** — diff read directly |
| `apps/dashboard/src/lib/model-catalogue.ts` | LUM-0127 | **High** — diff read directly |
| `apps/dashboard/src/lib/model-catalogue.test.ts` | LUM-0127 | High — test sibling |
| `apps/dashboard/src/lib/admin-api-error.test.ts` | LUM-0128 | Medium — new test for `admin-api.ts` (mapped) |
| `apps/api/src/services/api-call-logs.ts` | LUM-0128 (api-call observability + vendor channels) | Medium — subject match |
| `apps/desktop/src-tauri/src/transcript_reliability.rs` | LUM-0130 (reliability-aware meeting intelligence) | Medium — subject match |
| `apps/desktop/src/components/SpeakerVoiceTag.tsx` | LUM-0154 (voice tag on saved transcript) | Medium |
| `apps/desktop/src/components/TranscriptSentenceRow.voiceTag.test.tsx` | LUM-0154 | Medium |
| `apps/desktop/src/components/LiveTranscriptPartialLayer.tsx` | LUM-0133 / LUM-0123 (partial stability, turn-boundary leakage) | Medium |
| `apps/desktop/src/lib/meetingIntelligenceFixtures.ts` | LUM-0115 meeting-intelligence program | Medium |
| `apps/desktop/src-tauri/prompts/summarize/template_guidance/meeting.md` | LUM-0136/0140 (recap variance, decision/action recall) | Medium |

**LIKELY-OWNER column: 2 entries, both junk, both in §4.** No production source file was
classified as owner work.

### Residual doubt — state plainly

I cannot *prove* a negative. What I can say: no committed file failed both the reference
test and the coherence test. The strongest counter-evidence to my conclusion is that
**the owner himself made these commits** and would have seen the file list; and the
per-commit messages are specific, ticket-referenced and match their diffs. If the owner
believes unrelated work of his is now inside these commits, the fastest check is
`git show --stat <sha>` against his own memory — I have no signal left that would find it.

---

## 4. The one real defect: `x/` junk committed and pushed

Commit `46ae469` contains two files that belong to no ticket, handoff, test or fixture:

| Path | Size | What it is |
|---|---|---|
| `x/dev.key` | 32 bytes | Raw binary. 32 bytes is an AES-256 key length. |
| `x/1234.wav.enc` | 61 bytes | Tiny ciphertext blob. |

- Both were created `2026-07-29 04:39`, ~6 h before the commits.
- `x/` is **not** in `.gitignore` (`git check-ignore` returns nothing), which is why broad
  staging picked them up.
- Provenance: scratch debris from manually testing the **LUM-0148** fix to
  `scripts/decrypt-recording.mjs` (that script's 0600/chmod hardening is in the same commit).
- The orchestrator independently verified `x/dev.key` is a **test fixture** (32 bytes of
  `0x07`), **not** the owner's real key — sha256 differs. Corroborates my read that it is
  not hex-encoded and the 61-byte companion payload is synthetic.

**Actual secret exposure: negligible.** Contents are synthetic. **Hygiene failure: real** —
key-shaped material is in pushed history, and this is the proof that broad staging was used.

**Recommended remedy (recommend only — I did not act):** a follow-up
`git rm --cached x/dev.key x/1234.wav.enc` plus an `x/` entry in `.gitignore`, in a later
commit. **Do not rewrite history** — the branch is already pushed, the payload is
synthetic, and a rewrite costs more than it buys.

### `.env` — clean ✅
`.env` is untracked, gitignored (`.gitignore:56`), absent from all four commits and absent
from all history. No vendor key was printed or written during this audit.

---

## 5. Gates on the landed tree — with attribution

Read from summary lines, never exit codes. Note `cmd | tail` returns *tail's* exit code.

| Gate | Baseline | Observed | Verdict |
|---|---|---|---|
| `npx vitest run` | `1721 passed \| 1 skipped \| 0 failed`, 210 files | `Test Files 209 passed \| 1 skipped (210)` / `Tests 1721 passed \| 1 skipped (1722)` | ✅ **PASS — exact match** |
| `pnpm typecheck` | `14 successful, 14 total` | `Tasks: 14 successful, 14 total` | ✅ **PASS — exact match** |
| `node scripts/check-ticket-status.mjs` | no new unbacked claims, 101 baselined | `OK — 164 tickets checked, no new unbacked status claims` + `101 known violations baselined` | ✅ **PASS** (163→164 tickets: one added this session) |
| `cargo fmt --check` | clean | 1 file: `post_meeting.rs:1216` | ⚠️ **NOT a landed-code regression — see below** |
| `cargo test` | `916 passed; 0 failed; 13 ignored` | `FAILED. 907 passed; 9 failed; 14 ignored` | ⚠️ **COULD NOT VERIFY — see below** |
| dead-code SET | 4 known warnings | only 2 observed | ⚠️ **Unreliable measurement — see below** |

### `cargo fmt` — attributed to live sibling W20, not to the landed commits

`post_meeting.rs` is **currently dirty**: `git diff HEAD` shows one hunk,
`@@ -1054,3 +1054,230 @@ mod tests` — 227 **uncommitted** lines. Line 1216 falls inside
that hunk, and the surrounding code reads `env("W20_CUSTOM")`. This is the **W20**
workstream's in-flight test harness. **The landed tree is fmt-clean; W20 must run
`cargo fmt` before its own commit.**

### `cargo test` — could not be verified, and the reason is itself a finding

The 9 failures are **artifacts of the mandated isolation quartet**, not regressions:

- `ipc::cloud_sync::tests::unconfigured_url_reports_fully_disabled_and_calm` fails on
  `assertion failed: summary.message.is_none()`. The test asserts behaviour for an
  **unconfigured** sync — but `LUMEN_TEST_API_TOKEN` / `LUMEN_TEST_API_USER_ID`, which
  LUM-0162 requires you to set so tests don't touch the real `~/.lumen`, make it
  **configured**. The env that protects your data breaks the assertion.
- The 7 `sync::turso::remote_credentials_tests::*` failures are **one root panic plus six
  cascades**: `panicked at turso.rs:3346: env test lock: PoisonError { .. }`. These tests
  serialise on a shared env mutex; the first to panic poisons it and every sibling then
  fails on the poisoned lock. So this is ~2 root causes, not 9 independent ones.
- The tree also contained W20's 227 uncommitted lines, which alone explains `ignored` 13→14.

**Conclusion: `cargo test` is neither pass nor regression here — it is unmeasured.**
I am not willing to call it green, and there is no evidence it is red.

**This deserves its own ticket, and it is arguably a strengthening of LUM-0162:** the
prescribed safe-test procedure currently costs 9 false failures, which means in practice
nobody can run the Rust suite cleanly without either polluting `~/.lumen` or accepting
noise. The env-reading tests need to take their inputs by injection rather than from the
ambient process env.

### Dead-code set — measurement unreliable

Observed only `complete_chat_raw` (never used) and variant `Session` (never constructed).
The two others (`db/mod.rs::flush_live_transcript_buffer`,
`session_chat_ai.rs::build_system_prompt`) did not appear. **Do not read this as "two
warnings were fixed."** `cargo test` was an incremental build; rustc does not re-emit
warnings for crates it did not recompile. As a SET comparison this run is not admissible.
A `cargo clean` + `cargo check --all-targets` is required to measure it honestly.
**No NEW dead-code warning appeared**, which is the property that actually matters.

---

## 6. Per-ticket table — what may be marked

### The blocking rule, established from the guard's source

`scripts/check-ticket-status.mjs:133-171` — a ticket whose status (in its file **or** on
the board) is in `STATUSES_REQUIRING_LANDED` must carry a `**Landed:**` SHA that
(a) exists and (b) `isAncestor(sha, 'main')`. Default `baseRef` is `main` (`:222`).

**Measured: none of `510e286`, `7b0920c`, `4855cc0`, `46ae469` is an ancestor of `main`.**
`main` is still at `95b44b8`. The branch `feat/lum-0119-speaker-harness` has not merged.

**Therefore: every ticket in this arc must stay `In Progress`.** Setting any of them to
In Review now produces a `not-merged` violation — the guard would fail CI, and it would be
*correct* to, because that is precisely the LUM-0138 failure mode that cost the owner a
real meeting: a ticket reading "In Review" while the fix was not on `main`.

**The `**Landed:**` field may be pre-filled now** (a ticket sitting at In Progress is not
checked at all), so the SHA is recorded and the status flip becomes a one-line change the
moment the branch merges. That is the recommended sequencing.

### Ticket → commit map

Derived from commit-message ticket references plus diff content.

| Ticket | Carried by | `**Landed:**` should become | Status may move? |
|---|---|---|---|
| LUM-0138 | `4855cc0` (+ `46ae469` reproduces it) | `4855cc0` | ❌ not until merge. **Currently reads `In Review` with empty `Landed:` — one of the 101 baselined violations, and the exact bug LUM-0147 exists to catch.** Fix the `Landed:` field. |
| LUM-0142 | `4855cc0` | `4855cc0` | ❌ same — reads `In Review`, `Landed:` empty. |
| LUM-0143 | `7b0920c` | `7b0920c` | ❌ In Progress |
| LUM-0147 | `46ae469` | `46ae469` | ❌ In Progress. **Its `Landed:` currently reads the now-stale literal `<pending — guard is uncommitted working-tree code>`. The guard IS committed. Update this text.** |
| LUM-0148 | `510e286` (+ `decrypt-recording.mjs` in `46ae469`) | `510e286 46ae469` | ❌ In Progress. Destructive half still owner-gated. |
| LUM-0149 | `7b0920c` | `7b0920c` | ❌ In Progress |
| LUM-0152 | `7b0920c` | `7b0920c` | ❌ In Progress |
| LUM-0153 | `4855cc0` | `4855cc0` | ❌ In Progress |
| LUM-0154 | `7b0920c` | `7b0920c` | ❌ In Progress. Partial fix — does not drop the Unknown-speaker count. |
| LUM-0155 | `7b0920c` | `7b0920c` | ❌ In Progress |
| LUM-0156 | `7b0920c` | `7b0920c` | ❌ In Progress |
| LUM-0157 | `510e286` | `510e286` | ❌ In Progress |
| LUM-0158 | `4855cc0` | `4855cc0` | ❌ In Progress. **`Landed:` currently the stale literal `<pending>`.** |
| LUM-0159 | `510e286` | `510e286` | ❌ In Progress |
| LUM-0127 / LUM-0128 | `4855cc0` | `4855cc0` | ❌ In Progress |
| LUM-0145 | — nothing landed | leave empty | Todo. Blocked on Speechmatics ToS §10.3 / DPA. |
| LUM-0160 | — nothing landed (correct) | leave empty | In Progress. Product/legal decision. |
| LUM-0139 | — | — | Already `Retracted (invalid premise)`. |
| LUM-0144 / 0146 / 0150 | — nothing landed | leave empty | Todo |

### Rows handed to the live workstreams — NOT actioned here, per instruction

**LUM-0161, LUM-0163** → W22. **LUM-0162, LUM-0164, LUM-0165, LUM-0166** → W24.
All six are `In Progress`, `Landed:` empty, and none of the four commits references them.
W24 should additionally fold in the §5 finding that the LUM-0162 isolation quartet
currently breaks 8 env-reading tests.

---

## 7. Did anything fail to land?

The tree was clean at `46ae469`, so everything that existed as a file landed. Two gaps:

1. **Work that existed only as an unapplied diff in a handoff, never in the tree.** The
   session-5 handoff records at least one: *"Meetings list still shows a plain `Done` on an
   empty session (diff written, unapplied)"*. That specific one **did** land — `7b0920c`
   states the meetings list no longer shows green Done on a zero-transcript session. Other
   handoff-only diffs should be swept by whoever owns each workstream; the handoff text is
   the only index of them and I did not find a second unapplied one.
2. **`finish_reason` on the managed path.** The session-5 handoff flags the last hop as
   `cloud/api_client.rs`. `4855cc0` claims finish_reason is fixed and `api_client.rs` is in
   `510e286`. I did **not** trace this end-to-end. Worth one targeted check.

---

## 8. Recommended next actions, ordered

Nothing here is urgent-destructive; the risky items were all correctly withheld.

1. **Ticket hygiene commit** (safe, tooling-only, independently revertible): set
   `**Landed:**` SHAs per §6, replace the two stale `<pending>` literals, leave every
   status at In Progress. Re-run `node scripts/check-ticket-status.mjs` — expect
   `no new unbacked status claims`.
2. **Junk removal commit**: `git rm --cached x/dev.key x/1234.wav.enc`, add `x/` to
   `.gitignore`. Independent, revertible, no runtime surface.
3. **W20 must `cargo fmt`** before committing `post_meeting.rs` — it is the only thing
   currently failing `cargo fmt --check`.
4. **Measure the Rust suite honestly**: `cargo clean` + `cargo check --all-targets` for the
   dead-code SET, and fix or quarantine the 8 env-reading tests so the LUM-0162 quartet
   stops manufacturing failures.
5. **Merge the branch to `main`** — this is the gate on ~16 tickets' statuses. Until then
   the board cannot honestly advance, and the guard is right to block it.
6. Owner-gated, unchanged: `Reclaim::Delete` flip; `SignInPage.tsx` copy; LUM-0160.

---

## 9. What I could not verify, and what would settle it

| Unverified | What would settle it |
|---|---|
| `cargo test` at the 916 baseline | Fix the env-injection problem in the 8 tests, then re-run with the quartet. Or run on a clean tree with W20's changes stashed (owner-only — I may not stash). |
| Dead-code SET | `cargo clean && cargo check --all-targets 2>&1 \| grep -E "is never (used\|read\|constructed)"`. |
| That no owner file is inside the commits | Only the owner can settle this, by reading `git show --stat` for the four SHAs. My two independent signals both came back clean. |
| `finish_reason` reaching `guard_assistant_reply_with_stop` on the managed path | Trace `cloud/api_client.rs` → guard, or a targeted test. |
| The two `docs/legal/` false-copy claims | Owner-gated and owned by the orchestrator; deliberately not re-verified here. |
