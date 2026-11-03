# Get started

## Build the personal edition

Install Node.js 20+, pnpm 9, Rust 1.89 or newer and the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for your platform.

```sh
git clone https://github.com/NumanIbnMazid/lumen.git
cd lumen
pnpm install --frozen-lockfile
pnpm run doctor
pnpm start
```

`pnpm dev` also starts only the personal desktop. For offline guidance, open Settings → Help.

No `.env`, Docker, Python sidecar, Lumen account or hosted database is required. The personal launcher strips managed-service variables and personal builds ignore `.env` files. Your existing configuration and library are not deleted.

To create an installer:

```sh
pnpm desktop:personal build
```

## First recording

1. Choose a live transcription provider and enter your own key, or choose recording only.
2. Grant microphone and system-audio permissions through your operating system when needed.
3. Check the selected microphone and capture options before recording. Lumen's microphone mute is separate from your meeting application's mute.
4. Stop recording before exporting or backing up it. Review captions and speaker labels; recognition is not guaranteed to be correct.
5. Configure summaries in Settings → AI & summaries. Optional storage is in Settings → Storage & backup.

Batch re-transcription requires Speechmatics even if live captions use Soniox or ElevenLabs. Automatic batch transcription starts disabled. Provider calls may incur charges from your own account.

## AI chat

Open AI chat in the sidebar for general questions. No meetings are included by
default. Choose a recording explicitly before sending to ask grounded questions
about it. New chat clears the conversation and context; leaving the view also
clears it. Configure your connection, model and supported reasoning effort in
Settings → AI & summaries. OpenAI and Anthropic can refresh their model catalogs;
suggestions and manually entered IDs are not proof of account access. API Max is
not Codex Ultra. Higher effort can use more quota and time. Use Settings → Help
for offline setup, privacy and backup guidance.

## Use installed Claude Code for recaps

Install the official Claude Code CLI and sign in there yourself. In Settings →
AI & summaries → Personal AI, choose **Installed Claude Code · own sign-in**.
Set **Claude Code executable** if Lumen cannot find it, then enable the consent
option for sending meeting text. Choose a model and effort level available to
your Claude account. Selecting a model does not grant access to it.

Once a recording has a transcript, generate or retry its recap. Lumen uses your
Claude sign-in; an Anthropic API key is a separate connection. Keep Claude Code
up to date: Lumen checks for required privacy controls before sending text and
refuses incompatible versions. See the [official CLI reference](https://code.claude.com/docs/en/cli-reference)
for supported options.

## Understand errors

Recording without a transcription key is supported. **Captions off** explains
which provider needs setup; audio continues recording. Add the selected provider's
key in Settings → Transcription before your next recording.

When an action fails, read its explanation and recovery step. Open **Details**
and select **Copy details** to share the action, error code, time and reference.
The reference matches the local diagnostic record. These reports exclude raw
error text, request contents and private paths. If copying fails, select the
report and copy it manually. Settings → Help includes this guidance offline.

A failed library read offers **Retry** and keeps previously loaded rows visible.
A failed Stop leaves recording controls available until capture is confirmed
stopped. If the floating recording window cannot open, the sidebar offers Stop
when recovery fails.

## Platforms and troubleshooting

macOS and Windows have native capture implementations. Linux build targets exist; capture and desktop behavior need validation on your distribution. OS permissions, missing keys and vendor quota failures should be resolved through the relevant provider or system settings, not by disabling security controls.

An unsupported database version now stops startup with an explanation instead of creating an empty library. Preserve the library and use a compatible application version. Do not delete the database or its WAL files to make an upgrade proceed.

For an optional managed deployment, consult the repository's operator guide. Use its standard desktop development command with the deployment's own configuration; personal and managed distributions have different purposes.

The developer managed-replay harness uses the standard isolated replay build, not the personal launcher. Personal builds refuse that harness before opening the normal library.
