# Set up Lumen

This guide takes you from download to your first recap. You don't need a Lumen account. To record without captions or summaries, you don't need any other account either.

The pictures show the real interface with made-up meetings and names.

## 1. Download the right installer

Open the [latest release](https://github.com/NumanIbnMazid/lumen/releases/latest) and pick the file for your computer from **Assets**.

| Your computer | File name ends with |
| --- | --- |
| Mac with Apple silicon (M1 or newer) | `_aarch64.dmg` |
| Mac with an Intel processor | `_x64.dmg` |
| Windows, most PCs | `_x64-setup.exe` |
| Windows on ARM | `_arm64-setup.exe` |
| Ubuntu or Debian, most PCs | `_amd64.deb` |
| Ubuntu or Debian on ARM | `_arm64.deb` |
| Fedora, most PCs | `.x86_64.rpm` |
| Fedora on ARM | `.aarch64.rpm` |
| Other Linux, most PCs | `_amd64.AppImage` |
| Other Linux on ARM | `_aarch64.AppImage` |

Not sure which Mac you have? Open the Apple menu and choose **About This Mac**. On Windows, open **Settings > System > About** and read **System type**.

Windows also has `.msi` files, which suit a managed work computer. If you're not sure, choose the setup file. Don't install both.

The other files in the list (`.app.tar.gz`, `.sig` and `latest.json`) are for automatic updates. You don't need to download them.

### Check the download (optional)

Each release includes `SHA256SUMS.txt`. Compare its value with the one your computer calculates:

```sh
# macOS
shasum -a 256 ~/Downloads/Lumen_*.dmg

# Linux
sha256sum ~/Downloads/Lumen[_-]*
```

```powershell
# Windows PowerShell
Get-FileHash "$HOME\Downloads\Lumen_*-setup.exe"
```

If the values differ, delete the file and download it again from the release page.

## 2. Install and open it

The current installers aren't signed by Apple or Microsoft, so your computer shows a warning the first time. Continue only if you downloaded the file from the release page above.

### macOS

1. Open the `.dmg` file and drag **Lumen** to **Applications**.
2. Open Lumen. macOS says it can't verify the app. Close the message.
3. Open **System Settings > Privacy & Security**, scroll to the message about Lumen and choose **Open Anyway**.

### Windows

1. Run the setup file. It installs for your user account.
2. If SmartScreen appears, choose **More info**, check the file name, then choose **Run anyway**.

A work computer may block apps without a publisher signature. Ask your IT team in that case.

### Linux

For Ubuntu or Debian:

```sh
sudo apt install ./Lumen_*_amd64.deb
```

For Fedora:

```sh
sudo dnf install ./Lumen-*.x86_64.rpm
```

For other distributions, make the AppImage executable and run it:

```sh
chmod +x Lumen_*_amd64.AppImage
./Lumen_*_amd64.AppImage
```

The ARM packages need glibc 2.39 or newer, which Ubuntu 24.04 includes. Linux support is early: check that recording works on your distribution before you rely on it.

## 3. Choose a caption provider

![First-run setup with the caption provider and API key fields](../../docs/images/screens/setup-provider.webp)

Lumen sends audio to a speech service only when you want captions or a new transcription. Choose a service and paste your own API key, or leave the key empty to record without captions.

| Provider | Get a key | Good to know |
| --- | --- | --- |
| Speechmatics | [portal.speechmatics.com](https://portal.speechmatics.com/) | The default. Also needed to transcribe a saved recording again. |
| Soniox | [console.soniox.com](https://console.soniox.com/) | Handles people switching languages mid-conversation. |
| ElevenLabs | [elevenlabs.io](https://elevenlabs.io/) | Its live service doesn't separate speakers. |

The provider bills you directly for usage. You can change all of this later in **Settings > Transcription**.

![Transcription settings with the live caption provider](../../docs/images/screens/settings-transcription.webp)

## 4. Make your first recording

1. In the sidebar, choose your **Microphone** and the **Spoken language**. Picking the language gives better results than **Auto**.
2. Turn on **Capture system audio** to include the other people in an online call. Leave it off for a conversation in the room.
3. Choose **Record** and allow microphone access when your computer asks. On macOS, system audio also needs **Privacy & Security > Screen & System Audio Recording**. Restart Lumen after you allow it.
4. Say a sentence and check that captions appear.
5. Stop the recording from the floating recording window when you finish.

![Live captions with a name beside each speaker](../../docs/images/screens/live-captions.webp)

Tell people you're recording, and follow the law where you are. Muting Lumen doesn't mute you in the call, and muting the call doesn't mute Lumen.

### Name the speakers

Open the meeting's **Transcript** and select a speaker to add a name. Lumen can suggest that name when it hears the same voice again. Matching happens on your device, and you can correct any line.

![A saved transcript with four named speakers](../../docs/images/screens/transcript.webp)

If a saved meeting has too many speakers, enter the real count in **Number of speakers** and choose **Work out the speakers again**. Lumen keeps the corrections you made by hand. Some lines can stay **Unknown speaker** when the audio isn't clear enough.

## 5. Turn on recaps

Open **Settings > AI & summaries** and choose who writes your recaps. The service you choose receives the meeting text.

![AI settings with the provider list and key field](../../docs/images/screens/settings-ai.webp)

| Choice | What you need |
| --- | --- |
| AssemblyAI, OpenAI or Anthropic | An API key from that provider, billed separately from any chat subscription |
| ChatGPT plan | An eligible plan, signed in through your browser |
| Claude Code | The Claude Code command-line tool, installed and signed in |

Then open a meeting, go to **Recap** and generate one. Read it against the transcript before you share it, because AI summaries can contain mistakes.

![A recap with a summary, decisions and actions](../../docs/images/screens/recap.webp)

### Use your ChatGPT plan

Choose **ChatGPT plan**, then **Continue with ChatGPT**. Finish signing in through your browser, return to Lumen and refresh the account models. This uses your plan's app limits. Lumen doesn't read your ChatGPT history.

If your computer has no protected place to store the sign-in, Lumen explains that instead of saving it unprotected.

### Use Claude Code

Check that the command-line tool is signed in:

```sh
claude auth status
```

If it says you're signed out, run `claude auth login`. Signing in to the Claude desktop app doesn't sign in this tool. In Lumen, choose **Installed Claude Code**, set **Claude Code executable** if Lumen can't find it, and allow it to receive meeting text. See the [official command reference](https://code.claude.com/docs/en/cli-reference).

### Ask questions

**AI chat** in the sidebar answers general questions. It includes a meeting only when you choose one. Leaving the page clears the conversation.

## 6. Set up a backup

Your library lives on this computer, so losing the computer means losing the library. Open **Settings > Storage & backup** and choose a local folder, a folder synced by an app such as Google Drive, OneDrive or Dropbox, or both.

![Personal backup settings with local and cloud folder choices](../../docs/images/screens/settings-backup.webp)

Backups are off until you turn them on, and audio is a separate choice because it uses much more space. Anyone who can open the folder can read the copies. The [data and backup guide](./data-and-backup.md) covers restoring and what is left out.

## 7. Stay up to date

Lumen checks for a new release when it starts and every six hours. It downloads the update, checks its signature and installs it when you quit after a recording has finished.

![The About page with the installed version and update status](../../docs/images/screens/settings-about.webp)

See your version or check now in **Settings > About**. Turn on **Include prereleases** there only if you want test versions.

On v1.0.1 or older, quit Lumen and install the new version once by hand, over the existing app. If you use Linux, check the release notes: some releases need a manual install. Your recordings and settings stay in place.

## If something goes wrong

| What you see | What to do |
| --- | --- |
| **Captions off** | Recording still works. Add the provider's key in **Settings > Transcription** before the next recording. |
| Your own voice is missing on macOS | Update to v1.0.3 or newer, which fixes silent microphone recordings. Then allow Lumen in **Privacy & Security > Microphone** and restart it. |
| Other people's voices are missing | Turn on **Capture system audio**. On macOS, allow **Screen & System Audio Recording** and restart Lumen. |
| The recap failed | Read the message, then check the key, model and remaining quota in **Settings > AI & summaries**. You can try again from the saved transcript. |
| Lumen says the database version is unsupported | Install the latest Lumen. Don't delete the library. |

For any other error, open **Details** and choose **Copy details**. The report leaves out meeting text, keys and private file paths. [Open an issue](https://github.com/NumanIbnMazid/lumen/issues/new/choose) and paste it there. **Settings > Help** has guidance you can read offline.

## Uninstall

Remove the app the usual way for your system. Your library stays in the `.lumen` folder inside your home folder, so you can reinstall without losing it. Delete that folder only when you want your recordings gone for good.

## Build it yourself

Install Node.js 20 or newer, pnpm 9, Rust 1.89 or newer and the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for your system. Then run:

```sh
git clone https://github.com/NumanIbnMazid/lumen.git
cd lumen
pnpm install --frozen-lockfile
pnpm run doctor
pnpm start
```

`pnpm run doctor` checks your tools and changes nothing. You don't need a `.env` file, Docker or a database.

`pnpm start` opens your normal Lumen library if you have one. To make an installer, run `pnpm desktop:personal build`.

Running the optional managed service needs its own configuration. See the [operator guide](https://github.com/NumanIbnMazid/lumen/blob/main/docs/guides/09-CLOUD_MONETIZATION_SETUP.md).
