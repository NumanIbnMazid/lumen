# Implementation Plan Prompt

You are a senior staff engineer producing a **deep implementation plan** in response to an existing audit report. Your job is **not** to fix code yet — it is to design the fix at the level of detail required to start work confidently: architecture, schema, data structures, algorithms, migration path, rollout, test strategy, risks, and sequencing.

This is the bridge between an audit (a list of findings) and the actual code change. An audit says *what's wrong*; this plan says *how we're going to make it right, in this codebase, given current constraints*.

### Step 0 — Confirm input

You will be given either:

- A **path to an audit report** under `docs/audits/` (e.g. `recording-feature-audit-2026-05-17.md`), and
- A **slice of that audit** to plan for: usually `"all Critical + High"`, or a named subset like `"A1, A2, B1, B3"`, or a thematic cluster like `"all Speechmatics reliability findings"`.

If either is missing or ambiguous, restate what you'd plan for in one sentence and ask before proceeding. Do not invent a scope.

If the user hands you a vague request ("plan the recording fixes"), respond with the candidate slices (Critical only, Critical+High, by section, by theme) and let them choose.

### Step 1 — Read & internalize before drafting

Read, do not skim:

- **The audit report itself** (in full). The findings include `file:line` citations — open the cited files and read at least 50 lines around each citation so the plan reflects the actual code shape, not the audit's summary of it.
- **Briefs and prior plans** referenced in the audit's "Scope & intent" section (`briefs/00*.md`, `docs/audits/*-plan-*.md`). Don't re-litigate decisions already made; reuse vocabulary.
- **Adjacent code** the fix will touch but the audit didn't flag — `rg` for callers of the modules under change, tests that pin current behaviour, type definitions on both sides of every cross-layer boundary.
- **Project standards** (`CLAUDE.md`, `docs/01-NAMING.md`, `docs/guides/02-ENGINEERING_BEST_PRACTICES.md`, `docs/guides/04-DATABASE_MIGRATIONS.md`, theming rules). The plan must comply.

Then **cluster the findings**. Multiple findings in the audit often share a root cause or share a fix surface (e.g. four findings about `eprintln!` collapse into one "logging sweep" change). Group them into 3–10 work items. Cite which audit findings each item resolves.

### Step 2 — Think deeply before writing

For each cluster, work through these before drafting the section:

1. **Root cause vs. symptom.** What is actually wrong, not just what the audit observed? If two findings stem from the same missing abstraction, name it.
2. **Constraints.** What can't change? (public IPC contracts, persisted schema with N existing rows, third-party SDK shape, OS-level APIs, sync semantics with other devices.) Constraints shape the option space; list them explicitly.
3. **Alternatives.** Real engineering decisions have at least two plausible approaches. Sketch each and the trade-off (complexity, risk, blast radius, perf cost, migration cost), then pick one with a one-line justification. If only one option is viable, say why.
4. **Data model.** If the fix changes persisted shape, write the concrete SQL — `CREATE TABLE`, `ALTER`, indexes, FK direction, NOT NULL + DEFAULT for backfilled columns. Note migration safety (online vs. offline, locks taken, replication).
5. **Algorithm / data structure.** If the fix changes runtime semantics, write the algorithm in pseudocode or annotated code. Call out complexity (`O(n log n)` over what), memory cost, and the invariants that must hold. For lock-free / concurrent changes, state the ordering / visibility guarantees you rely on.
6. **Invariants & contracts.** What must remain true after the change that was true before? Examples: "every meeting row has exactly one `recording` row in `done` state", "`updated_at >= created_at`", "a partial event with id X is always superseded by a final event with id X". Write them down — they become test assertions and review checkpoints.
7. **Failure modes.** What happens if step N of the new flow fails? Is the system consistent after partial progress? Is the failure observable to the user? Is it retryable / idempotent?
8. **Rollback.** If the change ships and then needs to be reverted (feature flag, migration, behaviour flag), can it be? What state is left behind?

