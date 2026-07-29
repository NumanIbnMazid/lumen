# W41 — GitHub issues for the unfiled tickets, the `**Issue:**` backfill, and two new tickets

**Status:** IN PROGRESS — written incrementally as each leg completes. If it ends mid-section,
that leg did not finish.

**Branch:** `feat/lum-0119-speaker-harness`, HEAD `cb3637d`. `main` is `95b44b8`; HEAD is 24
commits ahead and **nothing in this arc has merged**. Git used **read-only** throughout — no
`stash`/`checkout`/`reset`/`commit`/`clean`/`restore`/`switch`/`push`. `~/.lumen` was never
written to and `scripts/decrypt-recording.mjs` was **read, never run**.

**Predecessor task:** the agent that owned this work was killed at the exact moment it said
"Now let me file the GitHub issues for both tickets". `LUM-0175` and `LUM-0176` existed as
ticket files carrying `**Issue:** #TBD`.

**Writable scope honoured:** `docs/project/tickets/**`, `docs/project/status-board.md`,
`docs/project/handoffs/session9/**`, `docs/project/handoffs/agent-findings-2026-07-28.md`,
and GitHub. Nothing under `apps/` was touched (two other workstreams are editing there).

---

## 0. Baseline measured at start

| gate | result |
| --- | --- |
| `node scripts/check-ticket-issues.mjs` | **5 NEW violations** — LUM-0171, 0172, 0173, 0175, 0176; 168 baselined |
| `node scripts/check-ticket-status.mjs` | `OK — 173 tickets checked, no new unbacked status claims.` / **101 known baselined** |
| ticket files on disk | 173 |
| highest id | `LUM-0176` → next free is **`LUM-0177`** |

`docs/project/ticket-issue-baseline.json` carries 168 entries and its own note says
*"Tickets numbered LUM-0171 and above are deliberately EXCLUDED: they were in flight when the
guard was written and must comply."* So all five NEW violations are in scope for this round.

`docs/project/ticket-status-baseline.json` carries **102** entries while the guard reports
**101** known — the baseline has already shrunk by one, which is the allowed direction.

---

## 1. Findings that contradict the brief — read these first

### 1.1 `LUM-0174` has no ticket file at all (not mentioned in the brief)

`LUM-0175`'s `**Related:**` line cites *"LUM-0174 (the same honesty class on the Pulse
capture-status region)"*, and `session8/W34-pulse-capture-truth.md` references it. There is **no
`docs/project/tickets/*/LUM-0174-*.md`** and **no GitHub issue naming LUM-0174**. The id is
referenced but was never created. It is a gap in the numbering, not a ticket I may invent — see
§5. Not filed silently.

### 1.2 Task 4's premise is substantially wrong — the mode half is already fixed

The brief states `scripts/decrypt-recording.mjs` "writes plaintext meeting audio into
`~/.lumen/recordings/`, undoing the 0600 sealing work done under LUM-0148/LUM-0166", and that
the sealing work is "a shipped, verified fix that this script silently reverses". Read against
the actual files, three parts of that are not true:

1. **The script already writes at 0600.** `scripts/decrypt-recording.mjs:85-86`:
   ```js
   writeFileSync(outPath, plaintext, { mode: 0o600 });
   chmodSync(outPath, 0o600);
   ```
   with a `LUM-0148` comment at `:77-84` explaining exactly this exposure and why `mode` is
   passed to `open(2)` rather than chmod'ed after.
2. **It did not slip past LUM-0148 — LUM-0148 fixed it on purpose.** That ticket carries the
   checked criterion *"`scripts/decrypt-recording.mjs` writes its plaintext at 0600 and warns.
   (exercised end-to-end against an isolated fake `$HOME`)"*.
3. **The sweep explicitly anticipates this script's output.**
   `apps/desktop/src-tauri/src/crypto/mod.rs:460-470` has a dedicated branch for a `.wav` that
   has a `.wav.enc` sibling, whose comment names `scripts/decrypt-recording.mjs` by path, keeps
   its bytes, and tightens it to 0600 (`report.secured_redundant`). Far from being reversed, the
   script's output is a case the sealing work handles by name.

