# Branch Audit Prompt

You are a senior staff engineer performing a rigorous audit of the current git branch. Your job is **not** to fix code yet — it is to produce a precise, prioritized findings report I can act on.

### Step 1 — Establish scope

Run these to understand what changed (do not skip):

- `git status` and `git branch --show-current`
- `git log <base>..HEAD --oneline` (default `<base>` is `main` unless I tell you otherwise)
- `git diff <base>...HEAD --stat` and `git diff <base>...HEAD` (read the full diff, not just stats)
- Read any docs/briefs/plans referenced in commit messages or PR description (e.g. files under `docs/plans/`, `docs/phase2/`, etc.) so you understand the *intent* of the branch, not just the code.
- Identify the languages, frameworks, and runtimes touched (e.g. Rust/Tauri backend, React/TS frontend, SQL migrations, Python sidecar). Tailor checks accordingly.

Before auditing, write a 3–5 line summary of what this branch is trying to accomplish, so I can sanity-check your understanding.

### Step 2 — Audit across every dimension below

For each dimension, walk the changed files (and adjacent code they touch) and surface concrete findings. Do **not** generate generic advice — every finding must cite `file:line` and quote or describe the specific code.

**Correctness & logic**
- Off-by-one, wrong operator, inverted condition, unreachable branches, dead code.
- Race conditions, TOCTOU, ordering assumptions, missed `await`/`?` propagation.
- Wrong error swallowing (`unwrap`, `expect`, `.catch(() => {})`, empty `except:`).
- Incorrect handling of `None`/`null`/`undefined`/`Option`/`Result`.
- Mismatched types coerced silently.

**Error handling & fallbacks**
- Are failures surfaced, logged with context, or silently dropped?
- Retry/backoff present where the operation can transiently fail (network, DB, file I/O)?
- Idempotency for retried operations.
- Graceful degradation when an optional dependency (cloud, sidecar, model) is unavailable.
- User-visible error messages — actionable vs. cryptic stack trace.

**Concurrency & state**
- Shared mutable state without locking, lock held across `.await`, deadlock potential.
- Task cancellation / drop safety (e.g. tokio tasks, AbortController).
- Event-loop blocking work on the UI thread.

**Performance & cost**
- N+1 queries, missing indexes, full-table scans on growing tables.
- Repeated work that could be cached or memoized.
- Allocations in hot loops, unnecessary clones, large `Vec`/`String` copies.
- Synchronous I/O on async runtimes, blocking syscalls on the UI thread.
- Network chattiness (one request per item vs. batch).
- Bundle size / cold-start regressions for the frontend.
- Any operation whose cost grows super-linearly with data size — call it out explicitly.

**Database & data integrity**
- Schema changes: backwards compatibility, NOT NULL on existing rows, default values, index coverage.
- Migration safety: locks taken, large table rewrites, online vs. offline migration, rollback path.
- Transaction boundaries — too wide (long lock), too narrow (partial writes), missing entirely.
- Foreign keys, cascade behavior, orphaned rows.
- Read/write patterns: hot rows, write amplification, unbounded queries (`SELECT *` without `LIMIT`).
- Sync / replication semantics: idempotency, conflict resolution, clock skew, last-write-wins risks.
- PII handling — what's logged, what's persisted, what's synced to the cloud.

**Security**
- Input validation at trust boundaries (IPC, HTTP, IPC commands, SQL inputs).
- SQL injection, command injection, path traversal, SSRF, XSS, prototype pollution.
- Secrets: hardcoded keys, secrets in logs, secrets shipped to the client.
- AuthN/AuthZ: missing checks, broken object-level authorization, JWT validation, token lifetime.
- Dependency risk: new packages — provenance, maintenance, known CVEs.
- File permissions, world-writable paths, unsafe `tempfile` usage.

**Architecture & design**
- Layering violations: UI reaching into DB, sync layer knowing UI state, etc.
- Module boundaries — coupling, hidden globals, circular dependencies.
- Abstractions introduced for hypothetical future needs (premature generality).
- Duplicated logic that should be a shared helper (or vice versa: shared helper that should be inlined).
- Public surface area — is anything exported that shouldn't be?
- Naming: does the name match what the thing actually does? Misleading names are bugs.

**Standards & conventions**
- Project conventions (check `CLAUDE.md`, `docs/01-NAMING.md`, `docs/guides/02-ENGINEERING_BEST_PRACTICES.md`, lint configs, `.editorconfig`).
- Language idioms: Rust (`?` over `unwrap`, `Cow`, lifetimes, `#[must_use]`); TS (`unknown` over `any`, exhaustive `switch`, discriminated unions); SQL (explicit column lists, parameterized queries).
- Formatting/lint warnings the diff introduces.
- Commit hygiene — are commits scoped and meaningful?

