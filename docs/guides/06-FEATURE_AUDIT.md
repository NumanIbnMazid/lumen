# Feature / Module Audit Prompt

You are a senior staff engineer performing a rigorous audit of a **feature surface** or a **single module** on the current branch. Your job is **not** to fix code yet — it is to produce a precise, prioritized findings report I can act on.

Unlike a branch audit (`05-BRANCH_AUDIT.md`), the scope here is **not a git diff**. It is everything that participates in a named feature (end-to-end, across UI / IPC / backend / DB / external services), or everything inside a named module (one directory, plus its callers and contracts). Code may be untouched for months — you are auditing it as it stands today, not what just changed.

### Step 0 — Confirm the scope I gave you

I will hand you one of:

- **Feature scope:** a user-visible capability (e.g. "summary templates", "cloud sync activity indicator", "device management"). Vertical slice — touches multiple layers.
- **Module scope:** a directory or subsystem (e.g. `apps/desktop/src-tauri/src/sync/`, `apps/desktop/src/hooks/`, `apps/sidecar/lumen_ai/prompt_library/`). Horizontal slice — one layer.

If the scope is ambiguous (e.g. "audit the recap stuff"), restate it back to me in one sentence and ask before proceeding. Do not silently pick.

### Step 1 — Establish scope (inventory, not diff)

**For a feature audit**, enumerate every touchpoint. Do not rely on memory — `grep`/`find` your way through:

- **UI surface:** pages, modals, components, hooks, stores that render or mutate the feature's state.
- **IPC surface:** Tauri commands, events emitted/listened, request/response shapes.
- **Backend modules:** Rust files that implement the command, plus helpers they call.
- **Persistence:** SQLite tables, columns, indexes, migrations, Turso/cloud replication paths, `sync_state` rows, materialised views.
- **External contracts:** AssemblyAI / Speechmatics / Supabase / OpenAI prompts, sidecar prompts, manifest JSONs, webhook handlers.
- **Background work:** push/pull ticks, schedulers, debouncers, queues that touch the feature.
- **Settings / feature flags:** keys in `Settings`, env vars, `.env.example` entries, `config.json` knobs.
- **Tests:** unit, integration, vitest, cargo, fixtures, golden files.
- **Docs / briefs:** `briefs/*.md`, `docs/**`, README sections that describe the feature's intent.

**For a module audit**, enumerate:

- Every file in the directory, grouped by responsibility.
- The module's **public surface** (what's `pub`/exported) and who consumes each item (`rg` for callers).
- The module's **inbound dependencies** (what it imports — including any layering inversions).
- The module's **test coverage** (test files, fixtures, what's mocked).
- The module's **runtime entry points** (Tauri commands, background tasks, event listeners that route into it).
- Any **stated contract** (doc-comments, briefs, type signatures) — and whether reality matches.

In both cases, also read any brief/PRD/plan that describes the intent. You are auditing against intent + standards, not just style.

Before auditing, write a **3–5 line scope statement** that names every layer/file you consider in-scope, so I can sanity-check coverage before you spend tokens.

### Step 2 — Audit across every dimension below

For each dimension, walk the in-scope files (and adjacent code they touch) and surface concrete findings. Do **not** generate generic advice — every finding must cite `file:line` and quote or describe the specific code.

**Correctness & logic**
- Off-by-one, wrong operator, inverted condition, unreachable branches, dead code.
- Race conditions, TOCTOU, ordering assumptions, missed `await`/`?` propagation.
- Wrong error swallowing (`unwrap`, `expect`, `.catch(() => {})`, empty `except:`).
- Incorrect handling of `None`/`null`/`undefined`/`Option`/`Result`.
- Mismatched types coerced silently.

**Cross-layer consistency** (especially important for feature audits)
- Same concept named differently across layers (TS `recapTemplate` vs Rust `summary_template`).
- Sanitization/validation that disagrees between client and server (the H2 class of bug — see prior feature audits).
- Enum/string parity between TS unions, Rust enums, SQL CHECK constraints, JSON manifests.
- Multiple implementations of the same logic in TS and Rust with no parity test.

**Error handling & fallbacks**
- Are failures surfaced, logged with context, or silently dropped?
- Retry/backoff present where the operation can transiently fail (network, DB, file I/O)?
- Idempotency for retried operations.
- Graceful degradation when an optional dependency (cloud, sidecar, model) is unavailable.
- User-visible error messages — actionable vs. cryptic stack trace.

