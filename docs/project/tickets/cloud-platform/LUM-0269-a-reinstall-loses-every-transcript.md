# LUM-0269 — A reinstall loses every transcript, and the voice library forgets everyone

**Status:** In Review
**Track:** cloud-platform
**Priority:** P0
**Type:** bug
**Owner:** Numan Ibn Mazid
**Created:** 2026-08-29
**Updated:** 2026-09-14
**Issue:** #344
**Landed:** a78e25effe9ffc28199a2856c681f26dfcebb687
**Related:** LUM-0160 (the containment that caused this), LUM-0159, LUM-0264
(folders/tags have the same class of gap), LUM-0033

## What the owner reported

> I reinstalled and setup this app in a fresh machine, though my meetings are
> showing but data are lost - like no transcription is showing, voices library
> all are showing 0 sessions, also lot of data are not synced from cloud.

Every part of that report is accurate, and the cause is one thing, not three.

## The measurement

Row counts from the owner's freshly restored local database, read only:

| table | rows | came back from the cloud? |
| --- | --- | --- |
| `meeting` | 367 | yes |
| `summary` | 230 | yes |
| `voice_profile` | 128 | yes |
| `voice_profile_identifier` | 1651 | yes |
| `session_chat_message` | 88 | yes |
| `recording` (metadata rows) | 367 | yes |
| **`transcript_document`** | **0** | **no** |
| **`transcript_segment`** | **0** | **no** |
| **`speaker`** | **0** | **no** |
| `folder`, `tag`, `meeting_tag` | 0 | no (LUM-0264) |
| recording audio files present on disk | 1 of 333 referenced | no — audio is device-local by design |

`sync_pull_cursor` confirms it directly: every table has an advanced cursor
except `transcript_document`, which sits at `0` for both of the owner's user
ids because the pull is disabled before it ever reads a cursor.

## One root cause, three symptoms

`sync/mod.rs` pins `TRANSCRIPT_BODY_SYNC_ENABLED = false` (LUM-0160, to stop
unsealed gzip transcript bodies reaching the sync service). With that flag off:

- `push_tick.rs` classifies every queued `transcript_document` row as
  `suppressed_sensitive`, drops it from the queue, and logs a count. Transcript
  bodies have therefore **never been uploaded** since the containment landed.
- `pull_tick.rs::pull_transcript_documents` returns before fetching anything.

So a reinstall restores the meeting list and the summaries — and nothing that
lives in the transcript document. The other two symptoms fall out of that one:

**No transcription.** There is no document to render.

**Voice library shows 0 sessions for all 128 profiles.**
`list_voice_library_profiles` computes `sessions_attended` as
`COUNT(DISTINCT sp.meeting_id)` over `LEFT JOIN speaker sp`. The `speaker`
table is built by `materialised_view::apply_transcript_document_in_transaction`
from the transcript document. No document, no speaker rows, no counts — the
voiceprints themselves are intact and every profile is still there.

This is why the fix is single-rooted: restoring transcript document sync
restores transcripts, segments, speaker rows, voice-library counts, and the
`meeting_search` index in one move, because they are all materialised from the
same document.

## What is not recoverable

The owner has decided (2026-08-29) not to probe the cloud tenant for
pre-containment bodies and confirmed the previous machine and its `~/.lumen`
are gone. The transcripts for the existing 367 meetings are therefore treated
as lost, and this ticket does not promise their return.

One free hedge is in scope: the restored pull path ingests a legacy
unsealed body **only when no local document exists for that meeting**
(fill-only, never overwriting). If bodies pushed before 2026-07-30 do still
sit in the remote table, they come back on their own when sync is re-enabled.
No probe, no promise, no risk to newer local data.

Recording audio is out of scope. Audio blobs are deliberately device-local;
only `recording` metadata syncs. That is a design decision, not a defect, but
the UI must stop implying otherwise (see acceptance).

## Goal

A reinstall on a new machine restores the owner's transcripts, and the sync
service still cannot read them.

## Scope

1. **Sealed document envelope** — a versioned, authenticated envelope for
   transcript bodies, built on the existing AES-256-GCM + AAD primitives in
   `crypto/voiceprint.rs`. New module, transcript-specific AAD domain.
2. **Key lifecycle that survives a reinstall.** A library DEK in the OS
   keychain, escrowed under an owner-chosen recovery passphrase using the
   existing Argon2id `escrow_dek` / `recover_dek`. The escrow blob syncs; the
   passphrase never does. A new device unlocks with the passphrase.
3. **Push/pull wiring** — seal on push, open on pull, flip
   `TRANSCRIPT_BODY_SYNC_ENABLED`, keep the OCC/conflict rules already in
   `sync/conflict.rs` untouched.
4. **Legacy fill-only ingest** as described above.
5. **Honest UI** — Settings states what is backed up and what is not (audio
   is not), and surfaces the passphrase setup plus the unlock prompt.

### Out of scope

- Recording audio sync.
- `folder` / `tag` / `meeting_tag` sync — LUM-0264 owns it, and its ordering
  constraint (tables before the columns that reference them) still applies.
