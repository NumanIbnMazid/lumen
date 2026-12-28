# LUM-0360: Voice model download survives publisher changes

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P1
**Type:** quality
**Owner:** Numan Ibn Mazid
**Created:** 2026-12-28
**Updated:** 2026-12-28
**Issue:** #595
**Landed:**
**Related:** LUM-0359 / #593, LUM-0067, LUM-0243 / #305

## Problem

Lumen downloads its voice model the first time it needs to recognise a speaker. It checks the file against a fixed SHA-256 and refuses anything else. On 2026-12-07 the publisher replaced the file at the address Lumen uses, so the check fails on every new installation. Every released version is affected, including v1.0.3. Computers that already saved the original model still work.

Without the model, a recording continues, but Lumen has no voice evidence. It can't match a returning speaker or work out the speakers of a saved meeting again. Speaker labels from the caption provider still arrive.

`scripts/speaker-harness.sh` uses the same address, so the speaker regression gate also stops before it tests anything.

## Goals

- New installations can download the voice model again.
- A later change by the publisher can't break the download in the same way.
- Voice profiles saved with the original model stay valid.

## Non-goals

- Moving to the replacement model. It is a different file, so it would need new accuracy measurements.
- Changing how a missing model is reported in the interface.

## Scope

### In scope

- Download the original file from a fixed revision of the same author's model repository. Keep the pinned SHA-256.
- Use the same address in the speaker harness.
- Prepare v1.0.4, because released versions can't receive the new address any other way.
- Add `.rpm` packages to the release workflow and update feed. With the `.msi` files the workflow already declares, Lumen then ships the installer types that the owner's Earmark releases ship.

### Out of scope

- Running the release workflow. GitHub Actions is turned off, and turning it on is the owner's decision.

## Implementation plan

- `apps/desktop/src-tauri/src/speaker_engine/embedder.rs`: use the fixed revision and test that the address names one.
- `scripts/speaker-harness.sh`: use the same address.
- `.github/workflows/release.yml`, `scripts/release-updates.mjs` and its test: build, sign and list `.rpm` packages.
- `README.md`, `apps/website-docs/quickstart.md`: list the `.msi` and `.rpm` files.
- Version manifests: 1.0.4.

## Data model / migrations

None. The model bytes and the stored model tag don't change.

## Acceptance criteria

- [ ] An empty home folder downloads the model through the app's own code, and the file matches the pinned SHA-256.
- [ ] Every leg of `scripts/speaker-harness.sh all` passes from an empty model folder.
- [ ] A test fails if the address stops naming a fixed revision.
- [ ] The update feed accepts signed `.rpm` packages and rejects changed ones.
- [ ] v1.0.4 is published with `.dmg`, `.exe`, `.msi`, `.deb`, `.rpm` and `.AppImage` files.

## Verification

- [ ] `pnpm ci:parity --commit <sha>`
- [ ] The speaker harness from an empty model folder
- [ ] A fresh download through the app's own code

## Risks / edge cases

- The model now comes from Hugging Face instead of GitHub. A network that blocks Hugging Face can't download it. The SHA-256 check still protects the contents.

## Owner review / decision

Turn on GitHub Actions for this repository so the workflow can build the `.msi` and `.rpm` files on Windows and Linux machines, as Earmark does. Standard runners are free for public repositories. A tagged release also needs the `TAURI_SIGNING_PRIVATE_KEY` secret, which only the owner can add.

## Notes / updates

- 2026-12-28: Found while running the speaker harness for PR #594. The address served a file with SHA-256 starting `ce2c5db3`, dated 2026-12-07. The pinned file is unchanged at an older revision of the author's model repository. The segmentation model still matches its pin. Selected no extra skills or agents, because the change is small and the existing gates cover it.