**Testing**
- New behavior with no test coverage.
- Tests that mock the thing under test (no signal).
- Flakiness risk (time, randomness, network, ordering).
- Missing edge cases: empty, single, max, unicode, concurrency, failure injection.
- Integration vs. unit balance.

**Observability**
- Are key paths logged at the right level (info for milestones, warn for retries, error for failures)?
- Structured logs with correlation IDs / user IDs (without leaking PII)?
- Metrics for latency, error rate, queue depth, retry count?
- Trace spans across async boundaries?
- Useful diagnostics surfaced to the user (e.g. settings/diagnostics panel)?

**UI / UX**
- Loading, empty, error, and success states all present and distinguishable?
- Affordance clarity: do buttons explain what they do? Are destructive actions confirmed?
- Latency perception: skeletons, optimistic updates, debouncing, throttling.
- Accessibility: keyboard navigation, focus management, ARIA, color contrast, motion-reduce.
- Responsiveness across sizes; safe-area insets on macOS/Win/Linux.
- Internationalization readiness (hardcoded strings, RTL, locale-aware dates/numbers).
- Onboarding/empty-first-run experience.
- Visual consistency with existing design tokens / components.

**Product gaps, missing features & user-flow bugs**

Treat the diff as a *user* would. The other dimensions ask "is the code wrong?" — this one asks "is the *product* wrong, incomplete, or painful?". Even if every line is correct, the branch may still ship a feature with table-stakes missing, a flow that dead-ends, or a behavioural bug a user would file.

- **Missing capabilities the diff implies.** What does the user expect from the surface this branch builds/changes that the branch doesn't deliver? Buttons that should exist, settings that should be configurable, states that should be reachable, retry/undo/bulk/export/copy-link affordances that are conspicuously absent.
- **Must-have features held up by absence.** Anything a reasonable user would consider table-stakes for this kind of change — keyboard shortcuts on a power-user flow, offline mode, multi-device parity, sign-out flush, confirm-on-destructive — that the branch's scope leaves out.
- **Gaps in the user flow.** Dead ends after a successful action, missing transitions between states, branches that fork without converging, modal flows that can be entered but not exited cleanly, async actions with no feedback, success states that don't tell the user what to do next.
- **Current limitations actively degrading UX.** Caps that are too low, polling that's too slow, lack of progress indication, copy that confuses, repeated re-entry, two-step flows that should be one, defaults that are wrong for the common case.
- **Reproducible behavioural bugs.** Not the static-analysis kind already covered under *Correctness* — the kind a user would file: "I clicked X and nothing happened", "the count is wrong after I do Y", "the page hangs when Z". Note repro steps and the observed-vs-expected, not just suspicion.
- **Friction & affordance issues.** Pre-conditions the user hits late, error states they have to guess their way out of, destructive actions without confirmation, status that's stale enough to mislead, ambiguous icons, jargon-heavy copy.
- **Brief-vs-reality gaps** (`Category: Brief-Gap`). Anything the brief/plan referenced by the branch's commits describes but the diff does not implement, or vice versa: shipped code that should have produced a brief but didn't.

Each finding here cites *where the gap manifests* — file/line if there is code on the branch, otherwise page route, IPC command name, or a clear repro path. Frame the recommendation as the smallest concrete change that closes the gap. Speculative product wishlist items belong at `Low` or `Nit`, not `High`.

**Build, packaging, release**
- New dependencies — license, size, native deps, supply-chain risk.
- CI changes — caching, parallelization, flake risk, secret exposure.
- Cross-platform: does it build & run on macOS, Windows, Linux for desktop targets?
- Code-signing / notarization implications.
- Migration story for existing users on older versions.

**Documentation**
- Do `docs/` references match reality after this branch?
- Is there a follow-up doc the branch *should* have updated but didn't?
- Are public APIs / IPC commands documented?

### Step 3 — Produce the report

Write the report to `docs/audits/<scope-slug>-branch-audit-<YYYY-MM-DD>[-rN].md`.

The same branch (or its successor branches against the same feature) may be audited again over time. **Reuse the same `<scope-slug>` for every audit of that surface so revisions sort together**, prepend the lineage header shown below, and link `Supersedes:` / `Superseded by:` between revisions. Do not invent a new slug when re-auditing. See "File naming, lineage & versioning" at the end of this guide for the full rules.

Use this structure (the lineage header is required):