- Speaker identification accuracy — LUM-0267 owns it.
- Remote erasure / cryptographic destruction, which remains LUM-0160's.

## Acceptance criteria

- [ ] A transcript body written on device A is readable on device B after a
      clean install, given the recovery passphrase. *(Unit-level: the envelope
      round-trips under a recovered key, and `restore_transcript_key` installs
      the account key from the escrow. The two-device walk itself is listed
      under remaining work below.)*
- [x] The remote `transcript_document.content` contains no gzip magic and no
      recoverable plaintext without the client key, verified against an
      isolated local libSQL target with canary text — never a personal tenant.
      *(`a_sealed_body_stored_remotely_yields_no_canary_and_no_gzip_magic`.)*
- [x] Pulling a transcript document rebuilds `transcript_segment` and
      `speaker`, and the voice library reports non-zero `sessions_attended`
      for a profile that spoke in that meeting.
      *(`pulling_a_transcript_restores_the_segments_speakers_and_session_count`
      walks 0 sessions → 1.)*
- [x] A legacy unsealed remote body is ingested when no local document exists
      and is ignored when one does. *(Two tests, fill and refuse-to-displace.)*
- [x] Without the passphrase, a new device syncs everything else and reports
      transcripts as locked rather than as absent or empty. *(Pull returns
      before touching the cursor; push defers instead of ACKing; Settings says
      "Locked".)*
- [x] Settings states plainly that recordings stay on the device.
- [x] `TRANSCRIPT_BODY_SYNC_ENABLED` is true, and the assertion that pinned it
      false now pins the opposite invariant.

## Verification

- `cargo test --bins --manifest-path apps/desktop/src-tauri/Cargo.toml` for the
  crypto, codec, push, pull, and materialisation paths.
- A canary round-trip against an isolated local libSQL file, asserting the
  stored bytes contain neither the canary phrase nor `LZ1:`/zlib magic.
- `pnpm lint`, `pnpm typecheck`, `pnpm test` for the Settings surface.
- `pnpm ci:parity --commit <sha>` while hosted CI is billing-blocked.

## Notes — capabilities selected (2026-08-29)

Worked in-session without subagent fan-out: the diagnosis was a handful of
targeted reads and one read-only SQLite query, and the fix is a single
coherent change to one subsystem. Spawning explorers would have cost more than
it returned (`.rules/PROCESS.md` §4, smallest sufficient machinery). The
repository's own `.rules/security-and-privacy.mdc` governed the database
inspection: counts only, nothing copied, nothing modified.

## Project board sync is pending — owner action needed (2026-08-29)