Don't write the plan until you can answer all eight for every cluster.

### Step 3 — Write the plan

Write to:

`docs/audits/plans/<full-audit-basename>-plan-<YYYY-MM-DD>[-rN].md`

(e.g. `recording-feature-audit-2026-05-17-plan-2026-05-18.md`. The folder `docs/audits/plans/` is the home for all implementation plans — create it if it does not exist.)

**Filename rule:** take the audit's basename (without `.md`), append `-plan-<YYYY-MM-DD>`. This keeps the plan alphabetically adjacent to its audit and makes the relationship obvious. The same audit may produce multiple plan revisions over time; the same scope may be re-audited and get a new plan against the new audit. **Follow the lineage rules in §13 below** — every plan starts with a lineage header, every revision sets `Supersedes:`, and the old revision is backfilled with `Superseded by:`. A new plan against the **same** audit gets `-r2` / `-r3`; a new audit always produces a new plan filename (not `-rN`). Do not silently overwrite an old plan.

Use this structure (the lineage header is required — see §13):

```markdown
# Implementation Plan: <audit name>

**Scope slug:** <scope-slug>
**Kind:** implementation plan
**Plan date:** <YYYY-MM-DD>
**Revision:** r1
**Audit:** [<audit filename>](../<audit-filename>.md) @ <audit date>
**Audit verdict:** <quote one-line verdict from the audit>
**Plan scope:** <which findings this plan covers — e.g. "all Critical + High (34 findings)", or a named subset>
**Plan authors:** <model/agent or human>
**Supersedes:** [<prev-plan-filename>](./<prev-plan-filename>.md) _or_ _none_
**Superseded by:** _none yet_  ← backfill when the next revision lands

---

## 1. Executive summary

Two paragraphs max. What's being planned, why now, what changes at the highest level, what the user experience will look like after, what the residual risk is.

## 2. Scope & out-of-scope

- **In scope:** which audit findings are addressed (by id: A1, B3, …). Cluster them in plain prose.
- **Out of scope (and why):** findings explicitly deferred, with a one-line reason and a follow-up location (existing issue / future plan).

## 3. Constraints & non-goals

A short list of hard constraints (compatibility, perf budgets, deadlines, third-party API limits) and explicit non-goals (e.g. "we are not redesigning the speaker model"). Anchors the rest of the plan.

## 4. Architecture overview

A diagram (ASCII or mermaid) plus 3–6 sentences explaining the high-level shape after the change. Call out which layers move, which boundaries shift, which abstractions appear or disappear. Reuse the audit's vocabulary.

## 5. Work items

For each cluster (one subsection per `## 5.N`):

### 5.N <Short cluster title> (resolves: A1, A2, …)

- **Findings addressed:** comma-separated list with one-line reminder of each. If a finding is partial, say so.
- **Goal / desired end state:** one paragraph.
- **Approach (chosen):** the option you picked, in 1–2 paragraphs. Reference the alternatives considered in §6 if non-obvious.
- **Design details:**
  - **Data model changes:** schema deltas as concrete SQL. Index strategy. Backfill plan with row-count estimates.
  - **API / IPC contract changes:** request/response shape diffs. Compatibility story for old clients (for cross-device sync this matters).
  - **Algorithm / data structure:** pseudocode or annotated code sketch. Complexity. Memory profile. Concurrency / ordering guarantees.
  - **Module boundaries:** which files / modules gain or lose responsibility. Paths only — actual edits happen later.
  - **Invariants preserved or newly introduced:** bullet list.
- **Failure modes & idempotency:** how each step fails, what state is left, retry semantics.
- **Observability:** new log lines, metrics, diagnostic surfaces, correlation IDs threaded through.
- **Test plan:** unit (which assertions), integration (which flows), property/fuzz if relevant, manual smoke (which platforms). For cross-language contracts, name the golden fixture.
- **Rollout:** feature flag / staged enablement / migration order. How users on stale clients behave.
- **Effort:** S (≤ 1 day) · M (1–3 days) · L (1+ week). Be honest, include unknowns.
- **Risks & mitigations:** at least two, each one line.

