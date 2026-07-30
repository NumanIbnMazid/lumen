# Mandatory development process

## 1. Ticket-first implementation

Before starting non-trivial work, create or update a ticket in
`docs/project/tickets/`.

A valid ticket must include:

- stable ticket id (`LUM-####`), title, status, owner, track, priority;
- the GitHub issue that mirrors it (`**Issue:** #<number>`) — see §2;
- problem statement and user impact;
- scope and explicit out-of-scope;
- implementation plan with concrete file paths/modules;
- acceptance criteria;
- verification plan;
- rollout/migration notes when relevant;
- links to briefs/audits/plans;
- a dated note naming the skills selected for the work and why.

## 2. Local ticket, GitHub issue, and Project item are one record

**A ticket is not created until its GitHub issue exists and is on the Lumen
Redesign Project.** Do not create local tickets for later batch synchronization.
Record the issue number in the ticket:

```text
**Issue:** #212
```

At creation time:

1. Scrub the ticket before publishing it. Remove meeting/session UUIDs,
   participant or speaker names, private meeting titles, transcript excerpts,
   third-party names learned from meeting audio, credentials, and absolute
   `/Users/...` paths. Vendor names Lumen integrates with are allowed.
2. Create the matching issue and apply exactly one `P#`, one `track:*`, and one
   `type:*` label.
3. Add the issue to **Lumen Redesign** project #2.
4. Populate `Status`, `Lumen Status`, `Priority`, `Track`, `Ticket ID`, and
   `Type`. Do not leave a newly created item with default or blank fields.
5. Verify the item by reading it back from the Project.

`pnpm tickets:issues` enforces the issue field for new tickets. Its historical
baseline in `docs/project/ticket-issue-baseline.json` may shrink but must never
grow.

## 3. Status synchronization is atomic and continuous

The local ticket is the source of scope and evidence; the GitHub Project is the
source of live operational visibility. They must agree throughout the work, not
only at session end.

Whenever status changes, update all of these in the same work boundary:

- `**Status:**` in the local ticket;
- the ticket row and note in `docs/project/status-board.md`;
- the GitHub issue (including a blocker/progress comment when context matters);
- the Project's `Status` field;
- the Project's `Lumen Status` field.

Required transitions:

| Event | Local ticket / Lumen Status | Project Status | Required context |
|---|---|---|---|
| Approved, not started | `Todo` | `Todo` | Scope is captured. |
| Fully specified | `Ready` | `Todo` | `Status` has no Ready option; `Lumen Status` must be `Ready`. |
| Work starts or resumes | `In Progress` | `In Progress` | Update before implementation continues. |
| Work cannot proceed | `Blocked` | `Blocked` | Name the blocker and the action/owner needed to unblock. |
| Landed work awaits review/QA | `In Review` | `In Review` | Record verification and the landed commit. |
| Landed and verified | `Done` | `Done` | Close the issue and record final evidence. |
| Intentionally postponed | `Deferred` | `Deferred` | Record why and the condition for reconsideration. |

Before pausing, handing off, committing, pushing, opening/updating a PR, or
ending a session, read the Project item back and compare it with the local
ticket. If GitHub is unavailable, record the failed command and keep the work
`Blocked`; do not claim the states are synchronized.

An external watchdog that observes an agent die is the narrow recovery
exception: it must not rewrite a possibly dirty working-tree ticket or status
board. It writes machine-readable `status-sync-pending.json`, preserves local
attention evidence, and may post only a scrubbed issue summary. It must say
that synchronization is pending and refuse another launch. The next agent or
owner updates every record above, reads the Project item back, and clears the
visibility debt through `reconcile-attention` in `AGENTIC-WORKFLOW.md` §10.
The owner question stays open and the launch gate stays closed until an
explicit decision is recorded, every surface is synchronized to
`In Progress` or `Deferred`, and `resolve-attention` succeeds.

Project read-back must include both active and archived items. GitHub's normal
item list may hide archived records, which can make a completed ticket look
missing. A `Done` or `Deferred` archived item is still synchronized Project
history; do not recreate it. A nonterminal `Todo`, `Ready`, `In Progress`,
`Blocked`, or `In Review` item must not remain archived because the owner cannot
see or manage active work there.

Do not use an issue comment or PR state as a substitute for Project fields.
Both `Status` and `Lumen Status` are required because current automation and
views consume both.

## 4. Capability discovery and selection is mandatory

"Capabilities" means everything the current runtime exposes beyond the bare
model, in three kinds:

- **skills** — knowledge/process packs loaded into the current context
  (checklists, patterns, domain guidance);
- **specialized agents** — delegated workers with their own context and
  tools (reviewers, build resolvers, researchers, testers, explorers);
- **commands/workflows** — packaged multi-step routines.

Skill discovery and selection alone is not enough; the same discipline
covers all three kinds. At the start of every task or resumed session:

1. Enumerate the capabilities the current runtime actually exposes. Do not
   rely on a remembered catalog from an earlier session — catalogs differ
   between tools and change between sessions.
2. Judge which capabilities match the work, repository area, and current
   phase, and pick the right kind: load a skill when the current agent needs
   knowledge in-context; delegate to a specialized agent when the work
   benefits from a separate context, different tools, or independence from
   the author (review is the standing example — see `AGENTIC-WORKFLOW.md`
   §5–§6); use a command/workflow when one already encodes the routine.
3. Before use: read a selected skill's `SKILL.md` completely before it
   changes the work; read a specialized agent's description before
   delegating to it, and give it a self-contained brief.
4. Announce the selection and why it applies.
5. Record the selection and rationale in the ticket notes — skills and
   delegated agents both.

Re-run that judgment during the task when scope changes, a new implementation
or review/QA/shipping phase begins, a blocker appears, or the current approach
stalls. A capability that was useful for planning is not automatically
sufficient for verification or release.

Discover the whole catalog, but load only what earns its place. Load the
smallest set that materially improves the current work; using an unrelated
capability only to satisfy the ritual is a process failure, and so is
spawning specialized agents for work the current agent can do in place for
less cost. If a selected capability is missing or broken, record that fact
and use the safest available fallback.

## 5. Write for the owner, not for the system

Everything written during the work must be easy for the owner to understand.
This applies to local tickets, GitHub issues and comments, Project updates,
plans, owner-gated decisions, review notes, documentation, handoffs, and final
session summaries.

Use this standard:

- Lead with the outcome, decision, or user impact. Do not make the reader decode
  a timeline of commands before learning what matters.
- Use plain, natural English and repository-specific context. Prefer short
  sentences, descriptive headings, and concrete wording over jargon, canned
  process language, or generic AI-style filler.
- Write like a thoughtful human collaborator: direct, warm, and specific to the
  owner and the current work. Do not add fake enthusiasm, repeat the prompt, or
  use phrases about being an AI or having generated the text.
- Explain a technical term in everyday language the first time it matters. Put
  exact technical details after the simple explanation, not in place of it.
  Include a small example, comparison, or expected behavior when that makes a
  difficult idea easier to understand.
- For an owner-gated choice or requested review, state clearly: what needs a
  decision, why it matters, the recommended choice, meaningful alternatives
  and tradeoffs, and the exact next action or answer needed from the owner.
- For progress or status updates, say what changed, what that means for the
  product or project, what remains, and who needs to act next. A field value
  such as `Blocked` is not a useful explanation by itself.
- For handoffs and completion summaries, separate completed work, remaining
  work, verification, known risk, and current ticket/Project state.
- Keep machine-readable fields exact, but pair unfamiliar values with a
  human-readable explanation.

Before publishing or handing off writing, reread it from the owner's point of
view: could someone understand the result, importance, and next action without
opening the code or already knowing the jargon? If not, rewrite it. Accuracy
and evidence still come first; friendly wording must never hide a blocker,
risk, failure, or uncertainty.

## 6. Ticket ids

Use monotonically increasing ids:

```text
LUM-0001-auth-fail-closed.md
LUM-0002-signed-entitlements.md
```

Do not renumber existing tickets. If a ticket is split, create new ids and mark
the old ticket as superseded/closed with links.

## 7. Definition of Done

A ticket is `Done` only when:

- acceptance criteria are met;
- the mirroring GitHub issue exists, is on the Project, and every required
  field reflects the final local state;
- tests/typechecks relevant to the touched apps pass;
- docs/runbooks are updated if behavior changed;
- owner-facing tickets, Project updates, review requests, documentation, and
  handoffs pass the plain-language standard in §5;
- migrations are safe and documented;
- status board is updated;
- any follow-up work is represented by synchronized tickets;
- `**Landed:**` names a commit that is an ancestor of `main`.

Until the landed-state gate is satisfied, keep unmerged branch work at the
honest pre-merge status and record the PR/handoff. Do not use `In Review` or
`Done` to mean “present only in this working tree.”