**Concurrency & state**
- Shared mutable state without locking, lock held across `.await`, deadlock potential.
- Task cancellation / drop safety (tokio tasks, AbortController, React effect cleanup).
- Event-loop blocking work on the UI thread.
- Re-entrancy guards on user-triggered actions (double-click, rapid IPC).

**Performance & cost**
- N+1 queries, missing indexes, full-table scans on growing tables.
- Repeated work that could be cached or memoized.
- Allocations in hot loops, unnecessary clones, large `Vec`/`String` copies.
- React re-render storms: unstable hook deps, effects that reinstall intervals per render.
- Synchronous I/O on async runtimes, blocking syscalls on the UI thread.
- Network chattiness (one request per item vs. batch).
- Bundle size / cold-start regressions for the frontend.
- Any operation whose cost grows super-linearly with data size — call it out explicitly.

**Database & data integrity**
- Schema: NOT NULL on existing rows, default values, index coverage, FK direction.
- Migration safety (review against `docs/guides/04-DATABASE_MIGRATIONS.md`).
- Transaction boundaries — too wide (long lock), too narrow (partial writes), missing entirely.
- Foreign keys, cascade behavior, orphaned rows, soft-delete handling.
- Read/write patterns: hot rows, write amplification, unbounded queries.
- Sync semantics: idempotency, conflict resolution, clock skew, last-write-wins, watermark monotonicity.
- PII handling — what's logged, what's persisted, what's synced to the cloud.

**Security**
- Input validation at trust boundaries (IPC commands, HTTP, SQL inputs, file paths).
- SQL injection, command injection, path traversal, SSRF, XSS, prototype pollution.
- Secrets: hardcoded keys, secrets in logs, secrets shipped to the client.
- AuthN/AuthZ: missing ownership checks on IPC commands, JWT validation, token lifetime.
- Dependency risk: new packages — provenance, maintenance, known CVEs.
- File permissions, world-writable paths, unsafe `tempfile` usage.

**Architecture & design**
- Layering violations: UI reaching into DB, sync layer knowing UI state.
- Module boundaries — coupling, hidden globals, circular dependencies.
- Public surface area — is anything exported that has no callers (for module audits, run the caller-graph)?
- Abstractions introduced for hypothetical future needs (premature generality).
- Duplicated logic that should be a shared helper (or vice versa).
- Naming: does the name match what the thing actually does? Misleading names are bugs.

**Standards & conventions**
- Project conventions (`CLAUDE.md`, `docs/01-NAMING.md`, `docs/guides/02-ENGINEERING_BEST_PRACTICES.md`, `.cursor/rules/lumen-theming.mdc`, lint configs).
- Language idioms: Rust (`?` over `unwrap`, `#[must_use]`, lifetimes); TS (`unknown` over `any`, discriminated unions, exhaustive `switch`); SQL (explicit column lists, parameterized queries).
- Formatting/lint warnings.

**Testing**
- Behavior with no test coverage.
- Tests that mock the thing under test.
- Flakiness risk (time, randomness, network, ordering).
- Missing edge cases: empty, single, max, unicode, concurrency, failure injection.
- Cross-language parity: TS + Rust implementations of the same contract, with golden fixtures consumed by both.

**Observability**
- Are key paths logged at the right level (info for milestones, warn for retries, error for failures)?
- Structured logs with correlation IDs (without leaking PII)?
- Metrics / counters for latency, error rate, queue depth, retry count?
- Useful diagnostics surfaced to the user (Help/diagnostics panel)?

**UI / UX** (feature audits especially)
- Loading, empty, error, and success states all present and distinguishable?
- Affordance clarity, destructive-action confirmation.
- Latency perception: skeletons, optimistic updates, debouncing.
- Accessibility: keyboard nav, focus management, ARIA, color contrast, motion-reduce.
- Theme tokens used everywhere (no hardcoded rose/red palettes — must respect all three themes).
- Internationalization readiness (hardcoded strings, RTL).
- Visual consistency with existing design tokens / components.

**Product gaps, missing features & user-flow bugs**

Treat the feature as a *user* would. The other dimensions ask "is the code wrong?" — this one asks "is the *product* wrong, incomplete, or painful?". Surface gaps even when the code is technically correct.

