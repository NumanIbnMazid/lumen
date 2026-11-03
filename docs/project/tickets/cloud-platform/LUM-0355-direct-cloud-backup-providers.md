# LUM-0355: Connect personal cloud drives with verified uploads

**Status:** Todo
**Issue:** #581
**Created:** 2026-11-04
**Updated:** 2026-11-04
**Owner:** Numan Ibn Mazid
**Track:** cloud-platform
**Priority:** P1
**Type:** feature
**Related:** LUM-0354 / #579; LUM-0349 / #566

## Problem
A Google Drive, OneDrive or Dropbox desktop folder only proves a local write. Users also want an explicit cloud account connection, selected content and a trustworthy remote upload status without installing a sync client.

## Scope
A common personal cloud-destination interface and an initial direct Google Drive provider, using explicit off-by-default account consent, protected credentials, narrow drive.file permission and resumable uploads. Keep local and cloud selections independent and audio off by default. Other providers implement the same contract through their own documented APIs; none are represented as connected before implemented and verified.

## Plan
1. Define a registered Google Desktop OAuth client distribution strategy, plus documented source-build configuration. Google has no equivalent of OpenAI dynamic client registration; app/client setup and consent configuration require a maintainer account action.
2. Implement system-browser PKCE/state authorization, protected app-owned refresh credentials, disconnect/revocation and account-bound background work. Never extract another application's tokens.
3. Persist remote folder/file identities, upload selected content with bounded resumable chunks and backoff, recover interrupted upload state, and publish completion only after every selected file is verified remotely. Validate session URI hosts before bearer forwarding.
4. Expose connecting/uploading/verified/partial/paused/offline/quota states and separate app disk staging from remote storage usage. Preserve opt-in content projection from0354 and avoid destructive remote mirroring.
5. Independently review account lifecycle and upload retries; document setup and operator checks.

## Acceptance
- Real app registration/configuration is available; unavailable setup is explicit, never faked.
- Local folder success and direct remote verification are separate states.
- Account changes and sign-out cancel pending sends; no cross-account credential/content reuse.
- Interrupted large uploads resume without duplicate files or prematurely completed backups.
- Notes/transcripts/recaps/audio follow independent destination consent, with audio off by default.
- Secrets are excluded from settings exports, backups, logs and diagnostic reports.

## Verification
Synthetic OAuth/store/HTTP/resume/account-race/quota tests, independent security review, frontend light/dark QA, full project gates and user-controlled live sign-in plus disposable remote upload/readback. Agents do not enter credentials, register apps or upload private meetings during verification.

## Rollout
This is not delivered by selecting a cloud-client folder in0354. Direct Drive remains unavailable until its registered-client, protected-store, upload lifecycle and review gates are met. The maintainer chooses/configures a Google Cloud project before public distribution; new cloud access requires user consent.

## Research and selected capabilities
2026-11-04: Independent provider research selected for official OAuth/upload requirements and established OSS patterns. No registration, credentials or remote files were accessed. Primary sources: [Google desktop OAuth](https://developers.google.com/identity/protocols/oauth2/native-app), [Drive scopes](https://developers.google.com/workspace/drive/api/guides/api-specific-auth), [Drive uploads](https://developers.google.com/workspace/drive/api/guides/manage-uploads), [rclone copy](https://rclone.org/commands/rclone_copy/), [restic retention](https://restic.readthedocs.io/en/stable/060_forget.html).
