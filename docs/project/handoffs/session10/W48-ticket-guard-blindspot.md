# W48 — the ticket-status guard was blind to its 24 oldest tickets

**Status: DONE.** Fix, failing-test proof, and re-pinned baseline all landed in the
working tree. Nothing committed (read-only git per the session constraint).

Scope touched: `scripts/check-ticket-status.mjs`, `scripts/check-ticket-status.test.mjs`,
`docs/project/ticket-status-baseline.json`. No Rust, no ticket `Status` fields, no git
state changes.

## Headline

| | Before | After |
| --- | --- | --- |
| Ticket files listed | 177 | 177 |
| Tickets actually **evaluated** | **153** | **177** |
| Violations the guard could see | **101** | **124** |
| Baseline entries pinned | 102 (101 live + 1 orphan) | **124** |
| Guard's own summary line | `OK — 177 tickets checked` | `OK — 177 tickets evaluated` |
| NEW (unbaselined) violations | 0 | 0 |

**The +23 are newly VISIBLE, not newly introduced. Proof is below and is exact.**

> **Corpus drift.** All counts above were measured at ~18:5x on 2026-07-29, when 177
> ticket files existed. Concurrent agents are adding tickets: by 19:02 a compliant
> LUM-0180 (`Todo`, H1 carries its id) brought the count to **178 evaluated / 0 new
> violations**. The denominator moves; the 24-file blind spot and the 23-entry baseline
> delta do not, because both are fixed properties of LUM-0001..LUM-0024.

## The defect

`scripts/check-ticket-status.mjs` resolved a ticket's id from its H1 only:

```js
const id = /^#\s*(LUM-\d{4})/m.exec(text)?.[1] ?? null;
```

`evaluate()` then dropped anything unidentified — `if (!ticket.id) continue;` —
*silently*. The 24 oldest ticket files are titled `# LUM — Title` with the number
stripped, so the guard never evaluated them.

The concealment was the second half of the bug: the success line printed
`tickets.length`, the count of files **listed**, not tickets **evaluated**. So a guard
covering 153 of 177 tickets reported "177 tickets checked" and exited 0. This is the
LUM-0138 failure class reproduced inside the tool built to prevent it — a claim nobody
checked, reported as checked.

## Measurements (tier: direct measurement over the real ticket corpus)

Independently re-derived rather than taken from the brief:

- 178 `.md` under `docs/project/tickets`; 177 match the guard's `^LUM-\d{4}.*\.md$`
  filter (`README.md` is the odd one out).
- 24 files whose H1 lacks `LUM-####` — **exactly LUM-0001..LUM-0024, no gaps**.
- Of those 24, **22 claim a status the guard challenges** (`Done` or `In Review`). The
  two that do not are LUM-0013 and LUM-0019, both `In Progress`, correctly exempt.
- **0 of the 24 carry a `**Landed:**` field** (`grep -lE '^\s*\*\*Landed:\*\*'` → 0
  files). The field is absent, not malformed.

### Confounds checked before accepting the mechanism

- **Could the filename id disagree with the H1 id and so relabel a ticket?** Scanned all
  177 files for filename-vs-H1 disagreement: **zero mismatches**. The fallback is purely
  additive on current data. Precedence is pinned by a test regardless.
- **Are the newly-visible violations a board artifact?** No. 21 of 23 report `Done/Done`
  or `In Review/In Review` — the ticket file *and* the board section independently
  assert the strong status. Only LUM-0023 is a `Done`-vs-`Todo` disagreement.
- **Was the baseline really "101"?** No — and the brief was wrong here. The file held
  **102** entries while the guard reported **101** known, because `known` counts *current
  violations that are baselined*, not baseline rows. One row,
  `LUM-0060:missing-landed`, was orphaned (pinned but no longer violating). A ratchet
  regeneration correctly drops it.
- **Independent corroboration of 177.** The sibling guard `scripts/check-ticket-issues.mjs`
  **already had a filename fallback** and has always reported `177 tickets checked`.
  `check-ticket-status.mjs` was the outlier, and 153 was the anomaly.

## The fix

Filename fallback for the id, H1 keeping precedence — the same approach
`check-ticket-issues.mjs` already used, so the two guards now agree:

```js
const id = /^#\s*(LUM-\d{4})/m.exec(text)?.[1] ?? idFromFilename(filePath);
```

`idFromFilename` matches the **basename only** (anchored), so a directory named
`LUM-0001-epic/` cannot lend its id to files beneath it.

Two supporting changes:

- The summary line now reports tickets **evaluated**, not files listed.
- A `WARNING` block names any file the guard could not identify. Since
  `listTicketFiles` only selects `LUM-####*.md`, `idFromFilename` now always succeeds
  and this list is provably empty — it is a tripwire against the selection and the id
  drifting apart again.
- The generated baseline `note` records the W48 widening in the artifact itself, so the
  count jump is self-explaining to whoever reads the file next.

## Proof the test fails without the fix

Three new tests. Proven by building two copies in the scratchpad that differ by **exactly
one line**, with a control run so copy machinery cannot masquerade as a real failure:

```
diff control vs reverted  ->  94c94 only:
<   const id = /^#\s*(LUM-\d{4})/m.exec(text)?.[1] ?? idFromFilename(filePath);
>   const id = /^#\s*(LUM-\d{4})/m.exec(text)?.[1] ?? null;

CONTROL  (fix present):  ℹ tests 34  ℹ pass 34  ℹ fail 0
REVERTED (fix undone) :  ℹ tests 34  ℹ pass 31  ℹ fail 3
```

The three that fail when reverted:

1. `a ticket id is recovered from the filename when the H1 omits the number` —
   `null !== 'LUM-0001'`.
2. `a numberless-H1 ticket is evaluated, not silently skipped` — violation count
   `actual: 0, expected: 1`. This is the *consequence* test: the cause alone is not
   enough, the point is that `evaluate()` skipped them.
3. `every ticket file the guard selects resolves an id — no silent skips` — the corpus
   test, which fails listing the real skipped files. It walks the same
   `listTicketFiles(TICKETS_DIR)` that `main()` uses, so it cannot pass by testing a
   re-implementation. **This is the test that would have caught the defect originally**;
   the pure-string unit tests never could, because they never touch the 24 real files.

Extra confirmation: the reverted guard, with the new coverage reporting still in place,
prints `WARNING — 24 ticket file(s) carry no LUM id and were NOT evaluated` — the count
of 24 re-derived from inside the guard itself.

## Baseline movement — explicit, not silent

```
baseline @HEAD entries : 102
baseline now  entries  : 124
added                  : 23
removed                : 1  ["LUM-0060:missing-landed"]   <- stale orphan, ratchet shrinking

ADDED outside LUM-0001..LUM-0024 : 0
ADDED inside  LUM-0001..LUM-0024 : 23   (22 distinct tickets; LUM-0023 contributes 2)
```

Arithmetic closes two independent ways: `101 live + 23 newly visible = 124`, and
`102 file rows − 1 orphan + 23 = 124`.

Every added key is `LUM-0001..LUM-0024`. **Zero** additions outside that range. These
violations existed before this change; the guard simply could not see them.

### What `missing-landed` does and does not mean

For LUM-0001..LUM-0024 the violation is almost entirely `missing-landed`, which means
**the ticket names no commit** — *not* that the work never shipped. These are the oldest
tickets in the project and much of that code plausibly did land; they predate the
`**Landed:**` convention LUM-0147 introduced. The guard is reporting an *unfalsifiable*
claim, not a proven-false one. Resolving them means adding the commit reference, **not**
changing the status.

**I could not measure which of the 24 actually landed.** Doing so means mapping each
ticket to commits by hand, and nothing in the repo records that association — the
tickets have no commit trail and the commit messages do not cite these ids. Naming the
commits is the ticket owner's call. What would settle it: the owner (or a pass over
`git log` per ticket area) filling in `**Landed:**`, after which the baseline shrinks.

No ticket's `Status` field was changed. Nothing in this arc has merged to `main`, so
every ticket in it correctly stays `In Progress`.

## Verification run (all read-only, no ports bound, no servers started)

```
node --test scripts/check-ticket-status.test.mjs   ->  ℹ tests 34  ℹ pass 34  ℹ fail 0
node --test scripts/check-ticket-issues.test.mjs   ->  ℹ tests 19  ℹ pass 19  ℹ fail 0   (sibling unaffected)
node scripts/check-ticket-status.mjs               ->  OK — 177 tickets evaluated, no new unbacked status claims.
node scripts/check-ticket-status.mjs --update-baseline -> baseline updated: 124 known violations
```

Evidence tier: this is a repo-corpus check, the strongest tier available for this
defect — the "real user data" here *is* the 177 ticket files, and the corpus test asserts
against them directly rather than against fixtures.

CI wiring confirmed unchanged in shape — `.github/workflows/pr.yml:37-38` runs the test
file by name and then the guard; neither greps the summary text, so the reworded `OK`
line is safe.

## Two things the next person needs to know

1. **A transient NEW violation appeared mid-session and resolved itself.** At 18:59:48
   another agent flipped `LUM-0146`'s ticket file to `In Progress` while the board still
   read `Todo`; the guard correctly reported
   `LUM-0146 [status-mismatch]` as NEW. At 19:00:31 that agent updated the board and the
   guard went green again. **I deliberately did not re-baseline during that window** —
   absorbing a live inconsistency into the "known" bucket is exactly the laundering this
   guard exists to stop. If CI shows a `status-mismatch` for a ticket someone is actively
   editing, fix the board or the ticket; do not re-pin the baseline.
2. **`scripts/check-ticket-issues.mjs` has a latent variant of a related bug.** Its
   fallback matches `String(fallbackId).match(/LUM-\d{4}/)` — unanchored, over the whole
   path — and its call site passes the full path. A ticket directory named `LUM-0001-.../`
   would poison every file inside it. Currently latent: the only subdirectories are
   `cloud-platform`, `dashboard-landing`, `desktop-quality`, `operations`, `cloud`. Not
   fixed here (out of scope); `check-ticket-status.mjs` uses the anchored basename form
   and has a test pinning it.