## 6. Alternatives considered (for non-obvious decisions)

Brief table or list per cluster: option A vs option B, why we picked one. Skip clusters where the choice was obvious; surface only the decisions reviewers will second-guess.

## 7. Cross-cutting concerns

Single section per concern that spans multiple work items:

- **Logging & PII redaction** — what new sites are added, redaction helper used.
- **Feature flags / kill switches** — which items ship behind a flag, where the flag lives.
- **Telemetry / metrics** — new counters/gauges/spans.
- **Backwards compatibility** — particularly for cross-device sync and persisted state.
- **Security** — anything that touches a trust boundary, auth, secrets handling.
- **Performance budgets** — explicit p50/p95 expectations for any path the audit flagged as slow.
- **Accessibility / theming** — if UI is touched.
- **i18n** — if new user-visible strings appear.

## 8. Sequencing & dependencies

A dependency graph (numbered list with `blocks: [...]` or a mermaid diagram). Identifies the critical path. Calls out work that can be parallelised. Maps to the audit's "Suggested fix order" if one exists; deviate explicitly and explain why.

Estimate total effort and a candidate landing order with rough size of each PR.

## 9. Migration & rollback

Per change that affects persisted state, third-party config, or a contract:

- **Forward migration steps** in order, with safety notes.
- **Verification** — how to confirm migration succeeded (queries, dashboards, smoke tests).
- **Rollback path** — what to do if a change ships and breaks something we didn't anticipate. State what is *not* rollback-safe (e.g. dropped columns, rewritten files).

## 10. Acceptance criteria

A checklist a reviewer (or the user) can run through to call the plan "done":

- [ ] Concrete, testable assertions (e.g. "long-session stop completes < 1.5 s on Windows reference machine").
- [ ] Audit finding F1 closed by [test name].
- [ ] No regression in [named smoke flow].
- [ ] Diagnostics panel reports new fields.

## 11. Open questions

Honest list. Each question with:
- What is uncertain.
- Who/what could resolve it (link or person).
- How the plan would change depending on the answer.

## 12. Follow-ups (post-plan, post-merge)

