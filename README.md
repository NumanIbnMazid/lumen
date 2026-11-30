# Lumen

Record meetings on your computer, follow live captions, and turn transcripts into searchable notes and summaries. Lumen is an **AGPL-3.0-only** desktop application built with Tauri, Rust and React.

The personal edition uses your own provider accounts. It needs no Lumen account, hosted database or managed subscription. Recordings and the library stay on your device unless you choose a transcription provider, AI service or backup destination.

![Choose your own AI provider](docs/images/personal-workspace/personal-ai.png)

![Back up to storage you control](docs/images/personal-workspace/personal-backup.png)

## Start from source

Install Node.js 20+, pnpm 9, Rust 1.89 or newer, and the [Tauri system prerequisites](https://v2.tauri.app/start/prerequisites/) for your operating system. macOS needs Xcode Command Line Tools; Windows needs C++ Build Tools and WebView2; Linux needs its documented WebKit/GTK packages.

```sh
git clone https://github.com/NumanIbnMazid/lumen.git
cd lumen
pnpm install --frozen-lockfile
pnpm run doctor
pnpm start
```

`pnpm dev` is the same personal desktop startup. `pnpm run doctor` only checks prerequisites; it does not install tools or access your library.

There is no Python sidecar or Docker requirement. The personal launcher excludes managed deployment credentials and ignores local `.env` files. Configure providers inside the app. To build an installer, run `pnpm desktop:personal build`.

macOS and Windows have native audio capture implementations. Linux installer targets exist, but system-audio capture and desktop integration require validation on the chosen distribution. A build target is not a claim of tested platform support.

## Choose what you use

| Capability | Personal edition |
| --- | --- |
| Local recording and playback | No provider account required |
| Live captions | Your Speechmatics, Soniox or ElevenLabs API key |
| Batch re-transcription | Your Speechmatics API key |
| Summaries and meeting chat | Your AssemblyAI Gateway, OpenAI or Anthropic API key; installed Claude Code; eligible ChatGPT plan through explicit sign-in |
| Other assistants, including Codex | Export a transcript for a user-controlled session; installed-app access is separate from ChatGPT plan sign-in |
| Personal backup | Separate opt-in local and cloud-client folders, content selection, readable revisions and storage limits |
| Managed accounts and multi-device sync | Separate optional self-hosted/managed deployment |

A vendor supporting a feature does not mean every vendor feature is implemented here. AssemblyAI and Muse live relay support belongs to the managed service. A chat subscription is not an API key, and speech APIs have separate billing. Lumen never extracts another application's login tokens.

First-run setup lets you configure captions or continue with recording only. Use Settings to choose AI, templates, privacy options and backup. Automatic post-meeting batch transcription is off by default to avoid unexpected API usage.

## Your data

SQLite is the local library. Audio recordings are encrypted with a device-local key; database text and saved vendor keys are protected by local file permissions, **not whole-library encryption**. Use operating-system disk encryption for device protection. Keys and account credentials are excluded from personal backups and synchronized preferences.

Personal backup is separate from managed sync. Choose transcripts, recaps, notes and optional audio independently for each destination. New destinations and audio start off; new destinations have a 5 GiB limit and display local disk usage. A Google Drive for desktop, OneDrive, Dropbox or mounted folder can transport Lumen's portable exports. Lumen confirms a local write; your storage client confirms remote upload. Do not put the working database or application data directory in a synced folder. Read the [data and recovery guide](apps/website-docs/data-and-backup.md) before enabling exports.

Speaker names in a recording and reusable acoustic signatures are different. Portable recording backups preserve display labels; reusable voice profiles remain local under the existing consent policy. Restored recordings are independent copies, not simultaneous multi-device editing.

## Development

```sh
pnpm typecheck
pnpm test
pnpm verify
```

`pnpm verify` also needs `cargo-nextest` and runs Rust formatting, Clippy and tests. Start with the tests relevant to your change. See [CONTRIBUTING](CONTRIBUTING.md), [SECURITY](SECURITY.md), [third-party notices](THIRD_PARTY_NOTICES.md) and [the license](LICENSE).

| Directory | Purpose |
| --- | --- |
| `apps/desktop` | Personal desktop UI and native recording, transcription, AI and storage |
| `apps/api` | Optional managed authentication, entitlements, provider relay and billing |
| `apps/dashboard` | Optional managed-service administration |
| `apps/landing` | Website and optional managed account/billing pages |
| `apps/website-docs` | Current user documentation |
| `packages/` | Shared domain, contracts, provider and presentation code; some packages are scaffolds |
| `fixtures/` | Registered public test audio and attribution |
| `docs/`, `briefs/` | Developer guides, architecture decisions and historical project records |

Optional development commands are `pnpm dev:api`, `pnpm dev:dashboard`, `pnpm dev:landing`, and `pnpm dev:docs`. `pnpm dev:all` starts all workspace development tasks and requires their separate configuration. `pnpm dev:managed-desktop` retains the managed desktop development path. None is needed for personal startup.

Managed deployment is documented separately in the [operator guide](docs/guides/09-CLOUD_MONETIZATION_SETUP.md). It is optional for personal use. Historical briefs describe intent at the time they were written; current user guides describe supported behavior.

## Releases

The release workflow builds the personal edition for macOS (Apple Silicon and Intel), Windows (x64 and ARM64), and Linux (x64 and ARM64). A manual Actions run uploads installers as build artifacts. A version tag also creates a draft release for maintainer review. Treat builds without verified signing and notarization as test builds and follow normal operating-system trust controls.

Desktop builds with automatic updates check published stable GitHub Releases on startup and periodically while running. The app verifies the update signature and applies a ready update when you quit after recording. To receive Lumen test releases as well, enable **Include prereleases** in **Settings > About**. The app remembers this choice on the device. For a private repository, sign in with GitHub CLI using an account with read access. On v1.0.1 and earlier, quit Lumen and install the first update-enabled version over your existing app once. Keep the same installation location and package format. Your library stays in your home folder.

Maintainers building update-enabled installers use the Tauri configuration overlay at `apps/desktop/src-tauri/tauri.updater.conf.json`. Keep the matching private signing key in protected storage and back it up. The tagged workflow expects the `TAURI_SIGNING_PRIVATE_KEY` secret and, for a password-protected key, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. Forks must configure their own key pair and release endpoint. The workflow signs the finished update files, verifies them against the embedded public key, and attaches `latest.json` to the release. Publish a stable release to distribute it to installations using this channel.

For a notarized macOS draft, maintainers can configure `APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD`, `APPLE_ID`, `APPLE_PASSWORD` (an app-specific password), and `APPLE_TEAM_ID` in Actions. Tauri infers the signing identity from the certificate. [Tauri signing and notarization guide](https://v2.tauri.app/distribute/sign/macos/)

The native audit still reports eight findings through the optional managed-sync dependency chain, plus framework warnings. See [the tracked native security work](https://github.com/NumanIbnMazid/lumen/issues/562). Personal builds disable managed-service configuration; this distinction does not make the native audit clean.

Public release readiness includes dependency/model notices, privacy and history checks, signed installer validation, and a verified private security-reporting route. Changing repository visibility is a separate maintainer action.
