# Personal storage, backup and restore

## What exists and what prevents portable recovery?

### Takeaway
Lumen has an authoritative local SQLite library and account-dependent metadata/transcript sync, but no audio object-storage backend or portable full-recording recovery contract. The safest personal-storage unit is an explicit, versioned export folder with restorative import, kept separate from managed cloud sync.

### Cited Findings
- SQLite is WAL mode, guarded by a connection mutex. Transcript, summary, note and acoustic embedding content is plaintext inside the database; file permissions are the existing local protection. Do not describe the whole local library as encrypted. Sources: `apps/desktop/src-tauri/src/db/mod.rs:238`, `:2296`, `:2364`.
- Recordings use AES-256-GCM with a local `dev.key`; copying `.wav.enc` alone does not give another machine the ability to play it. The key resolver uses the normal home directory directly, so backup tests must not call that key path against a normal application directory. Sources: `apps/desktop/src-tauri/src/crypto/mod.rs:94`, `:125`, `:172`, `:790`.
- Existing transcript and summary exports produce readable TXT/SRT/Markdown/JSON and log the export; audio export deliberately decrypts a WAV and copies it to the owner-chosen destination. Sources: `apps/desktop/src-tauri/src/export.rs:26`, `:61`, `:2181`.
- Managed sync uses Supabase identity and Turso credentials; it pushes recording metadata, not audio bytes. The transcript backup status explicitly says recordings stay on the device. The only blob backend is `None`. Sources: `apps/desktop/src-tauri/src/sync/mod.rs:14`, `:476`; `apps/desktop/src-tauri/src/sync/push_tick.rs:1804`; `apps/desktop/src-tauri/src/ipc/transcript_backup.rs:47`; `apps/desktop/src-tauri/src/db/blob_storage.rs:1`.
- Transcript cloud bodies are sealed with an account-scoped recovery key, while local bodies remain compressed JSON. This is an existing managed-account recovery mechanism, not a reusable personal-Drive account. Sources: `apps/desktop/src-tauri/src/crypto/transcript_seal.rs:13`, `:28`, `:92`; `apps/desktop/src-tauri/src/crypto/transcript_key.rs:21`, `:69`.
- Voiceprint egress requires the feature flag, recorded consent, and the self-profile marker. It intentionally does not permit wholesale third-party profile export. Sources: `apps/desktop/src-tauri/src/crypto/voiceprint_key.rs:42`, `:57`; `apps/desktop/src-tauri/src/ipc/voiceprint_sync.rs:98`.
- Raw transcript documents can contain `embedding_b64`, profile links, and pending vendor speaker identifiers. The document serializer strips vendor identifiers, but a new portable export must also explicitly remove embeddings/profile links instead of trusting a generic serialization. Sources: `apps/desktop/src-tauri/src/db/transcript_document.rs:24`, `:33`, `:1060`.
- Startup currently copies and removes databases whose schema version does not match, then recreates the schema. The helper copies the DB file and removes WAL/SHM sidecars. This is unsuitable for a public upgrade or restore guarantee. Sources: `apps/desktop/src-tauri/src/db/mod.rs:249`, `:903`, `:2328`.
- SQLite documents that committed WAL content is part of persistent database state; separating a live DB from its WAL can lose transactions or corrupt it. SQLite's online backup API creates a consistent snapshot; `VACUUM INTO` is another snapshot technique. [SQLite WAL](https://www.sqlite.org/wal.html), [Online Backup API](https://www.sqlite.org/backup.html), [VACUUM INTO](https://www.sqlite.org/lang_vacuum.html).

### Inferences
- Do not put the application data directory, live SQLite database, config, raw keys, account tokens or managed sync queue in a Drive-synced folder.
- Fix the startup mismatch path to fail closed with a clear unsupported-schema error before public release; leave the original DB and sidecars untouched. Older supported versions need explicit tested migration, not automatic recreation. Unknown/newer versions must never be opened through a destructive reset.
- Restore should use a versioned logical document model. A database snapshot can be a separate advanced disaster-recovery format later, but cannot serve as the first cross-version import mechanism.

### Gaps
No native or live-account verification was performed. This audit reads source only; it does not prove all remote data is encrypted. Private runtime data and credentials were not opened.

## Which personal-storage transport is appropriate?

