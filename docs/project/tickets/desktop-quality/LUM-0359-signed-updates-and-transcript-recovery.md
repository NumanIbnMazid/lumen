# LUM-0359: Signed desktop updates and transcript recovery

**Status:** In Progress
**Issue:** #593
**Created:** 2026-12-01
**Updated:** 2026-12-22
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
