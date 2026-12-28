# Data, backup and recovery

## Local data is authoritative

Lumen stores its library in local SQLite and encrypts recording audio with a device-local key. SQLite contains readable transcript, summary, note and voice-profile data; local settings contain provider credentials. File permissions and operating-system disk encryption matter. Do not describe the whole library as encrypted.

By default, Lumen saves recordings inside the current user's home folder.

| Operating system | Default recordings folder |
| --- | --- |
| macOS | `~/.lumen/recordings` |
| Linux | `~/.lumen/recordings` |
| Windows | `%USERPROFILE%\.lumen\recordings` |

Use **Settings → Storage & backup → Recordings on this device** to change where new recordings are saved. Existing recordings stay in their original folders. Use Personal backup for copies that can travel to another device.

Never put the application directory, working SQLite database, WAL/SHM files, settings, login tokens or device key in a cloud-sync folder. Copying an encrypted audio file alone is not portable recovery.

## Personal backup

In **Settings → Storage & backup → Personal backup**, configure a **Local backup** folder, a **Cloud-client folder**, or both. Each destination has independent content choices, consent, automation and a size limit. New destinations and automatic backup start off. Existing local backup choices remain in place when you upgrade.

Choose **Transcripts**, **Recaps**, **Notes** and, optionally, **Audio** for each destination. Audio starts off and can use much more space than text. Excluded text is omitted from both readable files and structured recording data. Speaker labels travel only with selected transcripts; reusable voice signatures and credentials never enter these bundles. Save your settings before using **Back up now**.

A cloud-client folder is a folder managed by Google Drive for desktop, OneDrive, Dropbox or another storage application. Lumen writes the selected files locally; that application handles sign-in, upload and remote quota. A successful local save is not proof of a cloud upload. Check the storage application's status before relying on remote recovery. Direct Google Drive account linking and verified uploads are tracked separately in [LUM-0355](https://github.com/NumanIbnMazid/lumen/issues/581).

### Readable folders

New schema 2 revisions use recording dates and titles, with a short identifier to keep similarly named meetings separate:

```text
Lumen/
  Recordings/2026/11/
    2026-11-04 - Planning [short-id]/
      dated-revision [short-id]/
        recording.json
        transcript.md   # selected transcripts only
        transcript.srt  # selected transcripts only
        summary.md      # selected recap only
        notes.md        # selected notes only
        audio.wav       # selected, available audio only
        manifest.json
```

Titles are shortened and unsafe filename characters are replaced. Existing schema 1 folders stay unchanged and remain restorable. Each new revision is staged and published with a manifest and integrity hashes. Checksums detect corruption; they are not encryption or protection against a malicious editor. Anyone with access to the destination can read its contents, including meeting titles. Use appropriate drive access controls or an encrypted volume.

If optional audio is missing, too large or unreadable, selected text can still be saved with a **partial backup** notice. Such a backup cannot recover the missing audio. Correct the audio or space issue and retry. Repeated unchanged partial attempts reuse their text copy. Audio-only failures do not publish an empty backup.

### Control disk use

New destinations have a **5 GiB** limit; existing destinations retain their previous limit, including no limit. Change the size limit explicitly or leave it blank for no cap. Backup pauses when the selected copy would exceed the cap or leave too little free space. It never removes your original recordings to make room.

**Storage usage** shows application data, recording files, backup files and available space on the selected local drive. Application and recording directories may overlap: do not add those figures together. Bounded or inaccessible scans are labelled incomplete. These numbers do not measure cloud quota.

Automatic checks process bounded batches each minute. **Back up now** considers up to 25 recordings per destination; run it again to continue through a large library. Restored copies are excluded from automatic backup. Existing revisions are retained unless explicitly removed, so a limit remains important when audio is enabled.

Use **Review older copies** to inspect a bounded batch of superseded revisions. Lumen only offers copies created by this installation when a verified newer copy covers their selected content. The latest audio copy and text absent from newer selections remain protected. Old schema 1 backups, copied-in backups and unrecognized files are not eligible for removal.

On supported Unix systems, select the older copies you want to remove and confirm permanent removal. Cloud-client folders require an additional acknowledgment: the storage app may propagate deletions to the cloud and other devices. Reviews expire after ten minutes and are checked again before removal. Windows currently supports review only.

Removal cannot be undone in Lumen. The result reports logical file bytes removed; filesystem snapshots, compression and cloud-client retention can make actual free space differ. If cleanup is interrupted, use **Open folder** and inspect any **Cleanup pending** folders for retained files. Another review does not finish those remnants automatically. Never remove a pending folder without checking what it contains and confirming a usable newer copy.

Original recordings are managed separately with the library's Trash controls. Cleanup never removes the working library or unrelated destination files. Other apps can independently alter backup folders, so keep your own storage-client and recovery checks.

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