### Takeaway
Ship an owner-selected local export folder first. Google Drive for desktop, OneDrive, Dropbox, a mounted NAS or an external disk can own transport; Lumen can prove a folder write, but must not claim it proved a remote upload.

### Cited Findings
- Google Drive for desktop exposes Drive files as local files and automatically synchronizes edits. Its own client handles account login and transport. [Drive for desktop](https://support.google.com/drive/answer/10838124).
- For a future direct API connector, Google recommends narrow `drive.file` scope rather than unrestricted Drive access. Refresh tokens require secure persistent storage. [Drive authorization](https://developers.google.com/workspace/drive/api/guides/api-specific-auth).
- Desktop OAuth uses an installed-app client, PKCE, a system browser and loopback redirect; desktop clients cannot keep a client secret confidential. Manual out-of-band code copying is deprecated. [Desktop OAuth](https://developers.google.com/identity/protocols/oauth2/native-app).
- Visible folders can be created as `application/vnd.google-apps.folder`. Hidden `appDataFolder` is not visible in Drive UI and cannot be shared, so it is a poor fit for user-browsable recordings and transcripts. [Folders](https://developers.google.com/workspace/drive/api/guides/folder), [Application data](https://developers.google.com/workspace/drive/api/guides/appdata).
- Direct resumable uploads support retry after interruption. Chunk sizes use 256 KiB multiples except the final chunk; server Range determines progress; session URLs expire after a week. [Drive uploads](https://developers.google.com/workspace/drive/api/guides/manage-uploads).
- Rclone is an optional power-user transport. `copy` skips unchanged files without deleting destination files; `sync` has deletion semantics. Rclone supports Drive and encrypted remotes. Its current Drive documentation warns that the shared OAuth client is being retired during 2026, so it is not a zero-configuration dependency to embed. [Rclone copy](https://rclone.org/commands/rclone_copy/), [Drive backend](https://rclone.org/drive/), [Crypt](https://rclone.org/crypt/).

### Inferences
- UI: destination picker, explicit readable-content disclosure, automatic export switch off by default, include-audio switch, Export now, Retry, Open folder, and Restore recording. Status should say “Saved to your backup folder” and “Your storage app handles upload; Lumen cannot verify cloud delivery.”
- Distinguish readable portable export from encrypted recovery. Readable files are useful in Drive, but contain private transcript/audio; selecting a destination is not sufficient consent for silently enabling automatic plaintext export. Require an explicit enable action with disclosure.
- Keep direct Google OAuth and rclone invocation outside the first minimal transport. They bring token lifecycle, executable trust and remote verification requirements that local-folder export avoids.
- For an encrypted format later, use a separate backup key and domain-separated envelope with existing AEAD/Argon2 primitives, never upload `dev.key`. Store a passphrase-wrapped key in the bundle and test restoration with no originating keychain. Do not call a hash manifest encryption: checksums detect corruption but do not provide confidentiality or authenticity against a malicious editor.

### Gaps
Local filesystem success cannot establish Google quota availability, completed cloud upload, remote retention, provider-side deletion, or availability on another device. Real Drive behavior needs owner-operated setup and cross-device verification.

## What is the smallest safe, useful implementation?

### Takeaway
Use an immutable per-recording revision directory, a strict portable JSON document plus optional readable exports/audio, and a transactional import as a new recording. Preserve speaker labels and names for the imported transcript, while leaving reusable biometric profiles out of the first format.

### Cited Findings
- The existing transcript model is schema-versioned and already rebuilds relational transcript/speaker tables and FTS from a document. Sources: `apps/desktop/src-tauri/src/db/transcript_document.rs:24`, `:60`, `:1184`.
- Public helpers expose meeting metadata, transcript segments, speakers, notes, summary and recording playback paths. Sources: `apps/desktop/src-tauri/src/db/mod.rs:6834`, `:7198`, `:7416`, `:7826`, `:8091`, `:11297`.
- Calling those mutating helpers individually is not an atomic whole-recording import: for example `insert_meeting` and document rebuild each manage writes independently. A new sibling DB module can implement one transaction using the existing connection and materialized-view routines. Sources: `apps/desktop/src-tauri/src/db/mod.rs:5230`; `apps/desktop/src-tauri/src/db/transcript_document.rs:1197`.
- Recording finalization has a backend completion boundary and event; notes and summaries can change later. Triggering only on the Stop button would be premature. Sources: `apps/desktop/src-tauri/src/ipc/recording.rs:23`, `:596`; `apps/desktop/src-tauri/src/db/mod.rs:7219`.
- Existing synchronized settings deliberately exclude local paths and API keys; personal backup settings must stay in the local-only portion. Source: `apps/desktop/src-tauri/src/ipc/settings.rs:361`.

### Inferences
Recommended layout (implementation decision, not existing behavior):

```text
Lumen/
  Recordings/YYYY/MM/<recording-id>/<revision-id>/
    recording.json
    transcript.md
    transcript.srt
    summary.md
    notes.md
    audio.wav             # optional, readable export
    manifest.json         # written last; complete schema-1 revision
```

Use generated stable IDs for paths, not arbitrary meeting titles. Keep titles inside the document. Revision IDs prevent two machines overwriting each other and make retries distinguishable. A small pending job record inside the local app data root should survive crashes; do not use managed cloud `sync_state` for this distinct operation.

Minimal new ownership boundaries:

1. `apps/desktop/src-tauri/src/personal_backup.rs`: DTOs, safe paths, manifest/hashes, staging/final publish, bounded file reads, export orchestration and status. Refactor useful formatters in `export.rs` into crate-visible helpers rather than invoke Tauri command wrappers.
2. `apps/desktop/src-tauri/src/db/personal_backup.rs`: one consistent read transaction and one all-or-nothing import transaction; register in `db/mod.rs`. Import remaps meeting, speaker, segment, note and summary IDs to fresh IDs; does not import account, install identity, auth, sync state or filesystem paths. Preserve dates, display labels, text, durations, timestamps and summary sections.
3. `ipc/settings.rs`: local destination, explicit enable/audio choices and persisted queue/status. Keep them out of `SyncedUserPreferences`. Register IPC in `main.rs` and frontend bridge types.
4. Rust backend scheduling: after finalization and successful transcript/summary changes, debounce a durable dirty mark; periodic/manual retry. Recheck enablement and destination when a queued job begins. Do not depend on the settings webview being open.
5. A focused Settings component under Storage and backup with status/retry and restore preview; operator runbook and user documentation updated together.

Import protocol:

- Accept only a completed manifest; validate schema, bounded counts/sizes, allowed relative filenames, exact hashes and required files before any DB write. Reject symlinks, traversal, absolute paths, unrecognized versions and biometric fields.
- Require explicit restore preview listing contents and whether audio is present. Import as a new recording; do not overwrite a matching live ID.
- Read structured transcript DTOs, never parse Markdown back into records. Clear voice-profile links, acoustic embeddings, pending vendor identifiers and provider credentials; retain display names as recording-local labels.
- If audio exists, validate supported WAV structure, stage and encrypt with the destination device key, then insert a local recording row tied to this install. New UUID paths prevent collision. Roll back/remove only this import's staged files if DB commit fails; do not touch originals or arbitrary manifest paths.
- If no audio exists, restore transcript/summary/notes and show “Audio was not included.” Do not claim playback or rerun transcription works.
- Do not automatically reupload restored records to a managed account just because import called an existing enqueue helper. Treat that as a separate explicit product decision.

Tests that earn their cost:

- Synthetic export → import on a fresh DB preserves text, timings, summary, notes and local speaker labels; no original IDs collide, no biometrics/accounts/secrets/absolute paths appear.
- Import refuses tampered/truncated/missing files, oversized content, unknown versions, duplicate IDs, traversal and symlinks before any DB changes.
- Inject write/rename/DB failures: no complete manifest for partial exports; existing complete backup survives; no partial imported meeting and no orphan audio on failure.
- Automatic jobs wait for finalization, later edits create a new revision, disablement cancels pending export, missing destination retries, and UI never reports verified remote upload.
- Audio round-trip with injected synthetic keys/data roots, never the production `dev.key` resolver.
- Unsupported SQLite schema leaves DB and sidecars byte-identical; supported migration tests preserve a seeded library.
- Light/dark accessible settings states, with disabled/loading/error/success and import preview.

### Gaps
A complete voice-library transfer is deliberately not part of this minimum: existing egress policy permits only self-profile ciphertext with explicit consent. A future encrypted profile bundle must preserve model identity/dimension and negative samples, prove consent and recovery, and avoid cross-model matching. Backups here restore independent copies; simultaneous multi-device editing still needs record-level conflict/tombstone semantics, not folder synchronization. These are product limits to state clearly rather than imply they are already solved.
