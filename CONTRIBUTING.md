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
3. Write a brief in `briefs/NNNN-<slug>.md` before writing code.
4. Follow TDD: failing test first, then implementation.
5. Commit with [Conventional Commits](https://www.conventionalcommits.org/).
6. Add a changeset: `pnpm changeset`.
7. Open a PR using the template.

## Code style

- TypeScript: `biome check` enforces everything.
- Rust: `cargo fmt` + `cargo clippy -- -D warnings`.
- Python: `ruff check` + `mypy`.

## Architecture rules

Never break the invariants in `docs/10-CLAUDE_CODE_BRIEF.md` Section 3. If in doubt, ask in the issue before writing code.

## License

By contributing you agree your changes are licensed under AGPL-3.0.
