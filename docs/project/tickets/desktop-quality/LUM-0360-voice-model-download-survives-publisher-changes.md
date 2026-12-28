# LUM-0360: Voice model download survives publisher changes

**Status:** Done
**Track:** desktop-quality
**Priority:** P1
**Type:** quality
**Owner:** Numan Ibn Mazid
**Created:** 2026-12-28
**Updated:** 2026-12-28
**Issue:** #595
**Landed:** commit ff01fb5d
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

- [x] An empty home folder downloads the model through the app's own code, and the file matches the pinned SHA-256.
- [x] Every leg of `scripts/speaker-harness.sh all` passes from an empty model folder.
- [x] A test fails if the address stops naming a fixed revision.
- [x] The update feed accepts signed `.rpm` packages and rejects changed ones.
- [x] v1.0.4 is published with `.dmg`, `.exe`, `.msi`, `.deb`, `.rpm` and `.AppImage` files.

## Verification

- [x] `pnpm ci:parity --commit <sha>`
- [x] The speaker harness from an empty model folder
- [x] A fresh download through the app's own code

## Risks / edge cases

- The model now comes from Hugging Face instead of GitHub. A network that blocks Hugging Face can't download it. The SHA-256 check still protects the contents.

## Owner review / decision

Turn on GitHub Actions for this repository so the workflow can build the `.msi` and `.rpm` files on Windows and Linux machines, as Earmark does. Standard runners are free for public repositories. A tagged release also needs the `TAURI_SIGNING_PRIVATE_KEY` secret, which only the owner can add.

## Notes / updates

- 2026-12-28: Found while running the speaker harness for PR #594. The address served a file with SHA-256 starting `ce2c5db3`, dated 2026-12-07. The pinned file is unchanged at an older revision of the author's model repository. The segmentation model still matches its pin. Selected no extra skills or agents, because the change is small and the existing gates cover it.
- 2026-12-28: From an empty model folder, the app's own code and the harness both downloaded the model, and both files matched the pin. Every harness leg passed: nspk, meeting, live, ami, rows and library. The ami leg first stopped on a 503 from the corpus server and passed with a checksum-verified copy from earlier the same day. The optional test `every_row_comes_back_as_the_reader_who_spoke_it` fails: one line of six comes back unnamed. It fails the same way on commit 76a7efe9, before PR #594, so neither change caused it. No required check runs that test. It needs its own ticket if the owner wants it settled.
- 2026-12-28: The owner approved GitHub Actions if it's free, then the merge and release. GitHub's billing page says standard runners are free in public repositories, and every workflow here uses standard runners, so Actions was turned on. All PR Checks and the Speaker harness passed on commit 398a140b. The first installer build failed on both Windows targets. On x64, NASM was installed but not added to the path. On ARM64, Rust 1.101.0 moved its build folders and ort-sys could not copy a library. The release workflow now adds NASM to the path and pins Rust 1.98.0, the version used for the local gate.
- 2026-12-28: PR Checks passed on commit f802ea53. The manual macOS build then failed because bash 3.2 rejects an empty array under `set -u`. Tagged builds always fill that array, so they were not affected. The owner added the update signing key as a repository secret.
- 2026-12-28: PR #596 merged as commit ff01fb5d after every hosted check passed.
- 2026-12-28: The owner asked to remove the tool credit lines from the commit history and authorized a force push to `main`. 641 credit lines were removed from 566 commit messages on all branches and tags. The files, authors and dates of every commit are unchanged. Commits made through GitHub lost their "Verified" badge. Commit ids in this repository's documents and comments now use the new ids. A full backup of the old history is kept outside the repository.
- 2026-12-28: The first signed v1.0.4 build passed on five of six targets, including the signing steps. The Intel Mac build stayed in the LLVM install step for over an hour, because Homebrew has no ready-made LLVM package for Intel Macs and compiled it from source. The run was cancelled before it created a release. The Intel build now uses the LLVM 18 that GitHub's runner image includes.
- 2026-12-28: GitHub had no free Apple silicon machine and dropped that build three times. The other five targets built and signed on GitHub from commit fecfa803. The Apple silicon files were built on the owner's Mac from the same files, and the owner signed the update archive.
- 2026-12-28: Published v1.0.4 as the latest release with 28 files. All 12 update signatures verify against the app's built-in key, GitHub's hashes match the local files, and the feed serves v1.0.4. Signed out, all 12 installer links work and a downloaded Mac installer matches its checksum. `pnpm ci:parity` passed on the pull request before the build workflow fixes, and PR Checks passed after them. Not tested: installation on real Windows or Linux computers, an update from v1.0.3, and a microphone recording with these installers.
