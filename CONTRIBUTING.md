# Contributing to Lumen

## Before you start

Read `docs/07-MAAGS.md` — every contribution follows the Map → Architect → Atomize → Generate → Sanitize process.

## Setup

```bash
git clone git@github.com:<you>/lumen.git
cd lumen
pnpm install
pnpm sidecar:install
pnpm verify
```

## Making a change

1. Open or find an issue.
2. Create a branch: `feat/<slug>` / `fix/<slug>` / `chore/<slug>`.
3. For anything beyond a trivial one-file fix: skim **impact analysis** in [`docs/guides/01-DEVELOPER_GUIDE.md`](docs/guides/01-DEVELOPER_GUIDE.md) §7.5 — list affected user flows and contracts so existing behavior is not dropped accidentally.
4. Write a brief in `briefs/NNNN-<slug>.md` before writing code (substantial features).
5. Follow TDD: failing test first, then implementation. **New features must include automated tests** at the right layer (see [`docs/07-DEVELOPMENT.md`](docs/07-DEVELOPMENT.md) §4).
6. Commit with [Conventional Commits](https://www.conventionalcommits.org/).
7. Add a changeset: `pnpm changeset`.
8. **Open a pull request to `main`** using the template — do not merge feature work by pushing directly to `main`. **All CI checks must pass** on the PR before merge.

## Code style

- TypeScript: `biome check` enforces everything.
- Rust: `cargo fmt` + `cargo clippy -- -D warnings`.
- Python: `ruff check` + `mypy`.

## Architecture rules

Never break the invariants in `docs/10-CLAUDE_CODE_BRIEF.md` Section 3. If in doubt, ask in the issue before writing code.

## License

By contributing you agree your changes are licensed under AGPL-3.0.
