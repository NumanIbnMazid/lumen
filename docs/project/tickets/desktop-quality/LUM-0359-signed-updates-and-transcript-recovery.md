# LUM-0359: Signed desktop updates and transcript recovery

**Status:** In Progress
**Issue:** #593
**Created:** 2026-12-01
**Updated:** 2026-12-01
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