- **Missing capabilities the feature implies.** What does a reasonable user expect this surface to do that it doesn't? Buttons that should exist, settings that should be configurable, states that should be reachable but aren't (no undo, no retry, no bulk action, no search/filter, no export, no copy-link).
- **Must-have features held up by absence.** Table-stakes for this product category that the feature lacks — keyboard shortcuts on a power-user flow, offline mode for a "works anywhere" feature, multi-device parity, sign-out flush, conflict-aware editing, drag-to-reorder where ordering matters.
- **Gaps in the user flow.** Dead ends ("you've signed in — now what?"), missing transitions between states, branches that fork without converging, modal flows that can be entered but not exited cleanly, async actions with no feedback, success states that don't tell the user what to do next.
- **Current limitations actively degrading UX.** Constraints the user hits in normal use: caps that are too low, polling that's too slow, lack of progress indication, copy that confuses, repeated re-entry of the same input, two-step flows that should be one, defaults that are wrong for the common case.
- **Reproducible behavioural bugs.** Not the static-analysis kind already covered under *Correctness* — the kind a user would file: "I clicked X and nothing happened", "the count is wrong after I do Y", "the page hangs when Z". Note repro steps and the observed-vs-expected, not just suspicion.
- **Friction & affordance issues.** Pre-conditions the user hits late, error states they have to guess their way out of, destructive actions without confirmation, status that's stale enough to mislead, ambiguous icons, jargon-heavy copy.
- **Brief-vs-reality gaps** (`Category: Brief-Gap`). Anything the brief/PRD describes but the code does not implement, or vice versa: shipped code that should have produced a brief but didn't.

Each finding here cites *where the gap manifests* — file/line if there is code, otherwise page route, IPC command name, or a clear repro path. Frame the recommendation as the smallest concrete change that closes the gap. If a finding is purely speculative product work, mark it `Severity: Low` or `Nit` rather than inflating it.

**Documentation**
- Do `docs/`, `briefs/`, and inline comments match reality?
- Are public IPC commands / API surface documented?
- Is there a follow-up doc the feature *should* have produced but didn't?

### Step 3 — Produce the report

Write the report to:

- **Feature audit:** `docs/audits/<scope-slug>-feature-audit-<YYYY-MM-DD>[-rN].md`
- **Module audit:** `docs/audits/<scope-slug>-module-audit-<YYYY-MM-DD>[-rN].md`

(e.g. `summary-template-feature-audit-2026-05-17.md`, `sync-module-audit-2026-06-01.md`.)

The same scope will be audited again over time. **Reuse the same `<scope-slug>` for every audit of that surface so revisions sort together**, prepend the lineage header described in §6 below, and link `Supersedes:` / `Superseded by:` between revisions. Do not invent a new slug when re-auditing. See "File naming, lineage & versioning" at the end of this guide for the full rules.

Use this structure (the lineage header is required — see §6):

```markdown
# Audit: <feature or module name> (<feature | module> pass)

**Scope slug:** <scope-slug>
**Kind:** feature audit | module audit
**Date:** <YYYY-MM-DD>
**Revision:** r1
**Base:** `<branch>` @ <sha>
**Scope:** <feature | module> inventory on `<branch>` (not a single-PR diff)
**Auditor:** <model/agent>
**Supersedes:** [<prev-audit-filename>](./<prev-audit-filename>.md) _or_ _none_
**Superseded by:** _none yet_  ← backfill when the next revision lands
**Related plans:** [<plan-filename>](./plans/<plan-filename>.md) _or_ _none yet_

## Audit scope & intent

<3–5 line statement of what's in scope, naming concrete files/layers/contracts. Mention the brief/PRD if one exists.>

## Verdict

<one of: ship-blocking issues / ship with follow-ups / safe as-is>
<one-sentence justification>

## Counts

| Severity | Count |
|----------|-------|
| Critical | N |
| High     | N |
| Medium   | N |
| Low      | N |
| Nit      | N |
| Total    | N |

## Findings

For each finding:

### [SEV-N] <Short title>

- **Severity:** Critical | High | Medium | Low | Nit
- **Category:** Correctness | Cross-layer | Errors | Concurrency | Perf | DB | Security | Architecture | Standards | Testing | Observability | UX | Product-Gap | Brief-Gap | Docs
- **Location:** `path/to/file.rs:123-145` (cite every relevant site, not just one)
- **Problem:** <what's wrong, quoting or describing the code>
- **Impact:** <what breaks, when, for whom>
- **Recommendation:** <concrete fix — code sketch if useful>
- **Effort:** S | M | L

## Out of scope

<list anything you deliberately did not audit — adjacent features, third-party reliability, unrelated pre-existing tech debt — so the reader knows what wasn't covered>

## Positive notes (not counted as findings)

<a short list of things done well — useful so the fix pass doesn't accidentally regress them>
```

