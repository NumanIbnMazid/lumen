# LUM-0359: Signed desktop updates and transcript recovery

**Status:** In Review
**Issue:** #593
**Landed:** commit 13a8bd2c
**Created:** 2026-12-01
**Updated:** 2026-12-28
**Owner:** Numan Ibn Mazid
**Track:** desktop-quality
**Priority:** P1
**Type:** feature

## Scope and acceptance

Personal desktop installations need signed updates from published releases, reliable rendering of Bengali interim captions, and recap recovery after a provider error. Discover, download and install updates with signature checks and recording protection. Keep existing library data in place. Publish version metadata with the signed installers.

## Implementation and verification

Coordinate independent desktop update, live rendering and recap investigations. Check the release pipeline against Tauri's updater contract, run synthetic caption and recap regressions, and verify the integrated application.

Use Soniox STT v6 for personal and managed live transcription. Update the offline evaluation adapter to request the v6 async model. Verify both live configuration builders and preserve historical score records.

Fix excess speaker identities when reanalyzing saved recordings. Preserve manual decisions and distinguish weak acoustic evidence from a new person. Support a known count for a single run, and measure assigned lines as well as speaker count.

Focused checks cover Bengali partial rendering in WebKit and Chromium, saved transcript reuse after a failed recap, and signed release selection with an optional prerelease channel. A disposable macOS app passed native update replacement with the release signing key. The saved-speaker regressions exercise local public audio with a decoy enrolled voice, short turns, stale automatic labels, and reader corrections. The installable candidate is tracked in PR #594.

2026-12-22: Signed macOS builds enable Hardened Runtime, which requires `com.apple.security.device.audio-input` in bundled entitlements so CoreAudio does not deliver zeroed microphone buffers while ScreenCaptureKit continues capturing system audio. Add `apps/desktop/src-tauri/Entitlements.plist`, reference it from `tauri.conf.json`, preflight and prompt for `AVCaptureDevice` microphone authorization before opening `cpal` input streams on macOS, fail closed with `CAPTURE_PERMISSION` when microphone access is denied or restricted, and classify clean empty live-caption sessions without reporting an unknown failure. Selected `natural-writing` for owner-facing updates and an independent `research` subagent for code review.

2026-12-28: The owner asked to publish the current installers as the latest release and to make the public pages complete. Scope added: publish v1.0.3 as the stable latest release, show download counts, replace the README and setup guide, and add screenshots of the real interface with invented data. The v1.0.3 packages were built on 2026-12-22 from commit 2bc1a36b. On 2026-12-28 every step of the repository gate passed on that commit: 3,320 TypeScript tests and 2,608 Rust tests. The macOS and Windows update signatures match the public key in the app. The four Linux packages have no update signature yet, so Linux needs a manual install until the owner signs them. Selected the browser design-QA lane for screenshots, because it uses synthetic data and never opens a library. Selected no delegated agents, because the work is sequential documentation and release checks.

2026-12-28: Published v1.0.3 as the latest stable release from commit 2bc1a36b. All 16 uploaded file hashes match the local copies. Signed out, the release page, download links, update feed, badges, README and setup guide load, and a downloaded installer matches its checksum. Older release pages now point to the latest version. Remaining: merge PR #594 so the new README reaches the repository front page, sign the Linux packages for automatic updates, and test installation on real Windows and Linux computers and a microphone recording with v1.0.3.

2026-12-28: PR #594 merged as commit 13a8bd2c. Remaining: test installation on real Windows and Linux computers, and a full microphone recording on macOS.
