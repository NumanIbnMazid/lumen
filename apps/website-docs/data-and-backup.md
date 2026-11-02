# Data, backup and recovery

## Local data is authoritative

Lumen stores its library in local SQLite and encrypts recording audio with a device-local key. SQLite contains readable transcript, summary, note and voice-profile data; local settings contain provider credentials. File permissions and operating-system disk encryption matter. Do not describe the whole library as encrypted.

Never put the application directory, working SQLite database, WAL/SHM files, settings, login tokens or device key in a cloud-sync folder. Copying an encrypted audio file alone is not portable recovery.

## Personal backup

In Settings → Storage & backup, choose an existing folder. This may be a Google Drive for desktop, OneDrive, Dropbox, NAS or external-drive folder. Automatic export is off until you explicitly enable it and acknowledge that exports are readable.

Portable recording revisions contain structured recording data, readable transcript/summary/notes, a completion manifest with integrity hashes, and optional WAV audio. Filenames use generated identifiers rather than meeting titles. Existing complete revisions are retained when a new revision is written.

Each completed revision uses this structure:

```text
Lumen/
  Recordings/YYYY/MM/<hashed-recording-id>/<revision-id>/
    recording.json
    transcript.md
    transcript.srt
    summary.md
    notes.md
    audio.wav       # only when included
    manifest.json
```

A manifest marks a complete local export. Checksums detect corruption; they are not encryption or proof against a malicious editor. Protect readable backups with your storage provider's access controls and, where needed, an encrypted volume.

“Saved to your backup folder” means Lumen completed local writes. Your storage application handles upload, account login, quota and availability on other devices. Check that application's status before relying on cloud recovery. Lumen does not claim a verified Google Drive upload.

## Restore

Choose a completed revision and review its preview before confirming restore. Lumen validates the format and files, imports an independent recording with new IDs, and re-encrypts included audio for the current device. It does not replace an existing recording or restore provider credentials. A text-only backup restores text without playback audio.

Restoring does not enable account sync. If you later enable a managed account, its existing library-sync rules can include the restored recording.

Keep the original backup until you have verified the restored recording. Restored copies are separate records; folder transport is not a conflict-resolution system for simultaneous editing.

## Speaker identity

Recording-local speaker labels and display names travel with the transcript. Reusable acoustic signatures, profile links and vendor speaker identifiers do not travel in these portable recording bundles. This avoids silently copying biometric templates for other people.

The existing optional managed voice-sync feature has a separate consent and account boundary. It is not enabled by choosing a backup folder. A future encrypted personal voice-library transfer needs an explicit model-compatible recovery format and consent flow.

## Managed sync

The optional managed service synchronizes supported library metadata and encrypted transcript bodies under an account-specific recovery key. It is distinct from personal folder backup and does not imply audio upload. Read the existing transcript-recovery controls before changing devices or reinstalling.

Sources: [SQLite WAL](https://www.sqlite.org/wal.html), [Google Drive for desktop](https://support.google.com/drive/answer/10838124).