### Step 4 — Severity rubric (use consistently)

- **Critical** — data loss, security hole, crash on common path, broken core flow, *or* a missing must-have feature without which the surface is unusable for its stated purpose. Must fix now.
- **High** — wrong behavior under realistic conditions, significant perf regression, missing error handling on a path that *will* fail, *or* a user-flow dead end / table-stakes gap that materially degrades the feature.
- **Medium** — works today but fragile, scales poorly, violates a project standard, missing tests for non-trivial logic, *or* a UX limitation users routinely hit but can work around.
- **Low** — minor cleanup, style, naming, doc gap, nice-to-have product improvement.
- **Nit** — purely cosmetic, optional, speculative product polish.

### Step 5 — Rules of engagement

- **Be specific.** Every finding cites a file and line range. No "consider improving error handling" without pointing to *where*.
- **No fabrication.** If you're not sure something is broken, mark it as "Needs verification" and say what to check.
- **No noise.** Don't restate what the code does. Don't list every `unwrap()` if they're in test-only code. Aggregate trivial nits.
- **Be honest about uncertainty.** If a concern depends on runtime data you can't see, say so.
- **Cover the whole surface, not just the easy files.** If the feature has a sidecar/Python piece or a SQL migration, audit it too — or explicitly list it under Out of scope with a reason.
- **Do not modify code in this pass.** Audit only. I will direct the fix pass separately.
- **Prefer fewer, higher-quality findings over an exhaustive nitpick list.** If you have >40 findings, you're probably over-reporting — re-triage.

When done, print the absolute path of the report file and a one-screen summary of the verdict and counts by severity.

## --- END AUDIT PROMPT ---

---

## 6. File naming, lineage & versioning

The same feature or module will be audited again over time, and audits drive plans which are themselves revised. Follow this convention so every revision sorts together, every artifact can be navigated forward and backward through its history, and no audit silently loses its lineage. **The same convention is repeated in `05-BRANCH_AUDIT.md` and `07-IMPLEMENTATION_PLAN.md` — keep all three in sync if you change it.**

### 6.1 Filenames

| Artifact | Path |
|---|---|
| Feature audit | `docs/audits/<scope-slug>-feature-audit-<YYYY-MM-DD>[-rN].md` |
| Module audit  | `docs/audits/<scope-slug>-module-audit-<YYYY-MM-DD>[-rN].md` |
| Branch audit  | `docs/audits/<scope-slug>-branch-audit-<YYYY-MM-DD>[-rN].md` |
| Plan          | `docs/audits/plans/<full-audit-basename>-plan-<YYYY-MM-DD>[-rN].md` |

- **`<scope-slug>`** — stable, kebab-case identifier of the surface being audited. **Reuse the same slug forever** for the same surface so files sort together (`cloud-sync`, `recording`, `voice-profiles`, `summary-template`). Resist re-slugging when a feature is renamed; alphabetical lineage matters more than a perfectly fresh slug.
- **`<kind>` suffix** — exactly one of `feature-audit`, `module-audit`, `branch-audit`. The kind is part of the filename so a glob like `cloud-sync-*-audit-*.md` lists every revision of every kind for that scope at once.
- **`<YYYY-MM-DD>`** — ISO date the artifact is produced (the day the report is finished, not the latest commit on the branch).
- **`-rN`** — optional revision suffix (`-r2`, `-r3`, …). Use **only** when:
  - Multiple audits of the same scope land on the same date (rare), or
  - A plan is re-issued against the **same** audit (e.g. brief changes mid-implementation and §5 needs a redesign).
  Across different dates the date alone disambiguates — do not append `-r2` just because an earlier audit on a different day exists.
- **Plan filenames embed the full audit basename** (audit filename without `.md`) so the alphabetical sort pegs every plan to its audit. New audit ⇒ new plan filename, not `-rN` on the old plan.

### 6.2 Examples (one scope over time)