Issue [#344](https://github.com/NumanIbnMazid/lumen/issues/344) exists with its
`P0` / `track:cloud-platform` / `type:quality` labels. Adding it to the Lumen
Redesign project failed:

```text
gh project item-add 2 --owner NumanIbnMazid --url .../issues/344
error: your authentication token is missing required scopes [read:project]
```

The local `gh` token cannot read or write Projects, and the refresh is an
interactive browser flow this session cannot run. The board therefore does not
yet show this ticket, and no agent should claim it does. To clear it:

```bash
gh auth refresh -s read:project,project
```

Then add the item and populate `Status` (In Progress), `Lumen Status`
(In Progress), `Priority` (P0), `Track` (cloud-platform), `Ticket ID`
(LUM-0269), and `Type` (bug).


## Progress — 2026-08-29

Landed on `fix/lum-0269-sealed-transcript-sync`, four commits, not yet merged.

| commit | what |
| --- | --- |
| `0da113c` | sealed envelope, account key + escrow, push/pull wiring, flag flip |
| `49e479c` | the Settings section, so the passphrase is reachable |
| `2800b46` | the pulled-transcript → voice-library chain, pinned end to end |
| `98fe802` | LUM-0267's sub-floor identification gate (separate ticket) |

### Verified here

- `cargo test --bins` — 1552 tests. Two pre-existing flakes are described
  below and are not from this branch.
- `scripts/speaker-harness.sh library` — passes.
- `pnpm exec vitest run` (desktop) — 1763 passed across 158 files.
- `tsc --noEmit` — clean. `biome check` — clean on every file touched.
- Rust build — zero warnings.

### Remaining before this can be called done

1. **The two-device walk.** Everything above is unit- and integration-level.
   The acceptance criterion is a real second device restoring with the
   passphrase, and that has not been run.
2. **`pnpm ci:parity --commit <sha>`**, per `.rules/blocked-verification.mdc`.
3. **A PR and owner review.** Sync is the subsystem where a half-finished
   change is worse than none (LUM-0264 says so in its own words), and this one
   touches the push queue, the pull cursor and a new key.

### Parity verdict, and what it took to get there

`pnpm ci:parity --commit 1fd8073` returns **`local-parity-pass`** — every job
green, 1554 Rust tests under nextest, 2631 TS tests.

Two obstacles on the way, neither caused by this branch:

- **The clone was shallow** (167 commits), which silently failed
  `check-ticket-status.mjs` on thirteen tickets by resolving `**Landed:**`
  commits that were simply not fetched. It named tickets and commits and never
  mentioned depth, so it read as a process violation. `git fetch --unshallow`
  → 1371 commits, gate green. This is a reinstall consequence like the rest of
  this ticket; written up in `docs/guides/12-FRESH-MACHINE-SETUP.md`.
- **The Rust suite is not reliably green under plain `cargo test`** — 1, 2 and
  1 failures across three consecutive runs on `origin/main` in a clean
  worktree, always the same three tests, each passing alone. Under `nextest`
  (what parity uses) it is 1554/1554, so the gate is unaffected. Shared-process
  state; filed separately.

The root `pnpm lint` also fails on two pre-existing `a11y` errors in
`RecapTemplatePicker.tsx`. That is `turbo lint` running the desktop package's
`biome check --write src/`; parity's lint job runs `biome check .` and passes.
A developer annoyance, not a gate.

### Owner action needed

`gh` cannot reach Projects (missing `read:project` scope), so issue #344 is
**not on the board**. See the note above for the command.


## PR review repair — 2026-09-09

PR #345 remains In Progress. The GitHub Project item is now present,
unarchived, and read back with all six required fields; both status fields
are In Progress. The historical missing-scope notes above describe the
August state and no longer block board synchronization.

Repaired the account and recovery races found during independent PR review:

- Account-bound keychain entries and atomic owner-only key/id files prevent
  one signed-in account from adopting another account's transcript key.
  Legacy unscoped keys require recovery from the account's escrow.
- Session snapshots reject absent, expired, or changed accounts, including
  switching away and back while an operation is pending.
- First setup inserts escrow only if absent. Rewrap and reset compare the
  previous key ID and row version. Local installation follows successful
  publication; a losing or failed write cannot enable its rejected key.
- Every transcript write checks the active remote escrow key in the same SQL
  statement, so an old device cannot upload more backups under a reset key.
- Transcript pulls page by timestamp plus meeting ID. Recovering a key
  rewinds that account's transcript cursor before installation, so documents
  skipped under a wrong key become retryable.

Scope is transcript crypto, backup IPC, and sync source plus regressions.
Folder/tag synchronization belongs to PR #347 and is unchanged here. No
private stores or live services were accessed for these tests.

Verification in the repair worktree:

- `cargo test -p lumen --bin lumen transcript_ -- --test-threads=1`:
  268 passed, including a two-device setup barrier, account switching,
  interrupted file publication, CAS races, 301 tied-time documents, and
  restoring a previously skipped encrypted document.
- `pnpm --filter @lumen/desktop exec vitest run
  src/components/TranscriptBackupSection.interaction.test.tsx`: 8 passed.
- Core and desktop `tsc --noEmit`, Rust formatting, diff whitespace, and the
  repository privacy check passed.
- `cargo clippy -p lumen --bin lumen -- -D warnings` failed on four unchanged
  files in this older PR base: calendar, speaker engine, Speechmatics, and
  vocabulary. Their source matches the base exactly. No gate or threshold
  was weakened; the combined candidate must pass its full verification.

Capability selection: the Supabase skill informed strict session validation;
current session documentation and changelog were read. No Supabase schema,
permissions, endpoint, or dependency change was needed. The assigned
implementer owns this repair; independent review and integration belong to
its parent. A real two-device UI/service exercise and complete local CI
parity remain required before the broader feature is considered verified.

## Recovered candidate review — 2026-09-14

All four additional review findings are repaired and independently accepted for integration: database-before-session locking without recursive lookup; legacy plaintext conflict preservation; account/key-scoped, atomic requeue of existing backups; and first-time Set up backup with existing remote escrow protection. Independent verification passed 295 transcript tests and 24 frontend/theme tests. No source or private account data was changed by the reviewer. Complete clean-commit parity and real two-device restoration remain outstanding; the previous older candidate's parity does not verify these repairs. Seven older-base Clippy diagnostics are recorded, not called passing. Status remains In Progress until integration and the required acceptance.

## Landed implementation; native recovery QA remains — 2026-09-14

PR #345 merged as commit SHA `a78e25effe9ffc28199a2856c681f26dfcebb687`. Its tree exactly matches independently reviewed candidate `1988f4f3280fe88352ff5b5165f4534a042452c2`. Complete clean-commit local parity passed all applicable jobs: 2651 TypeScript tests passed with84 skipped;1639 Rust tests passed with51 skipped. Python jobs were inapplicable because no sidecar exists. Hosted jobs could not start because of billing; the existing owner authorization and exact report are recorded in the PR, with hosted rerun follow-up #390. Linux, hosted workflow mechanics, service/secret-dependent steps, Linux Tauri bindings and Node20 remain outside local coverage. Real two-device cloud/native-key-store restoration has not been exercised, so the ticket is In Review and its end-to-end acceptance remains unchecked. Earlier pending-review/parity notes are historical.
