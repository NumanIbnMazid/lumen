# Branch Audit Prompt

A reusable prompt you can feed to an AI agent (Claude Code, Cursor, etc.) to perform a deep, multi-dimensional audit of the current branch and produce actionable findings.

---

## How to use

1. Check out the branch you want audited.
2. Open an AI coding agent in the repo root.
3. Copy everything inside the `--- BEGIN AUDIT PROMPT ---` / `--- END AUDIT PROMPT ---` block below and paste it as your first message.
4. (Optional) Append scope hints, e.g. "focus on the sync layer" or "skip docs-only changes".
5. Let the agent produce the audit report. Triage the findings, then ask it to apply fixes for the ones you accept.

---

## --- BEGIN AUDIT PROMPT ---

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

Write the report to `docs/audits/<branch-name>-audit-<YYYY-MM-DD>.md` with this structure:

```markdown
# Audit: <branch-name>

**Date:** <YYYY-MM-DD>
**Base:** <base-branch> @ <sha>
**Head:** <branch> @ <sha>
**Auditor:** <model/agent>

## Branch intent
<3–5 line summary of what this branch is trying to accomplish>

## Verdict
<one of: ship-blocking issues / ship with follow-ups / safe to ship>
<one-sentence justification>

## Findings

For each finding:

### [SEV] <Short title>

- **Severity:** Critical | High | Medium | Low | Nit
- **Category:** Correctness | Errors | Concurrency | Perf | DB | Security | Architecture | Standards | Testing | Observability | UX | Build | Docs
- **Location:** `path/to/file.rs:123-145`
- **Problem:** <what's wrong, quoting or describing the code>
- **Impact:** <what breaks, when, for whom>
- **Recommendation:** <concrete fix — code sketch if useful>
- **Effort:** S | M | L
```

### Step 4 — Severity rubric (use consistently)

- **Critical** — data loss, security hole, crash on common path, broken core flow. Must fix before merge.
- **High** — wrong behavior under realistic conditions, significant perf regression, missing error handling on a path that *will* fail. Fix before merge or have an explicit follow-up issue.
- **Medium** — works today but fragile, scales poorly, violates a project standard, missing tests for non-trivial logic.
- **Low** — minor cleanup, style, naming, doc gap.
- **Nit** — purely cosmetic, optional.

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

## Tips

- For very large branches, run the audit in two passes: first pass scoped to one subsystem (e.g. `sync/`), second pass on another. Concatenate the reports.
- For a fix pass afterward, paste the report back and say: *"Fix all Critical and High findings. For each, after the fix, append a short note under the finding describing the change and the commit/file touched."*
- Keep the generated reports under `docs/audits/` — they're useful artifacts for PR reviews and post-mortems.
