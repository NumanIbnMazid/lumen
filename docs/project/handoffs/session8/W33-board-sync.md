# W33 board sync — local tickets → GitHub Project "Lumen Redesign"

**Agent:** board-sync owner
**Date:** 2026-07-29
**Branch:** `feat/lum-0119-speaker-harness` @ `cb3637d2ecaf5386c9dfcc45e4f9dd88570bad49`
**Integration branch:** `main` @ `95b44b8969f7a45bbc4b36e363ed9c6082b39a6c`
**Ancestry (verified, `git merge-base --is-ancestor HEAD main`):** HEAD is **NOT** an ancestor of
`main`. Nothing on this branch has shipped.

Constraints honoured: read-only git only (`log`/`show`/`rev-parse`/`status`/`cat-file`/
`merge-base`); `~/.lumen` never touched; nothing committed.

---

## 1. Diff re-verification (independently recomputed, not taken on trust)

- Local ticket files: `docs/project/tickets/**/LUM-*.md` → **168 files, 168 distinct ids**.
- GitHub issues (`gh issue list --limit 400 --state all`): 157 issues, **154 carrying a LUM id**.

**Missing from GitHub (16)** — matches the brief exactly:
`LUM-0073, 0096, 0097, 0098, 0099, 0100, 0101, 0102, 0104, 0105, 0110, 0111, 0112, 0113, 0114, 0117`

**On GitHub with no local file (2):** `LUM-0040`, `LUM-0049` — investigated in §5.

## 2. Format decision (deviation from the brief, with reason)

The brief said to follow issues **#182/#183/#184**. Those do **not** match the format the brief
describes: #182 and #184 carry **no labels at all**, #183 carries only `bug`, and none of the three
carries an honesty banner. The format the brief actually describes — full canonical markdown +
honesty banner + one `P#` / one `track:*` / one `type:*` — is the one used by **#185–#211**.

**Decision:** follow **#185–#211**. This is also what the board instruction ("match how #185–#211
are set") requires, so the two halves of the brief agree once the stale reference is dropped.

`scripts/render-issue-body.mjs` was read and **rejected for this job**: it emits an *abbreviated*
body (Context / Scope / AC / Verification / Risks) and cannot produce the full canonical markdown,
the honesty banner, or any scrubbing. A one-off composer was used instead
(kept in scratchpad, not added to the repo).

## 3. Honesty banner — why it is NOT a copy of #185–#211

#185–#211 cover **this arc's** brand-new work, so their banner says *"No commit for LUM-#### is an
ancestor of `main`"*. Copying that onto these 16 would have been **false**, because these are
*older* tickets: **10 of the 16 have commits reachable from `main`.**

Verified per ticket with `git log main --grep=<id>`:

| Ticket | Status (verbatim) | Commits on `main` | Nature |
|---|---|---|---|
| LUM-0073 | Design (…D1–D4 pending) | 1 | docs only |
| LUM-0096 | In Progress — #1–#4 fixed; #5 remains | 2 | code (`74b9dd7`) |
| LUM-0097 | In Progress — … #4 DEFERRED | 2 | code (`140a7c1`) |
| LUM-0098 | In Progress — simulator landed | 1 | docs only |
| LUM-0099 | In Review | 1 | docs only |
| LUM-0100 | Done | 1 | code (`78cab2e`, confirmed ancestor of `main`) |
| LUM-0101 | In Progress | 4 | code |
| LUM-0102 | Fixed (loopdriver iter 62/63) | **0** | — |
| LUM-0104 | In Review | **0** | — |
| LUM-0105 | In Review | **0** | — |
| LUM-0110 | In Progress | **0** | — |
| LUM-0111 | Done | 2 | code |
| LUM-0112 | In Review | **0** | — |
| LUM-0113 | Done | 2 | code (merge #144) |
| LUM-0114 | Done | 3 | code (merge #145) |
| LUM-0117 | Done | **0** | — |

**None of the 16 carries a `Landed:` field**, so no status here is mechanically verifiable. The
banner therefore states, per ticket: the verbatim status; that no `Landed:` commit is named;
whether the guard's baseline already records it (only claimed when true — checked against
`docs/project/ticket-status-baseline.json`) or whether the status is genuinely exempt; the exact
commits on `main` mentioning the id, flagged **docs-only** where that is the case; and that the
working branch is not an ancestor of `main`.

Tickets whose status is **not** In Review/Done get the "exempt, and that is the honest case"
wording rather than a false "baselined" claim: `LUM-0073, 0096, 0097, 0101, 0102, 0110`.

Notable: **LUM-0102 says "Fixed" and LUM-0117 says "Done" with zero commits on `main`.** The word
"Fixed" is not in the guard's status vocabulary, so it slips past `check-ticket-status.mjs`
entirely — flagged in §7.

## 4. Scrub log (RULE 1 — applied BEFORE `gh issue create`, never after)

Method: a full manual read of all 16 files by a dedicated scanner agent, plus regex sweeps for
RFC-4122 UUIDs, `/Users/`, `/tmp/`, `~/`, `$HOME`, `Library/`, RFC-5322 emails, phone shapes,
URLs, every quoted span, participant/roster keywords, and a dedup of every capitalised token.
Then an automated **post-compose gate** that refuses to emit a body still matching a UUID, an
email, `/Users/`, `~/.lumen` or `~/Library`. All 16 passed the gate.

| Ticket | Scrubbed |
|---|---|
| LUM-0098 | 5 session UUIDs → `<meeting-a>`…`<meeting-e>`; external video id `lBVtvOpU80Q` → `<public-video-fixture>` |
| LUM-0101 | 1 session UUID → `<meeting-a>`; `/tmp/lumen-eval` → `<eval-output-dir>` |
| LUM-0114 | **real private meeting title `Egg Fund` → `dogfooding`** |
| other 13 | nothing found |

**Highest-severity catch: LUM-0114 line 201** referenced a genuine private meeting by name. Cross-
checked against `LUM-0118-speaker-attribution-terminal-convergence.md:13`, which carries the full
title `Egg Fund integration – pre-screen redirect` — confirming it is real meeting content and not
a placeholder. LUM-0118 is already public as an issue and still contains that title; see §7.

**Deliberately kept:**
- `Alice` / `Bob` in LUM-0101/LUM-0102 — canonical synthetic placeholders, which is exactly the
  "use a synthetic example" the rule asks for. Not real roster names.
- VoxConverse (`cqfmj.wav`, `fuzfh.wav`), AMI/QMSum, OpenSLR, Common Voice — public research
  corpora, not meeting content.
- `http://localhost:1440` in LUM-0105 — documented dev port.
- Vendor names Lumen integrates with (Speechmatics, Soniox, ElevenLabs, …) — explicitly allowed.

## 5. Issues created (16) — all on the board, all fields populated

| Ticket | Issue | Labels | Board Status | Track | Type |
|---|---|---|---|---|---|
| LUM-0073 | [#212](https://github.com/NumanIbnMazid/lumen/issues/212) | P0 / track:desktop-quality / type:design | In Progress | desktop-quality | Feature |
| LUM-0096 | [#213](https://github.com/NumanIbnMazid/lumen/issues/213) | P2 / track:desktop-quality / type:quality | In Progress | desktop-quality | Bug |
| LUM-0097 | [#214](https://github.com/NumanIbnMazid/lumen/issues/214) | P2 / track:desktop-quality / type:quality | In Progress | desktop-quality | Bug |
| LUM-0098 | [#215](https://github.com/NumanIbnMazid/lumen/issues/215) | P2 / track:desktop-quality / type:quality | Todo | desktop-quality | Bug |
| LUM-0099 | [#216](https://github.com/NumanIbnMazid/lumen/issues/216) | P1 / track:cloud-platform / type:quality | In Progress | cloud-platform | Bug |
| LUM-0100 | [#217](https://github.com/NumanIbnMazid/lumen/issues/217) | P2 / track:desktop-quality / type:quality | **Done** | desktop-quality | Bug |
| LUM-0101 | [#218](https://github.com/NumanIbnMazid/lumen/issues/218) | P1 / track:desktop-quality / type:quality | In Progress | desktop-quality | Research |
| LUM-0102 | [#219](https://github.com/NumanIbnMazid/lumen/issues/219) | P1 / track:desktop-quality / type:quality | In Progress | desktop-quality | Bug |
| LUM-0104 | [#220](https://github.com/NumanIbnMazid/lumen/issues/220) | P0 / track:cloud-platform / type:quality | In Progress | cloud-platform | Chore |
| LUM-0105 | [#221](https://github.com/NumanIbnMazid/lumen/issues/221) | P1 / track:dashboard-landing / type:quality | In Progress | dashboard-landing | Chore |
| LUM-0110 | [#222](https://github.com/NumanIbnMazid/lumen/issues/222) | P0 / track:cloud-platform / type:feature | In Progress | cloud-platform | Feature |
| LUM-0111 | [#223](https://github.com/NumanIbnMazid/lumen/issues/223) | P1 / track:desktop-quality / type:quality | In Progress | desktop-quality | Test |
| LUM-0112 | [#224](https://github.com/NumanIbnMazid/lumen/issues/224) | P0 / track:dashboard-landing / type:quality | In Progress | dashboard-landing | Chore |
| LUM-0113 | [#225](https://github.com/NumanIbnMazid/lumen/issues/225) | P1 / track:operations / type:quality | **Done** | operations | Chore |
| LUM-0114 | [#226](https://github.com/NumanIbnMazid/lumen/issues/226) | P0 / track:desktop-quality / type:feature | **Done** | desktop-quality | Feature |
| LUM-0117 | [#227](https://github.com/NumanIbnMazid/lumen/issues/227) | P0 / track:cloud-platform / type:quality | In Progress | cloud-platform | Bug |

Board = project **2, "Lumen Redesign"** (`PVT_kwHOAlEYuc4BcfbA`). Every item has Status,
Lumen Status, Priority, Track, Ticket ID and Type set — verified by re-reading
`gh project item-list` after the writes (16/16, `ALL FIELDS POPULATED`).

`LUM-0099`'s Track field reads `cloud (apps/api)`, for which no label exists; mapped to the
nearest real label `track:cloud-platform`.

### Board Status is capped where a shipped claim is unbacked (RULE 2)

Five tickets claim In Review/Done locally with **no commit on `main` implementing them**.
Setting the board to match would have been a shipped-status claim, so the board Status is
capped at **In Progress** and the issue body carries the ticket's verbatim status plus the
evidence. **No local file and no board row was edited** — the 101-violation baseline is
untouched.

| Ticket | Local claim | Board set to | Why |
|---|---|---|---|
| LUM-0099 | In Review | In Progress | only a `docs(board)` commit on `main` |
| LUM-0102 | "Fixed" | In Progress | zero commits on `main` |
| LUM-0104 | In Review | In Progress | zero commits on `main` |
| LUM-0105 | In Review | In Progress | zero commits on `main` |
| LUM-0111 | Done | In Progress | no implementation commit — both `main` commits mentioning it are *other* tickets' work referring to it in passing |
| LUM-0117 | Done | In Progress | zero commits on `main` |

Set to **Done** only where a merged commit clearly implements the ticket: LUM-0100
(`78cab2e`, confirmed ancestor of `main`), LUM-0113 (merged PR #144 from
`chore/lum-0113-close-ticket`), LUM-0114 (merged PR #145 from
`feat/lum-0114-summary-template-assistant-redesign`).

## 6. LUM-0040 / LUM-0049 — issues with no local file

**The rename/merge hypothesis is disproven. Both were deliberately deleted, and both
issues are already closed.** No action needed; nothing was closed or deleted by me.

| | LUM-0040 | LUM-0049 |
|---|---|---|
| Issue | [#80](https://github.com/NumanIbnMazid/lumen/issues/80) — "AI Loop Engineering and agent automation" | [#89](https://github.com/NumanIbnMazid/lumen/issues/89) — "Document run-log and state artifacts" |
| State | CLOSED, `NOT_PLANNED`, 2026-07-08 | CLOSED, `NOT_PLANNED`, 2026-07-08 |
| Closing comment | "Closed: devkit/AI-loop removed from the project (owner decision 2026-07-08)." | "Closed: devkit loop-run artifacts removed (owner decision 2026-07-08)." |
| File added | `bab6bbaa` 2026-07-05 | `5481c7df` 2026-07-05 |
| File removed | `24bb0408` 2026-07-08 | `24bb0408` 2026-07-08 |
| Status at deletion | In Review, P0, operations | In Review, P2 |

Both were removed by one commit, **`24bb0408cf42be9ee042131349e60a0ccd6246ef`** — "chore:
remove devkit / AI-loop from the project (owner decision)", 18 files, +8/−2101. Its message
names both ticket ids and both issue numbers. It is an ancestor of both `main` and HEAD.

Rename detection at 20% similarity with `--find-copies-harder` emits `D` for both paths and
**zero** `R`/`C` lines anywhere in the commit — there is no destination. LUM-0049's
deliverable `docs/project/redesign/loop-artifacts.md` was deleted in the same commit.

**Conclusion: deleted deliberately by owner decision, never renamed or merged.** Recoverable
without touching any ref via `git show 24bb040^:<path>`.

## 7. check-ticket-status.mjs — RULE 2 invariant

- **Start:** `101 known violations baselined — run with --report to list.`
  `OK — 168 tickets checked, no new unbacked status claims.`
- **End:** `101 known violations baselined — run with --report to list.`
  `OK — 173 tickets checked, no new unbacked status claims.`

**101 known / 0 new — unchanged from start to finish**, which is the invariant that matters.
The *ticket count* rose 168 → 170 → 173 during the run because other agents were authoring
LUM-0171 onward concurrently; none of those introduced a violation. Re-running now may show a
higher count again for the same reason; the 101/0 figures are the stable part.

## 8. Third deliverable — issue-at-creation is now enforced

Changes left **uncommitted** in the worktree:

| File | Change |
|---|---|
| `docs/project/PROCESS.md` | new **§2 "File the GitHub issue when the ticket is created — not in a later batch"**; `**Issue:**` added to the §1 required-fields list; Definition of Done gains "the mirroring GitHub issue exists, is on the board, and reflects the final status"; §§2–5 renumbered to §§3–6 |
| `docs/project/templates/ticket-template.md` | `**Issue:**` field + comment covering the board fields, the three labels, and the scrub-before-publishing rule |
| `scripts/check-ticket-issues.mjs` | **new** guard, modelled on `check-ticket-status.mjs` |
| `scripts/check-ticket-issues.test.mjs` | **new**, 19 tests, all passing |
| `docs/project/ticket-issue-baseline.json` | **new** baseline, 168 known |
| `package.json` | `tickets:issues`, `tickets:issues:test` |
| `.github/workflows/pr.yml` | new `ticket-issues` job **and** registered in the `ci-pass` `needs` list |

The `ci-pass` registration matters: `pr.yml` gates merges through an aggregate job, so a new
job that is not in its `needs` list runs but never blocks — the exact failure LUM-0113 was
filed for.

Guard rules: (1) every ticket carries a non-empty `**Issue:**`; (2) the value actually names
an issue — `#212`, `212`, or a github.com issue URL, while `filed`/`yes`/`TBD`/the unfilled
template placeholder all fail, mirroring `extractShas`' refusal of unfalsifiable claims;
(3) no two tickets claim the same issue number. Offline by default; `--verify-remote` adds
`gh`-backed existence and title-match checks and is not run in CI.

**Bug found and fixed while writing it:** `parseTicketFile` originally read the id from the
H1 only, like `check-ticket-status.mjs` does. **24 of the oldest tickets are titled
`# LUM — Title` with the number stripped**, so they were silently skipped — permanently
exempt from the guard through nothing but title formatting. Fixed by falling back to the
filename (as `render-issue-body.mjs` already does); coverage went 145 → 169 tickets. Two
regression tests cover it.

**`check-ticket-status.mjs` still has this blind spot** — see §9.

## 9. Follow-ups

1. **`check-ticket-status.mjs` skips 24 tickets** (`LUM-0001`…, any ticket whose H1 is
   `# LUM — Title`). Its "168/170 tickets checked" therefore overstates coverage, and those
   tickets can claim Done with no commit and never be flagged. The one-line fix is the same
   filename fallback used in `check-ticket-issues.mjs`. **Not applied here** — it would
   change the violation count and break this run's required 101/0 invariant. Worth its own
   ticket.
2. **LUM-0171 / LUM-0172 fail the new guard.** Both *do* have issues — [#228](https://github.com/NumanIbnMazid/lumen/issues/228)
   and [#229](https://github.com/NumanIbnMazid/lumen/issues/229), filed by the agents that
   authored them — but neither ticket file carries the new `**Issue:**` field, which
   postdates them. Two-line fix: add `**Issue:** #228` / `**Issue:** #229`. Left alone
   deliberately: those files are another agent's in-flight work.
3. **`LUM-0118` (issue [#163](https://github.com/NumanIbnMazid/lumen/issues/163)) still
   contains the private meeting title** `Egg Fund integration – pre-screen redirect`,
   published in an earlier round. I swept **all 172 issues** for that string: **#163 is the
   only leak**, and none of the 16 I created carries it. I scrubbed it out of LUM-0114's new
   issue (#226) but did not edit a pre-existing issue I was not asked to touch.
   **Recommend redacting #163** — it is a real meeting title, confirmed against
   `docs/project/tickets/desktop-quality/LUM-0118-speaker-attribution-terminal-convergence.md:13`.
4. **11 stale `LUM-0040` references survive** its 2026-07-08 deletion, including
   `docs/project/redesign/requirements-traceability.md` (rows 2/3/26/36 still marked ✅
   *satisfied by* LUM-0040 and the deleted `scripts/ai-loop`) and
   `LUM-0044-github-board-and-pr-automation.md:44`, which defers scope to a ticket that no
   longer exists. Documentation-hygiene cleanup.
5. **The 168-entry baseline can be shrunk to near zero** by backfilling `**Issue:**` into the
   ticket files from the now-complete id → issue mapping. Deliberately not done: it is a
   168-file diff in a worktree already carrying heavy in-progress work from other agents.

## 10. Could not verify

- **Whether the merged commits actually complete** LUM-0100 / LUM-0113 / LUM-0114. Verified
  only that a commit which names the ticket as its subject is an ancestor of `main`. No
  ticket in this set has a `Landed:` field, so no status here is mechanically provable.
- **Alice / Bob in LUM-0101 and LUM-0102** are judged canonical synthetic placeholders and
  were kept. LUM-0102 line 16 says the *scenario* is one the owner reported, so the
  situation is real even though the names read as substitutes. If the owner's voice library
  genuinely contains those names, [#218](https://github.com/NumanIbnMazid/lumen/issues/218)
  and [#219](https://github.com/NumanIbnMazid/lumen/issues/219) need a second pass.
- **The brief's stated reference issues #182/#183/#184 do not match the format it
  describes** (no honesty banner, no `P#`/`track:*`/`type:*` labels). Followed #185–#211
  instead — see §2.