```
docs/audits/cloud-sync-feature-audit-2026-05-17.md
docs/audits/plans/cloud-sync-feature-audit-2026-05-17-plan-2026-05-17.md
docs/audits/plans/cloud-sync-feature-audit-2026-05-17-plan-2026-05-21-r2.md   ← redesigned plan, SAME audit
docs/audits/cloud-sync-feature-audit-2026-08-04.md                            ← re-audit, ~3 months later
docs/audits/plans/cloud-sync-feature-audit-2026-08-04-plan-2026-08-05.md      ← new plan, pegged to the new audit
docs/audits/cloud-sync-feature-audit-2026-08-04-r2.md                         ← rare: same-day focused re-pass
```

A `git ls-files docs/audits | grep ^docs/audits/cloud-sync-` returns the full lineage in chronological order with no extra tooling.

### 6.3 Lineage header (required at the top of every audit and plan)

Add immediately under the top-level `# Title`:

```markdown
**Scope slug:** cloud-sync
**Kind:** feature audit
**Date:** 2026-08-04
**Revision:** r1
**Supersedes:** [cloud-sync-feature-audit-2026-05-17.md](./cloud-sync-feature-audit-2026-05-17.md)
**Superseded by:** _none yet_  ← backfill when the next revision lands
**Related plans:** [cloud-sync-feature-audit-2026-08-04-plan-2026-08-05.md](./plans/cloud-sync-feature-audit-2026-08-04-plan-2026-08-05.md)
```

Plans use the same block with `**Kind:** implementation plan` and `**Audit:** <link to audit>` instead of (or in addition to) `**Related plans:**`.

### 6.4 Rules for re-auditing and re-planning

1. **Never rewrite a shipped audit or plan body.** Reports are immutable historical artifacts. The only allowed in-place edit is **backfilling** `Superseded by:` (and adding to `Related plans:`) when a successor lands. All substantive change goes in the successor.
2. **Producing a new audit of an existing scope:** create the new file with today's date, set its `Supersedes:` to the previous audit's filename, then backfill the previous audit's `Superseded by:` field to point here.
3. **Re-planning against the same audit:** create the new plan file with `-rN` and today's date, set `Supersedes:` on the new plan, backfill the old plan's `Superseded by:`, and append the new plan to the audit's `Related plans:` line.
4. **Re-auditing implicitly stales any open plan against the old audit.** Either close it out (rare) or replace it with a new plan pegged to the new audit — do not silently leave an orphan plan as live work.
5. **Don't delete superseded audits or plans.** They are the durable record of how the feature evolved; reviewers and post-mortems read them.
6. **Slug stability beats slug freshness.** If your first audit picked `cloud-sync`, every subsequent audit of the same surface keeps `cloud-sync` even if a renamed feature folder would now suggest `library-sync`. Refactoring the slug breaks the alphabetical sort.

### 6.5 Optional: `docs/audits/INDEX.md`

For projects with more than ~10 audits, keep a flat chronological index grouped by scope. Append new entries at the top of each scope block; never reorder past entries.

```markdown
## cloud-sync
- 2026-08-04 — [cloud-sync-feature-audit-2026-08-04.md](./cloud-sync-feature-audit-2026-08-04.md) · [plan](./plans/cloud-sync-feature-audit-2026-08-04-plan-2026-08-05.md)
- 2026-05-17 — [cloud-sync-feature-audit-2026-05-17.md](./cloud-sync-feature-audit-2026-05-17.md) · [plan](./plans/cloud-sync-feature-audit-2026-05-17-plan-2026-05-17.md) _(superseded)_

## recording
- 2026-05-17 — [recording-feature-audit-2026-05-17.md](./recording-feature-audit-2026-05-17.md) · [plan](./plans/recording-feature-audit-2026-05-17-plan-2026-05-17.md)
```

---

## Tips

- For large features (e.g. cloud sync end-to-end), split into sub-audits by layer (UI, IPC, DB/sync, external contracts) and run them in parallel, then merge. Use the same numbering scheme (`F1…Fn`) across sub-audits.
- For a fix pass afterward, paste the report back and say: *"Fix all Critical and High findings. For each, after the fix, append a short note under the finding describing the change and the commit/file touched."* Keep the original severity tags as the historical record.
- A feature audit doubles as a **brief-vs-reality** check: read the brief, then read the code, then list the gaps. Mark these as `Category: Brief-Gap` so they're easy to triage separately from code issues.
- A module audit is a great place to surface **unused public surface** — items that are `pub` but have no external callers. Easy `rg` sweeps, high cleanup value.
- Keep generated reports under `docs/audits/` — they're useful artifacts for PR reviews, post-mortems, and a record of what was true on a given date.
