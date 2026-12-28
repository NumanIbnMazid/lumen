# Lumen

Record meetings on your computer, follow live captions, and turn the transcript into notes you can search. No bot joins your call.

[![Latest release](https://img.shields.io/github/v/release/NumanIbnMazid/lumen?label=latest)](https://github.com/NumanIbnMazid/lumen/releases/latest)
[![Total downloads](https://img.shields.io/github/downloads/NumanIbnMazid/lumen/total?label=downloads)](https://github.com/NumanIbnMazid/lumen/releases)
[![License: AGPL-3.0-only](https://img.shields.io/badge/license-AGPL--3.0--only-blue)](LICENSE)

**[Download Lumen](https://github.com/NumanIbnMazid/lumen/releases/latest)** for macOS, Windows or Linux, then follow the [setup guide](apps/website-docs/quickstart.md).

![Live captions with a name beside each speaker](docs/images/screens/live-captions.webp)

Lumen is free and open source. You connect your own speech and AI providers and pay them directly. You don't need a Lumen account, and recording works without any provider.

## What you can do

- **Record** your microphone and the sound of the call, without inviting anyone or anything.
- **Read along** with live captions that show who is speaking.
- **Get a recap** with a summary, decisions and actions, linked to the moments they came from.
- **Ask questions** about a meeting you choose.
- **Recognise people** across meetings with voice matching that runs on your device.
- **Keep your own copies** in a local folder or one synced by your cloud storage app.

| | |
| --- | --- |
| ![A recap with a summary, decisions and actions](docs/images/screens/recap.webp) | ![A saved transcript with four named speakers](docs/images/screens/transcript.webp) |
| Recaps with decisions and actions | Transcripts with named speakers |
| ![The meetings list with search and filters](docs/images/screens/meetings.webp) | ![The speaker library with voice profiles](docs/images/screens/speakers.webp) |
| Search and filter your meetings | A voice library you control |
| ![A recap in the light theme](docs/images/screens/recap-light.webp) | ![The AI chat page with an optional meeting context](docs/images/screens/ai-chat.webp) |
| Light and dark themes | Chat that includes a meeting only when you say so |

The screenshots show the real interface with made-up meetings and names.

## Install

Get the file for your computer from the [latest release](https://github.com/NumanIbnMazid/lumen/releases/latest):

| System | File name ends with |
| --- | --- |
| macOS, Apple silicon | `_aarch64.dmg` |
| macOS, Intel | `_x64.dmg` |
| Windows, x64 | `_x64-setup.exe` or `_x64_en-US.msi` |
| Windows, ARM64 | `_arm64-setup.exe` or `_arm64_en-US.msi` |
| Linux, x64 | `_amd64.deb`, `.x86_64.rpm` or `_amd64.AppImage` |
| Linux, ARM64 | `_arm64.deb`, `.aarch64.rpm` or `_aarch64.AppImage` |

The installers aren't signed by Apple or Microsoft yet, so you'll see a warning the first time you open Lumen. The [setup guide](apps/website-docs/quickstart.md) explains what to do and how to check your download. Linux support is early, so test a recording on your distribution first.

After that, Lumen updates itself: it downloads each signed update and installs it when you quit. On Linux, check the release notes first, because some releases need a manual install.

## Choose your providers

| Feature | What you can use |
| --- | --- |
| Recording and playback | Nothing extra |
| Live captions | A Speechmatics, Soniox or ElevenLabs API key |
| Transcribing a recording again | A Speechmatics API key |
| Recaps and chat | An AssemblyAI, OpenAI or Anthropic API key, an eligible ChatGPT plan, or an installed Claude Code |
| Another assistant | Export the transcript and open it there |

A chat subscription isn't an API key, and speech services bill separately. Read [provider choices](apps/website-docs/providers.md) for details.

## Your data

- **Where it lives:** recordings, transcripts and voice profiles stay on your computer unless you turn on a provider or a backup.
- **What leaves:** your caption provider receives audio while captions run. Your AI provider receives the meeting text you ask it to work on.
- **What is encrypted:** audio recordings are encrypted with a key kept on your device. The database and saved API keys rely on file permissions, so turn on your computer's disk encryption too.
- **Backups:** off by default. The copies are readable by anyone who can open the folder. API keys and voice profiles are never included.

Don't put Lumen's own data folder inside a synced folder. The [data and backup guide](apps/website-docs/data-and-backup.md) explains why, and how to restore.

## Build from source

Install Node.js 20 or newer, pnpm 9, Rust 1.89 or newer and the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for your system.

```sh
git clone https://github.com/NumanIbnMazid/lumen.git
cd lumen
pnpm install --frozen-lockfile
pnpm run doctor
pnpm start
```

`pnpm run doctor` only checks your tools. You don't need Docker, Python or a `.env` file. To build an installer, run `pnpm desktop:personal build`.

### Work on the code

```sh
pnpm typecheck
pnpm test
pnpm verify
```

`pnpm verify` runs every check, including the Rust tests, and needs `cargo-nextest`. Start with [CONTRIBUTING](CONTRIBUTING.md).

| Directory | What it holds |
| --- | --- |
| `apps/desktop` | The desktop app: React interface and Rust core |
| `apps/website-docs` | User guides |
| `apps/api`, `apps/dashboard`, `apps/landing` | The optional managed service |
| `packages/` | Shared TypeScript code |
| `fixtures/` | Public test audio and its attribution |
| `docs/`, `briefs/` | Developer guides, decisions and project history |

You don't need the managed service for personal use. If you want to run it, read the [operator guide](docs/guides/09-CLOUD_MONETIZATION_SETUP.md). Older briefs describe plans at the time they were written.

<details>
<summary>For maintainers: releases and signing</summary>

Pushing a version tag runs the release workflow. It builds all six targets and creates a draft release to review. A manual run only uploads the installers as build artifacts.

Update-enabled builds use `apps/desktop/src-tauri/tauri.updater.conf.json`. The workflow needs the `TAURI_SIGNING_PRIVATE_KEY` secret, plus `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` if the key has a password. It signs the finished files, checks them against the public key in the app and attaches `latest.json`. Keep a protected backup of the private key. Forks need their own key pair and release address.

Marking a release as **Latest** offers it to everyone on the stable channel. A prerelease reaches only people who turned on **Include prereleases**.

To notarize macOS builds, set `APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD`, `APPLE_ID`, `APPLE_PASSWORD` (an app-specific password) and `APPLE_TEAM_ID`. See the [Tauri signing guide](https://v2.tauri.app/distribute/sign/macos/).

To refresh the screenshots, run `node tests/e2e/scripts/capture-docs-screenshots.mjs`.

</details>

## Help and security

- Something not working? Try [the troubleshooting table](apps/website-docs/quickstart.md#if-something-goes-wrong), then [open an issue](https://github.com/NumanIbnMazid/lumen/issues/new/choose). Leave out meeting content and API keys.
- Found a security problem? Follow [SECURITY](SECURITY.md) and keep it out of public issues.
- Known issue: the Rust dependency audit reports findings in the optional managed-sync code. Personal builds turn that service off. Progress is in [issue 562](https://github.com/NumanIbnMazid/lumen/issues/562).

## License

[AGPL-3.0-only](LICENSE). Bundled components are listed in the [third-party notices](THIRD_PARTY_NOTICES.md).