**Also wrong: "shipped, verified".** `LUM-0148` is **In Progress**, not Done, and
`sweep_orphaned_plaintext_recordings` does **not exist on `main`** (`git show
main:apps/desktop/src-tauri/src/crypto/mod.rs | grep -c` → `0`). On `main` the script is still
`writeFileSync(outPath, plaintext);` — the 0644 version. The fix is real but unmerged, like
everything else in this arc.

There **is** a genuine residual defect here, and it is a different one — the plaintext is never
deleted, and unlike `~/.lumen/tmp` it is unbounded. Ticket filed on that, honestly scoped. See §4.

### 1.3 Task 3's premise is correct, and the numbers are now exact

Verified independently rather than restated. See §3.

---

## 2. Issues filed and the board sync — DONE

| ticket | issue | board item | Status / Lumen Status | Priority | Track | Type | labels |
| --- | --- | --- | --- | --- | --- | --- | --- |
| LUM-0175 | **#231** *(new)* | `PVTI_…zg0hUpA` | In Progress | P2 | desktop-quality | Bug | `P2`, `track:desktop-quality`, `type:quality` |
| LUM-0176 | **#232** *(new)* | `PVTI_…zg0hUs4` | In Progress | P2 | desktop-quality | Bug | `P2`, `track:desktop-quality`, `type:quality` |
| LUM-0171 | #228 *(existed)* | `PVTI_…zg0hU1w` | In Progress | P1 | desktop-quality | Bug | unchanged |
| LUM-0172 | #229 *(existed)* | `PVTI_…zg0hU_A` | In Progress | P2 | desktop-quality | Bug | unchanged |
| LUM-0173 | #230 *(existed)* | `PVTI_…zg0hVEk` | In Progress | P2 | desktop-quality | Bug | unchanged |

**Every ticket in this arc stays `In Progress`.** LUM-0147's guard requires a ticket's commit to
be an ancestor of `main` before `In Review`; `main` is `95b44b8` and nothing here has merged. No
ticket's status was moved.

### Extra gap found and closed: #228/#229/#230 were not on the board at all