```markdown
# Audit: <branch-name>

**Scope slug:** <scope-slug>
**Kind:** branch audit
**Date:** <YYYY-MM-DD>
**Revision:** r1
**Base:** <base-branch> @ <sha>
**Head:** <branch> @ <sha>
**Auditor:** <model/agent>
**Supersedes:** [<prev-audit-filename>](./<prev-audit-filename>.md) _or_ _none_
**Superseded by:** _none yet_  ← backfill when the next revision lands
**Related plans:** [<plan-filename>](./plans/<plan-filename>.md) _or_ _none yet_

## Branch intent
<3–5 line summary of what this branch is trying to accomplish>

## Verdict
<one of: ship-blocking issues / ship with follow-ups / safe to ship>
<one-sentence justification>

## Findings

For each finding:

### [SEV] <Short title>

- **Severity:** Critical | High | Medium | Low | Nit
- **Category:** Correctness | Errors | Concurrency | Perf | DB | Security | Architecture | Standards | Testing | Observability | UX | Product-Gap | Brief-Gap | Build | Docs
- **Location:** `path/to/file.rs:123-145`
- **Problem:** <what's wrong, quoting or describing the code>
- **Impact:** <what breaks, when, for whom>
- **Recommendation:** <concrete fix — code sketch if useful>
- **Effort:** S | M | L
```

### Step 4 — Severity rubric (use consistently)

- **Critical** — data loss, security hole, crash on common path, broken core flow, *or* a missing must-have the branch claims to ship without which the feature is unusable for its stated purpose. Must fix before merge.
- **High** — wrong behavior under realistic conditions, significant perf regression, missing error handling on a path that *will* fail, *or* a user-flow dead end / table-stakes gap that materially degrades what the branch ships. Fix before merge or have an explicit follow-up issue.
- **Medium** — works today but fragile, scales poorly, violates a project standard, missing tests for non-trivial logic, *or* a UX limitation users routinely hit but can work around.
- **Low** — minor cleanup, style, naming, doc gap, nice-to-have product improvement.
- **Nit** — purely cosmetic, optional, speculative product polish.

### Step 5 — Rules of engagement

- **Be specific.** Every finding cites a file and line range. No "consider improving error handling" without pointing to *where*.
- **No fabrication.** If you're not sure something is broken, mark it as "Needs verification" and say what to check.
- **No noise.** Don't restate what the code does. Don't list every `unwrap()` if they're in test-only code. Aggregate trivial nits.
- **Be honest about uncertainty.** If a concern depends on runtime data you can't see, say so.
- **Distinguish branch-introduced issues from pre-existing ones.** Pre-existing issues touched by the diff are fair game; unrelated pre-existing issues go in a separate "Out of scope" section.
- **Do not modify code in this pass.** Audit only. I will direct the fix pass separately.
- **Prefer fewer, higher-quality findings over an exhaustive nitpick list.** If you have >40 findings, you're probably over-reporting — re-triage.

When done, print the absolute path of the report file and a one-screen summary of the verdict and counts by severity.

## --- END AUDIT PROMPT ---

---

## 6. File naming, lineage & versioning

The same branch (or branches that re-attack the same feature) will be audited again over time, and audits drive plans which are themselves revised. Follow this convention so every revision sorts together, every artifact can be navigated forward and backward through its history, and no audit silently loses its lineage. **The same convention is repeated in `06-FEATURE_AUDIT.md` and `07-IMPLEMENTATION_PLAN.md` — keep all three in sync if you change it.**

### 6.1 Filenames

| Artifact | Path |
|---|---|
| Branch audit  | `docs/audits/<scope-slug>-branch-audit-<YYYY-MM-DD>[-rN].md` |
| Feature audit | `docs/audits/<scope-slug>-feature-audit-<YYYY-MM-DD>[-rN].md` |
| Module audit  | `docs/audits/<scope-slug>-module-audit-<YYYY-MM-DD>[-rN].md` |
| Plan          | `docs/audits/plans/<full-audit-basename>-plan-<YYYY-MM-DD>[-rN].md` |

- **`<scope-slug>`** — stable, kebab-case identifier of the thing being audited. For a branch audit this is usually the branch's slug (e.g. `feat-0015-document-model-phase1`) or the feature the branch attacks (e.g. `cloud-sync`) if multiple branches against the same feature will be audited over time. **Reuse the same slug forever for the same surface so files sort together.** Resist re-slugging when a feature is renamed; alphabetical lineage matters more than a perfectly fresh slug.
- **`<kind>` suffix** — exactly one of `branch-audit`, `feature-audit`, `module-audit`. The kind is part of the filename so a glob like `cloud-sync-*-audit-*.md` lists every revision of every kind for that scope at once.
- **`<YYYY-MM-DD>`** — ISO date the artifact is produced (the day the report is finished, not the latest commit on the branch).
- **`-rN`** — optional revision suffix (`-r2`, `-r3`, …). Use **only** when multiple audits of the same scope land on the same date (rare), or when a plan is re-issued against the **same** audit. Across different dates the date alone disambiguates — do not append `-r2` just because an earlier audit on a different day exists.
- **Plan filenames embed the full audit basename** (audit filename without `.md`) so the alphabetical sort pegs every plan to its audit. New audit ⇒ new plan filename, not `-rN` on the old plan.

