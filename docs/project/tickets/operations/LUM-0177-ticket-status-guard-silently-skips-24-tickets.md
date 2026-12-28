# LUM-0177 — The ticket-status guard silently skips 24 tickets, so its 24 oldest subjects can claim Done unchallenged

**Status:** In Progress
**Track:** operations
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-07-29
**Issue:** #233
**Landed:**
**Related:** LUM-0147 (the guard this ticket is about), LUM-0024 (project-management enforcement),
`docs/project/handoffs/session9/W41-issues-and-tickets.md` §3

## Problem

`scripts/check-ticket-status.mjs` reads a ticket's id from its **H1 only**
(`:73`, `const id = /^#\s*(LUM-\d{4})/m.exec(text)?.[1] ?? null;`) and then drops any ticket whose
id came back null (`:139`, `if (!ticket.id) continue;`). The 24 oldest ticket files are titled
`# LUM — Title` with the number stripped from the heading, so **the guard never evaluates them at
all** — and it reports success while doing it.

Measured on the working tree at HEAD `99bb6c7`, by re-running the guard's own exported
`parseTicketFile`/`evaluate` over the real ticket directory:

| | |
|---|---|
| ticket files on disk | 173 |
| files where the guard's id parse returns `null` | **24** |
| which files | exactly `LUM-0001` … `LUM-0024` — the complete original ticket set, across all four tracks |

Of those 24, **22 claim a status that the guard exists to challenge** and **none carries a
`**Landed:**` field at all**:

| claimed status | count | tickets |
|---|---:|---|
| `Done` | 17 | 0001–0009, 0011, 0012, 0014, 0015, 0016, 0020, 0023, 0024 |
| `In Review` | 5 | 0010, 0017, 0018, 0021, 0022 |
| `In Progress` (legitimately exempt) | 2 | 0013, 0019 |

So the exact failure LUM-0147 was written to stop — *"a ticket marked done-but-unshipped let the
defect reach a real meeting"* — is unguarded for the 24 tickets most likely to have drifted,
because they are the oldest. The guard is not merely silent about them; it prints
`OK — 173 tickets checked, no new unbacked status claims.`, which reads as *173 tickets passed*
when it means *149 passed and 24 were never looked at*.

**This is a known-and-recorded asymmetry, not a discovery.** `scripts/render-issue-body.mjs:23-25`
already says *"LUM id comes from the FILENAME — some older tickets have `# LUM — Title` with the
number stripped from the H1"*, and `scripts/check-ticket-issues.mjs:76-80` says the same and takes
a `fallbackId` parameter for exactly this reason. Two of the three scripts that parse ticket ids
handle this; the third does not, and it is the one whose output gates CI.

## Goals

- The status guard evaluates every ticket file, or says out loud how many it skipped.
- The `101 baselined / 0 new` invariant stays meaningful while that happens.

## Non-goals

- Retitling the 24 tickets. PROCESS.md §5 says ids are stable; rewriting 24 H1s to satisfy a
  parser is fixing the data to fit the tool.
- Deciding whether those 22 status claims are *correct*. This ticket makes them **visible**;
  triaging them is separate work.

## User stories

- As a maintainer reading a green CI run, I want "173 tickets checked" to mean 173 tickets were
  actually checked, so that a green guard is evidence rather than decoration.

## Scope

### In scope

- `scripts/check-ticket-status.mjs` — the id read at `:73` and the skip at `:139`.
- A re-baseline of `docs/project/ticket-status-baseline.json`, performed as its own step.
- A test that pins the behaviour so the skip cannot silently return.

### Out of scope

- `scripts/check-ticket-issues.mjs` (already correct — it passes `fallbackId`).
- Changing any ticket's status, or adding `**Landed:**` values to the 24.

## Implementation plan

### ⚠ Implementation constraint — this may NOT be fixed in place

**Changing the id reader without re-baselining in the same change is forbidden.** It is not a
one-line fix, and the reason is arithmetic rather than caution. Simulated by running the guard's
own `evaluate()` over the real tree with and without a filename fallback:

| id reader | total violations | breakdown |
|---|---:|---|
| current (H1 only) | **101** | 62 `missing-landed`, 39 `status-mismatch` |
| with filename fallback | **124** | 84 `missing-landed`, 40 `status-mismatch` |

`docs/project/ticket-status-baseline.json` pins 102 keys, of which 101 currently fire — so the
guard reports `101 known / 0 new`. Adding the fallback introduces **23 violations that are not in
the baseline**:

```
LUM-0001..0009, 0010, 0011, 0012, 0014, 0015, 0016, 0017, 0018, 0020, 0021, 0022,
0023, 0024   [missing-landed]      (22)
LUM-0023                            [status-mismatch]   (1)
```

CI turns red immediately, and **every other gate in this arc is measured against
`101 baselined / 0 new`**. A change that moves that number silently invalidates the comparison
every other ticket's verification section relies on.

The fix must therefore be **two deliberate steps, in this order**:

1. **Step 1 — reveal.** Change the id read in `check-ticket-status.mjs` to fall back to the
   filename (mirroring `check-ticket-issues.mjs:81-91`, which already takes `fallbackId`, and
   `render-issue-body.mjs:25`). In the same change, make the skip **loud**: count tickets whose id
   could not be resolved from either source and print the count, so a future regression of this
   class cannot be silent.
2. **Step 2 — re-baseline, as its own commit.** Run `--update-baseline`, and record in the commit
   message and in this ticket that the count moved `101 → 124` and **why** — that the 23 new
   entries are pre-existing unbacked claims newly made visible, not new drift. A baseline that
   grows must be explained, since its own note says *"This list may shrink, never grow"*; this is
   the one legitimate exception and it needs to be written down as such, or the next reader will
   correctly treat it as a process violation.

Do not fold the two steps into one commit. The point of the split is that the number change is
attributable to a decision rather than to a side effect.

## Data model / migrations

None.

## Acceptance criteria

- [ ] `check-ticket-status.mjs` resolves a ticket id from the filename when the H1 does not carry
      one, matching the two sibling scripts.
- [ ] The guard reports how many ticket files it could not identify at all (expected: 0).
- [ ] The summary line distinguishes *checked* from *present* — `OK — N tickets checked` is only
      printed when N equals the number of ticket files found.
- [ ] The baseline is re-pinned in a **separate** commit whose message states the old and new
      counts and the reason.
- [ ] This ticket records the post-fix number, so `101` is not silently replaced by `124` in
      readers' heads.
- [ ] A unit test covers a ticket file whose H1 is `# LUM — Title`, asserting it is evaluated
      rather than skipped.
- [ ] No ticket's `**Status:**` or `**Landed:**` field is edited as part of this work.

## Verification

- [ ] `node scripts/check-ticket-status.mjs --report` before and after, with both totals recorded.
- [ ] The unit test above, read from the `test result:` / summary line rather than the shell exit
      code.
- [ ] Confirm `check-ticket-issues.mjs` still reports `0 new` after the change (it parses ids
      independently and must not be perturbed).

## Risks / edge cases

- **The 23 newly-visible violations are real, not artefacts.** They are tickets at `Done`/`In
  Review` with no commit reference in a repo where nothing in this arc has merged. Baselining them
  is the honest short-term move — it preserves the ratchet — but it must not be mistaken for
  resolving them. Each deserves triage under separate tickets.
- **A filename fallback trusts the filename.** A misnamed file would attribute violations to the
  wrong id. Every current file matches `^LUM-\d{4}` by the loader's own regex (`:124`), so the risk
  is bounded, but the fallback should not silently invent an id where the filename lacks one.
- Retitling the 24 H1s would also make the guard see them — and is rejected above. It would edit
  24 historical tickets to accommodate a parser, and would leave the parser still able to skip the
  next file that trips it.

## Notes / updates

- 2026-07-29 (W41) — Filed. Count and mechanism verified independently of the report that prompted
  it, by importing the guard's own `parseTicketFile`/`evaluate` and running them over the real
  ticket tree; the 24/101/124/23 figures above are from that run, not restated. Method in
  `docs/project/handoffs/session9/W41-issues-and-tickets.md` §3.