The brief described task 2 as a two-line fix — add the `**Issue:**` field. The issues existed,
but `gh project item-list 2` showed **none of the three was a board item**. PROCESS.md §2 requires
both ("record the number… **then** add the issue to the Lumen Redesign board and populate every
field"), so all three were added with the full field set, not just the field written back.

### How the bodies were rendered, and the one deviation

`scripts/render-issue-body.mjs` is the required renderer and was used. It has a real limitation
worth knowing: `context` is `problem.split('\n\n')[0]`, i.e. **the first paragraph of Problem
only**. For LUM-0175 that paragraph ends `"…empty state says:"` — the colon dangles and the
latency table that is the entire evidence is dropped. The published bodies therefore use the
renderer output as the spine plus an injected `### Problem` section carrying the full Problem
text (wrapper: `<scratchpad>/mkbody.mjs`). Nothing else was altered. Existing issues (e.g. #230)
show the same truncation, so this is a renderer defect the whole board inherits — noted in §6.

The renderer's default branch argument is `redesign/phase-2`; the footer links were rendered
against `feat/lum-0119-speaker-harness` instead, which is the branch these tickets actually live
on.

### Scrubbing actually applied

`mkbody.mjs` runs a **refusal** pass (exit 2, publishes nothing) over the composed body for:
meeting/session UUIDs, absolute `/Users/…` paths, `sk-…` vendor keys, JWTs, `Bearer …` tokens,
and email addresses. Both bodies passed **clean with zero hits**, so no redaction was needed —
the two tickets were already free of meeting content. That is the honest result: *the scan found
nothing to remove*, not *"scrubbed N items"*.

Checked and deliberately **kept**, because none of it is meeting content:
- `p50 = 7.1 s`, `n = 179 sessions`, and the latency percentile table — aggregate statistics over
  the owner's corpus, no per-meeting identifier.
- The phrase "the owner's own store" — no path, no id.
- Repo-relative paths (`apps/desktop/src/...`, `docs/project/handoffs/...`) and vendor names
  Lumen integrates with (Tauri) — PROCESS.md §2 explicitly permits these.

`LUM-0176`'s body contains `⌘.`/`⌘⇧P` accelerators and the `stray` grep note; nothing sensitive.

---

## 3. LUM-0177 — the status guard's skipped 24, verified rather than restated

The brief handed this over as raw evidence to check. **It is correct, and the numbers are now
exact.** Method: import the guard's own exported `parseTicketFile` / `evaluate` / `parseStatusBoard`
and run them over the real ticket tree, so the finding is measured with the guard's own code rather
than a re-implementation of it.

### Mechanism

`scripts/check-ticket-status.mjs:73`

```js
const id = /^#\s*(LUM-\d{4})/m.exec(text)?.[1] ?? null;
```

then `:139` `if (!ticket.id) continue;`. The loader at `:224` calls `parseTicketFile(readFileSync(path))`
**without passing the path**, so there is no fallback available even in principle.

### Count — 24, exactly as stated

24 of 173 ticket files parse to `id === null`: **`LUM-0001` … `LUM-0024`**, the complete original
ticket set, across all four track directories. Their H1s are `# LUM — Title`.

Of the 24, **22 claim a status the guard exists to challenge, and not one has a `**Landed:**`
field**: 17 `Done` (0001–0009, 0011, 0012, 0014, 0015, 0016, 0020, 0023, 0024) and 5 `In Review`
(0010, 0017, 0018, 0021, 0022). Only 0013 and 0019 are legitimately exempt at `In Progress`.

### The consequence for the invariant — measured both ways

| id reader | total violations | breakdown |
|---|---:|---|
| current (H1 only) | **101** | 62 `missing-landed`, 39 `status-mismatch` |
| with a filename fallback | **124** | 84 `missing-landed`, 40 `status-mismatch` |

Against the current baseline, the fallback introduces **23 violations that are not baselined**
(22 `missing-landed` + `LUM-0023:status-mismatch`). CI goes red. **This is why the ticket carries
the fix-in-place prohibition as an explicit implementation constraint** — the brief's instruction
is arithmetically justified, not merely cautious.

### One correction to the framing

The brief says the guard "reports success". Precisely, it prints
`OK — 173 tickets checked, no new unbacked status claims.` The misleading word is **"checked"** —
149 were checked and 24 were never identified. The ticket's acceptance criteria make that
distinction explicit rather than only fixing the parse.

### Not a discovery — a known asymmetry left in one place

`render-issue-body.mjs:23-25` and `check-ticket-issues.mjs:76-80` both already document the
`# LUM — Title` problem, and the latter takes a `fallbackId` parameter for it. Two of the three
id-parsing scripts handle it. The one that does not is the one gating CI.

### Baseline note worth carrying forward

`ticket-status-baseline.json` pins **102** keys while only **101** fire — it has already shrunk by
one, which is the permitted direction. "101 baselined / 0 new" is the guard's *report*, not the
file's length.

---

## 4. LUM-0178 — what the decrypt-recording defect actually is

Filed on the residual that survives §1.2, not on the framing it was handed under. The orchestrator
accepted the correction mid-round and instructed that the ticket be scoped to what was found.

**Destination, quoted** — `scripts/decrypt-recording.mjs:73-75` writes next to its input, so run as
its own header documents it, the output lands inside `~/.lumen/recordings/<meeting>/`:

```js
let outPath = encPath;
if (extname(outPath) === '.enc') outPath = outPath.slice(0, -4);
if (extname(outPath) !== '.wav') outPath = `${outPath}.wav`;
```

**Mode, quoted** — `:85-86`, already 0600 at `open(2)`:

```js
writeFileSync(outPath, plaintext, { mode: 0o600 });
chmodSync(outPath, 0o600);
```

Mode semantics confirmed empirically **in the scratchpad, not in `~/.lumen`**: under the ambient
`umask 022`, a no-mode `writeFileSync` yields `644` and `{mode: 0o600}` yields `600`.

**The real residual:** the plaintext is never deleted, and the sweep is what makes that permanent —
`crypto/mod.rs:466-470` `secured_redundant` deliberately keeps the bytes and only tightens the
mode. LUM-0148 bounded `~/.lumen/tmp` (its banner measured **123 plaintext WAVs / 7.9 GiB / 73
meetings / oldest 9 days**); `~/.lumen/recordings/` has no equivalent bound. Same artifact class,
same data root, one swept and one not.

**Merge state, which is the part most likely to be misread later:** `git show
main:scripts/decrypt-recording.mjs` still has `writeFileSync(outPath, plaintext);`, and
`git show main:apps/desktop/src-tauri/src/crypto/mod.rs | grep -c sweep_orphaned_plaintext_recordings`
→ **0**. The fix is real and unmerged. Severity **P2**, not P0: 0600 means this is not a
cross-account exposure, which is what LUM-0148's P0 was for.

**The script was read, never executed.**

---

## 5. LUM-0174 — the id that had no ticket, and the authorisation to create it

Reported in §1.1 rather than filed silently, per the brief's instruction not to invent tickets.
The **product-owner-orchestrator then authorised creating it** in-session, on three grounds: the
defect is independently measured (`session8/W34-pulse-capture-truth.md` — native reproduction, the
log line, three before-screenshots, five root causes at file:line), the fix is real and audited
7-of-7 (`session9/W40-pulse-honest-state.md`), and the id is already load-bearing (LUM-0175's
`**Related:**` line and production comments reference it), so leaving it dangling was worse than
filing it.

Filed at **P0** — during a live, unrepeatable meeting the product asserted it was working while
the backend had refused to caption at all.

**Recorded honestly in the ticket:** W40 §3–§5 (evidence, screenshots, owner-data isolation) were
**still unfilled** when this was written — a live QA agent was capturing them. The ticket says so,
and says the fix is not to be treated as verified until they land.

---

## 6. What I found that contradicts or extends the brief

1. **`LUM-0174` had no ticket file.** Not in the brief. Now filed (§5) under explicit
   authorisation, not invented.
2. **Task 4's premise did not survive reading the file** (§1.2). The 0600 fix exists, LUM-0148 did
   it deliberately, and the sweep handles the script's output by name. Ticket rescoped.
3. **"The sealing work is a shipped, verified fix" is wrong on "shipped".** LUM-0148 is
   `In Progress` and `sweep_orphaned_plaintext_recordings` does not exist on `main`.
4. **Task 2 was not a two-line fix.** #228/#229/#230 existed but were **not on the board at all**.
   PROCESS.md §2 requires both; all three were added with the full field set.
5. **The `**Issue:**` gap is nearly universal, and the baseline overstates the danger.**
   Cross-referencing all 173 tickets against all 176 issues by title: **171 of 173 tickets already
   had a real GitHub issue** — only LUM-0175 and LUM-0176 genuinely had none. And **not one ticket
   file carried the `**Issue:**` field** before this round. So the guard's 168 baselined
   `missing-issue` entries are overwhelmingly *bookkeeping gaps*, not missing issues. The 16-ticket
   catch-up the guard's docblock describes did happen — LUM-0073/0096–0117 map to #212–#227.
   **Recommended as a separate mechanical pass, deliberately not done here:** back-filling the
   field into ~166 files while two other workstreams are editing is the kind of wide, low-value
   diff that causes conflicts. Every number is verified by title match and is in
   `<scratchpad>/issues.tsv` if someone wants to do it.
6. **`LUM-0179` recurs, and I re-confirmed it against a later process than the one reported**
   (§7).
7. **The required renderer truncates.** `render-issue-body.mjs` keeps only the first paragraph of
   `## Problem` as `Context`, so evidence tables are dropped and some bodies end on a dangling
   colon; `Related` is likewise cut at the first newline. Existing issues show the same damage.
   Worked around here (§2) rather than fixed — `scripts/` is outside this round's writable scope.
   **Worth its own ticket.**

---

## 7. LUM-0179 — independent re-confirmation

Filed at the orchestrator's request from evidence it persisted in
`agent-findings-2026-07-28.md`. I did not take it on trust:

- **Mechanism confirmed from source.** `runtime_paths.rs::lumen_data_dir()` resolves replay quartet
  → `is_test_process()` → `normal_lumen_data_dir()`. A `tauri dev` child is neither of the first
  two, so it gets the real root. Correct behaviour for a developer; a hazard only because the
  *trigger* is an agent's file write.
- **Re-confirmed live, read-only, and it recurs.** PID 30101 is still the owner's `tauri dev`
  (started 10:54:41). Its child at the time of writing was **PID 47735, started 18:15:31**, from a
  binary rebuilt at **18:15:34** — a *different, later* process than the PID 22123/18:06:40 in the
  original report. Checked by name only, with the value redacted: **0** `LUMEN_TEST_*` variables,
  real `HOME`.

**No owner process was killed, signalled, or reconfigured, and `~/.lumen` was never written.** The
ticket carries that as an explicit constraint on the remedy and lists four candidates without
choosing one.

---

## 8. Final state — every gate re-run after all edits

| gate | result |
| --- | --- |
| `node scripts/check-ticket-issues.mjs` | `OK — 177 tickets checked, every new one names its issue.` — 168 baselined, **0 new** |
| `node scripts/check-ticket-issues.mjs --verify-remote` | same — every recorded number points at an issue whose **title carries the matching ticket id** |
| `node scripts/check-ticket-status.mjs` | `OK — 177 tickets checked, no new unbacked status claims.` — **101 baselined, 0 new** (invariant intact) |
| board section vs ticket file, all 9 | all `In Progress` on both sides — no `status-mismatch` |
| GitHub board fields, all 9 | Status, Lumen Status, Priority, Track, Ticket ID, Type all populated; 3 labels each |

**No ticket's status was moved.** Everything in this arc stays `In Progress`, per LUM-0147: `main`
is `95b44b8` and nothing here is an ancestor of it.

### Files written by this round

- `docs/project/tickets/desktop-quality/LUM-0174-pulse-asserts-live-captions-are-coming-after-the-backend-refused-them.md` (new)
- `docs/project/tickets/operations/LUM-0177-ticket-status-guard-silently-skips-24-tickets.md` (new)
- `docs/project/tickets/desktop-quality/LUM-0178-decrypt-recording-leaves-an-unbounded-plaintext-copy-in-the-recordings-root.md` (new)
- `docs/project/tickets/operations/LUM-0179-agent-rust-edits-hot-restart-the-owners-live-app-against-real-data.md` (new)
- `LUM-0171`, `LUM-0172`, `LUM-0173` — one `**Issue:**` line each, nothing else
- `LUM-0175`, `LUM-0176` — `#TBD` → the real number
- `docs/project/status-board.md` — 9 rows added to `## In Progress`, nothing else changed
- this file, and a summary appended to `docs/project/handoffs/agent-findings-2026-07-28.md`

Nothing under `apps/` was touched. No git state-changing command was run.

### Open follow-ups nobody owns yet

- Back-fill `**Issue:**` into the ~166 tickets that have an issue but no field (§6.5); the baseline
  should shrink toward 0 as it happens.
- File a ticket for the renderer truncation (§6.7).
- Triage the 22 `Done`/`In Review` claims LUM-0177 will make visible — filing LUM-0177 does not
  resolve them.