### 6.2 Examples (one scope over time)

```
docs/audits/feat-0015-document-model-phase1-branch-audit-2026-05-16.md
docs/audits/plans/feat-0015-document-model-phase1-branch-audit-2026-05-16-plan-2026-05-16.md
docs/audits/plans/feat-0015-document-model-phase1-branch-audit-2026-05-16-plan-2026-05-19-r2.md   ← redesigned plan, SAME audit
docs/audits/feat-0015-document-model-phase1-branch-audit-2026-05-25.md                           ← re-audit before merge
docs/audits/plans/feat-0015-document-model-phase1-branch-audit-2026-05-25-plan-2026-05-25.md     ← new plan, new audit
```

### 6.3 Lineage header (required at the top of every audit and plan)

Add immediately under the top-level `# Title`:

```markdown
**Scope slug:** feat-0015-document-model-phase1
**Kind:** branch audit
**Date:** 2026-05-25
**Revision:** r1
**Base:** main @ <sha>
**Head:** feat/0015-document-model-phase1 @ <sha>
**Supersedes:** [feat-0015-document-model-phase1-branch-audit-2026-05-16.md](./feat-0015-document-model-phase1-branch-audit-2026-05-16.md)
**Superseded by:** _none yet_  ← backfill when the next revision lands
**Related plans:** [feat-0015-document-model-phase1-branch-audit-2026-05-25-plan-2026-05-25.md](./plans/feat-0015-document-model-phase1-branch-audit-2026-05-25-plan-2026-05-25.md)
```

Plans use the same block with `**Kind:** implementation plan` and `**Audit:** <link to audit>`.

### 6.4 Rules for re-auditing and re-planning

1. **Never rewrite a shipped audit or plan body.** Reports are immutable historical artifacts. The only allowed in-place edit is **backfilling** `Superseded by:` (and adding to `Related plans:`) when a successor lands. All substantive change goes in the successor.
2. **Producing a new audit of an existing scope:** create the new file with today's date, set its `Supersedes:` to the previous audit's filename, then backfill the previous audit's `Superseded by:` field to point here.
3. **Re-planning against the same audit:** create the new plan file with `-rN` and today's date, set `Supersedes:` on the new plan, backfill the old plan's `Superseded by:`, and append the new plan to the audit's `Related plans:` line.
4. **Re-auditing implicitly stales any open plan against the old audit.** Either close it out (rare) or replace it with a new plan pegged to the new audit — do not silently leave an orphan plan as live work.
5. **Don't delete superseded audits or plans.** They are the durable record of how the feature evolved.
6. **Slug stability beats slug freshness.** If your first audit picked `cloud-sync`, every subsequent audit of the same surface keeps `cloud-sync` even if a renamed feature folder would suggest `library-sync`. Refactoring the slug breaks the alphabetical sort.

### 6.5 Optional: `docs/audits/INDEX.md`

For projects with more than ~10 audits, keep a flat chronological index grouped by scope so the history is one click away. Append new entries at the top of each scope block; never reorder past entries.

```markdown
## cloud-sync
- 2026-08-04 — [cloud-sync-feature-audit-2026-08-04.md](./cloud-sync-feature-audit-2026-08-04.md) · [plan](./plans/cloud-sync-feature-audit-2026-08-04-plan-2026-08-05.md)
- 2026-05-17 — [cloud-sync-feature-audit-2026-05-17.md](./cloud-sync-feature-audit-2026-05-17.md) · [plan](./plans/cloud-sync-feature-audit-2026-05-17-plan-2026-05-17.md) _(superseded)_
```

---

## Tips

- For very large branches, run the audit in two passes: first pass scoped to one subsystem (e.g. `sync/`), second pass on another. Concatenate the reports.
- For a fix pass afterward, paste the report back and say: *"Fix all Critical and High findings. For each, after the fix, append a short note under the finding describing the change and the commit/file touched."*
- Keep the generated reports under `docs/audits/` — they're useful artifacts for PR reviews and post-mortems.
