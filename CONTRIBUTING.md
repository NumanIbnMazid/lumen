# Contributing to Lumen

Start with an issue describing the user-visible problem or proposed feature. For larger changes, agree on scope before implementation. Maintainers handle project-board fields and release decisions; contributors do not need access to production services or credentials.

## Set up

Follow the [README](README.md#start-from-source) prerequisites, then:

```sh
pnpm install --frozen-lockfile
pnpm desktop:personal
```

Use synthetic data or the attributed public fixtures. Do not test against someone else's recordings, transcript database, API keys or voice profiles. The optional managed service is not required for desktop contributions.

## Make a change

1. Work on a focused branch such as `fix/caption-timing` or `feat/export-format`.
2. Read [the repository rules](.rules/README.md) and the relevant architecture/feature brief. Maintainers coordinate the ticket and issue record for nontrivial work.
3. Include tests for changed behavior and update current user/operator documentation.
4. Use theme tokens for desktop UI and check daybreak and a dark theme, including keyboard focus and error states.
5. Run focused tests, then relevant package checks. Before handoff, run `pnpm verify` when the native toolchain is available; report skipped or failed checks accurately.
6. Use Conventional Commits and open a PR with the repository template. Preserve hooks and branch protection. Maintainers integrate through a reviewed PR.

Useful commands:

```sh
pnpm typecheck
pnpm test
cargo fmt --check
cargo clippy -- -D warnings
cargo nextest run
pnpm verify
```

Install `cargo-nextest` for the full native gate. TypeScript formatting uses Biome. There is no Python sidecar to install. Substantial features need a brief; add a changeset when the change affects a releasable package or the maintainer requests one.

Never include credentials, private audio, transcripts, names learned from private meetings, biometric templates or personal filesystem paths in issues, fixtures, commits or screenshots. See [SECURITY.md](SECURITY.md).

## License and attribution

The project is licensed under **AGPL-3.0-only**. Contributions must be compatible with that license. Retain third-party copyright and license notices. Do not add tool signatures to commits or documentation. Keep existing attribution intact; maintainers coordinate author metadata during review.