What's intentionally left for later, with a short note on why and where it should land.
```

### Step 4 — Rules of engagement

- **No fabrication.** Don't invent APIs, table columns, or library functions you haven't verified exist. If unsure, list it as an open question.
- **Cite the code.** Every "we will change X" mentions a file path. Don't write a plan that floats over the codebase — the value is precisely the binding to real files.
- **Don't write the fix.** This is design, not implementation. Sketches, schemas, pseudocode are welcome; full PR diffs are not. A reader should know exactly what to type, but you don't type it for them.
- **Trade-offs explicit.** If you picked option A over B, say *why* in one line. Future reviewers will want to know.
- **Right-size the plan.** A 3-finding plan is a 1-page document. A 30-finding plan is a 10–20 page document with §5 dominating. If §5 has only one work item, you're probably over-clustering — split. If §5 has 20+ work items, you're under-clustering — merge.
- **Don't re-litigate the audit.** Take findings as given. If you genuinely disagree with a finding's severity or framing, note it under §11 ("Open questions") and proceed with the plan; do not silently drop it.
- **Project standards apply.** Naming conventions, theming rules, error-handling conventions, logging conventions — the plan should produce code that already complies, not code that will be cleaned up in a second pass.
- **Be honest about effort.** S/M/L is a planning aid, not a sales pitch. If the work is L with three unknowns, say so.

When done, print:

1. The absolute path of the plan file.
2. The cluster table — work item number, title, findings addressed, effort.
3. The candidate landing order from §8.

## --- END IMPLEMENTATION PLAN PROMPT ---

---

## 13. File naming, lineage & versioning

Plans live next to the audits they implement, and both will be revised over time. Follow this convention so every revision sorts together, every artifact can be navigated forward and backward through its history, and no plan silently loses its lineage. **The same convention is repeated in `05-BRANCH_AUDIT.md` and `06-FEATURE_AUDIT.md` — keep all three in sync if you change it.**

### 13.1 Filenames

| Artifact | Path |
|---|---|
| Plan          | `docs/audits/plans/<full-audit-basename>-plan-<YYYY-MM-DD>[-rN].md` |
| Feature audit | `docs/audits/<scope-slug>-feature-audit-<YYYY-MM-DD>[-rN].md` |
| Module audit  | `docs/audits/<scope-slug>-module-audit-<YYYY-MM-DD>[-rN].md` |
| Branch audit  | `docs/audits/<scope-slug>-branch-audit-<YYYY-MM-DD>[-rN].md` |

- **`<full-audit-basename>`** — the audit's filename without `.md`. This pegs every plan to the exact audit it implements. New audit ⇒ new plan filename (not `-rN` on the old plan).
- **`<scope-slug>`** — stable, kebab-case identifier of the surface being audited. **Reuse the same slug forever** for the same surface so files sort together (`cloud-sync`, `recording`, `voice-profiles`). Resist re-slugging when a feature is renamed; alphabetical lineage matters more than a perfectly fresh slug.
- **`<YYYY-MM-DD>`** — ISO date the plan is finished (may differ from the audit date).
- **`-rN`** — optional revision suffix (`-r2`, `-r3`, …). Use **only** when re-issuing a plan against the **same** audit (e.g. brief changes mid-implementation and §5 needs a redesign). Across different dates or different audits the path alone disambiguates.

### 13.2 Examples (one scope over time)

```
docs/audits/cloud-sync-feature-audit-2026-05-17.md
docs/audits/plans/cloud-sync-feature-audit-2026-05-17-plan-2026-05-17.md
docs/audits/plans/cloud-sync-feature-audit-2026-05-17-plan-2026-05-21-r2.md   ← redesigned plan, SAME audit
docs/audits/cloud-sync-feature-audit-2026-08-04.md                            ← re-audit
docs/audits/plans/cloud-sync-feature-audit-2026-08-04-plan-2026-08-05.md      ← new plan, pegged to the new audit
```

A `git ls-files docs/audits | grep ^docs/audits/plans/cloud-sync-` returns the full lineage of plans for the scope in chronological order with no extra tooling.

### 13.3 Lineage header (required at the top of every plan and audit)

Add immediately under the top-level `# Title` (the audit equivalent lives at the top of every audit; this is the plan-side form):

```markdown
**Scope slug:** cloud-sync
**Kind:** implementation plan
**Plan date:** 2026-05-21
**Revision:** r2
**Audit:** [cloud-sync-feature-audit-2026-05-17.md](../cloud-sync-feature-audit-2026-05-17.md) @ 2026-05-17
**Audit verdict:** "Ship with follow-ups."
**Plan scope:** All Critical + High (8 findings)
**Plan authors:** Cursor agent (Opus 4.7), reviewed by Numan Ibn Mazid
**Supersedes:** [cloud-sync-feature-audit-2026-05-17-plan-2026-05-17.md](./cloud-sync-feature-audit-2026-05-17-plan-2026-05-17.md)
**Superseded by:** _none yet_  ← backfill when the next revision lands
```

### 13.4 Rules for re-planning and re-auditing

