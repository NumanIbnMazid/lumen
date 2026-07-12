## What
<!-- One-paragraph summary of the change. -->

## Why
<!-- Link to the MAAGS brief: `briefs/<slug>.md` -->

## How
<!--
- bullet 1
- bullet 2
- bullet 3
-->

## Test evidence
- **Unit:** <!-- file paths -->
- **Integration:** <!-- fixture used -->
- **Manual:** <!-- screen capture or description -->

## Risk
<!-- What could break; what's mitigated. -->

## Docs updated
- [ ] Relevant `docs/` sections updated in this PR
- [ ] Changeset added (`pnpm changeset`)
- [ ] Brief checkboxes marked done

## Redesign / UI acceptance gate
<!-- Required when the PR changes any desktop / dashboard / landing surface. Delete this section for non-UI PRs. See docs/guides/08-TESTING.md → "Design-system regression gates" (LUM-0042). -->
- [ ] `pnpm verify` green (biome + version manifests + tsc + TS unit + `cargo fmt`/`clippy`/`nextest`)
- [ ] Design-system gates pass (run under `pnpm test`): theme-token completeness, **no dangling `var(--lumen-*)`**, accent-preset completeness
- [ ] **Zero hardcoded brand colors** — colors go through `--lumen-*` tokens, not inline hex
- [ ] Before/after screenshots for every changed surface, in **light + dark**
- [ ] Legible with **reduced-motion**, **reduced-transparency**, and **high-contrast** OS settings (glass forced opaque)