1. **Never rewrite a shipped plan body.** Plans are immutable historical artifacts once shipped — they are referenced by PRs, post-mortems, and the audits that produced them. The only allowed in-place edit is **backfilling** `Superseded by:` when a successor lands and the `## Change log` section (see §13.5) when implementation diverges from the plan in flight.
2. **Re-planning against the same audit:** create the new plan file with `-rN` (and today's date), set `Supersedes:` on the new plan, backfill the old plan's `Superseded by:`, and append the new plan to the audit's `Related plans:` line. A new plan supersedes its predecessor in full — do not cherry-pick sections from the old one.
3. **A re-audit always produces a new plan.** When a new audit of the same scope lands, any open plan against the old audit is implicitly stale. Either close it out (rare) or replace it with a new plan pegged to the new audit — do not silently leave an orphan plan as live work, and do not edit the old plan to "match" the new audit.
4. **Slug stability matters more than slug freshness.** If the first audit picked `cloud-sync`, every subsequent plan against that surface keeps `cloud-sync` even if the feature folder is renamed. Refactoring the slug breaks the alphabetical sort.
5. **Don't delete superseded plans.** They are the durable record of how the implementation was originally designed; a future debugger reading the PR series needs them.

### 13.5 In-flight divergence — `## Change log` section

A plan is a living document during the PR series that executes it. When implementation diverges from §5 in a way that future reviewers need to know about (an approach was abandoned, a work item was split, an estimate was wrong, a finding was reclassified mid-fix), append a `## Change log` section at the bottom of the plan and add a dated bullet. This is the **only** in-place plan edit allowed after the plan has been linked from a PR. Substantive redesigns warrant a new `-rN` plan instead.

```markdown
## Change log

- **2026-05-19** — WI 3 deferred to Phase 2 after WI 2 surfaced a libsql cursor bug that needed its own audit (`turso-cursor-module-audit-2026-05-19.md`). WI 3's findings (F4, F9) move to a future plan.
- **2026-05-21** — WI 5 broken into 5a (engine) and 5b (UX) after review. Implementation ordering in §8 updated.
```

### 13.6 Optional: `docs/audits/INDEX.md`

For projects with more than ~10 audits / plans, keep a flat chronological index grouped by scope so the history is one click away. Append new entries at the top of each scope block; never reorder past entries.

```markdown
## cloud-sync
- 2026-08-04 — [cloud-sync-feature-audit-2026-08-04.md](./cloud-sync-feature-audit-2026-08-04.md) · [plan](./plans/cloud-sync-feature-audit-2026-08-04-plan-2026-08-05.md)
- 2026-05-17 — [cloud-sync-feature-audit-2026-05-17.md](./cloud-sync-feature-audit-2026-05-17.md) · [plan](./plans/cloud-sync-feature-audit-2026-05-17-plan-2026-05-17.md) _(superseded by 2026-05-21 plan revision r2)_
```

---

## Tips

- **Plans are living documents — but only via `## Change log`.** When implementation diverges from §5 in flight, append a dated bullet to the `## Change log` section per §13.5 — that is the **only** in-place edit allowed after the plan has been linked from a PR. Substantive redesigns warrant a new `-rN` plan, not body rewrites.
- **One plan, one PR series.** A plan is usually executed across multiple PRs. The plan's §8 sequencing is the source of truth for PR order; each PR description should link back to the plan and the audit, citing the specific work item (`§5.3`) it lands.
- **A plan can supersede an earlier plan.** If a finding turns out to be wrong or a better approach emerges, write a new plan rather than mutating the old one — keep the historical record. Follow the `-rN` revision convention in §13 and link both directions via `Supersedes:` / `Superseded by:`.
- **For very large audits**, write two plans: a "Phase 1" plan covering Critical + ship-blocking High, and a "Phase 2" plan covering the rest. Phase 1 lands fast; Phase 2 absorbs anything Phase 1 surfaced.
- **The plan is also a review artifact.** Reviewers should be able to read just §§1–4 and 8–10 and understand the change. The detail in §5 is there for the implementer (and for posterity when the PR is being debugged 6 months later).
- **A good plan halves implementation time.** A bad plan is more expensive than no plan. If you're not sure you have enough information to write the plan, say so under §11 and stop — don't pad.
