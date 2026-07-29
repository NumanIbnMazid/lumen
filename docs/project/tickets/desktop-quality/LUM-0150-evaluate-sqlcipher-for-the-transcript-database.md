# LUM-0150 — Encrypt the transcript database at rest (SQLCipher evaluation)

**Status:** Todo
**Track:** desktop-quality
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-28
**Updated:** 2026-07-28
**Issue:** #191
**Related:** LUM-0145, LUM-0148

## Problem

`~/.lumen/lumen.db` is **63 MB of plaintext SQLite** holding transcripts,
summaries, notes, session chat and the raw `voice_profile.acoustic_embedding`
blobs. There is no SQLCipher and no `PRAGMA key` anywhere in the build —
`rusqlite = { version = "0.32", features = ["bundled"] }` is plain bundled
SQLite. Two shipped docs claim otherwise (`docs/04-DATABASE.md:3`,
`website-docs/index.md:24`); tracked as false claims in LUM-0145.

Measured on the owner's machine: the DB was **0644**, alongside a **1.1 MB WAL**
(which holds recently written transcript text verbatim) and **four `.bak`
copies** at the same mode — 15.7 MB, 8.4 MB, 8.0 MB and 766 KB of additional
plaintext transcripts.

**Interim mitigation already landed** (LUM-0145, `db/mod.rs`): file mode is
tightened to 0600 at open time for the DB, its `-wal`/`-shm`/`-journal`
sidecars, and every sibling backup; `backup_and_remove_legacy_db` now sets 0600
explicitly rather than inheriting the source mode via `fs::copy`. That closes
the *other local account* threat. It does **not** encrypt anything.

> **2026-07-29 — the interim mitigation is now verified at native tier**
> (previously code-read only, with the owner's file still 0644 on disk and no
> observation that the fix worked). A fresh DB created by a **rebuilt** binary
> in an isolated root came out:
>
> ```
> -rw-------  lumen.db
> -rw-------  lumen.db-shm
> -rw-------  lumen.db-wal
> ```
>
> Mechanism worth recording, because it is not obvious and a naive fix would
> get it wrong: the chmod runs at `DbHandle::open()` *before* SQLite creates
> `-wal`/`-shm`, and **SQLite propagates the main database file's mode to the
> sidecars it creates**. So tightening the main file is sufficient for
> subsequently-created sidecars, and the explicit sidecar handling covers the
> ones that already exist. The owner's on-disk 0644 is therefore explained by a
> **stale running binary**, not a broken fix — measured rather than assumed.
> **Still unexercised at native tier:** the `.bak` branch (no `.bak` files
> existed in the isolated root). Evidence and method in
> `docs/project/handoffs/session5/W5-plaintext-audio.md`.
>
> Related scope correction from the same pass: LUM-0148 found that
> `~/.lumen/tmp` held **123 fully-decrypted meeting WAVs, 7.9 GiB, all 0644** —
> so before that fix, *audio* was the larger plaintext asset on disk, not the
> 66 MB transcript DB. That does not change this ticket's verdict, but it does
> mean "the DB is the biggest plaintext blob" is no longer a safe premise for
> prioritising it.

## Goals

- Decide whether the transcript DB is encrypted at rest, and if so, ship it
  safely for existing users.

## Feasibility assessment

**Verdict: feasible, ~2–3 days, but the migration — not the crypto — is the
whole risk.**

### Library

`rusqlite` supports SQLCipher via the `sqlcipher` feature, which links a system
SQLCipher instead of the bundled amalgamation. This **conflicts with
`bundled`**, so it is not an additive flag — it changes how SQLite is obtained
on every platform. Options:

- `bundled-sqlcipher` — bundles SQLCipher itself. Simplest, keeps the
  no-system-dependency property the current comment says was the point of
  `bundled`.
- `bundled-sqlcipher-vendored-openssl` — also vendors OpenSSL. Heavier build,
  fewer platform surprises. Likely the right choice for a signed desktop app
  shipping to machines Lumen does not control.

Either way this is a **build-system change** affecting macOS and Windows CI and
binary size. Verify before committing to an estimate — the crate's platform
support for these features is the thing most likely to cost a day.

### Key storage

Solved pattern already in this repo: `crypto/voiceprint_key.rs` does
keychain-primary with a 0600 file fallback and handles the macOS
signing-identity ACL revocation case. Reuse it verbatim; do **not** reuse
`dev.key`, which is a plaintext file next to the data it protects (LUM-0145).

### Migration of the existing 63 MB DB

The real work. Standard path is `sqlcipher_export()`:

```sql
ATTACH DATABASE 'lumen-encrypted.db' AS enc KEY '<key>';
SELECT sqlcipher_export('enc');
DETACH DATABASE enc;
```

Requirements:
- Needs ~63 MB free space for the second copy; check before starting.
- Must be atomic from the user's perspective: export → verify row counts and
  `PRAGMA integrity_check` on the new file → only then swap → keep the old file
  until the next clean launch.
- WAL must be checkpointed first.
- **A half-migrated DB is data loss.** This is why it is not being done in the
  same pass as a permissions fix.

### Performance

SQLCipher's default 256 000 PBKDF2 iterations are a one-time cost at open; page
encryption adds a few percent to I/O. For a 63 MB local DB with this query
profile the effect should be unnoticeable — but **measure**, because the live
transcript path is already latency-sensitive (LUM-0090).

### What it does and does not buy

- **Does:** protects transcripts if the DB file is copied off the machine —
  backups, cloud-sync folders, a stolen unlocked-disk image.
- **Does not:** protect against anything running as the user, which is the
  threat model most people imagine when they read "encrypted". Full-disk
  encryption already covers the stolen-laptop case on a modern Mac. Claiming
  more than this is how `docs/04-DATABASE.md:3` became false.

## Acceptance criteria

- [ ] Decision recorded on whether to ship SQLCipher.
- [ ] If yes: key in the OS keychain, migration verified on a **copy** of a real
      63 MB DB before any user's file is touched, rollback path documented.
- [ ] `docs/04-DATABASE.md` and `website-docs/index.md` state whatever is
      actually true when this closes.

## Verification

- [ ] Migrate a scratch copy of the owner's DB; assert identical row counts
      across every table and a clean `PRAGMA integrity_check`.
- [ ] Measure app-open and live-transcript write latency before/after.
- [ ] Confirm a fresh install creates an encrypted DB with no migration path
      taken.

## Owner-gated — do not proceed without the owner's decision

- **Encrypting the owner's live 63 MB database is destructive and
  irreversible.** It must not be run against his real file by an agent. He
  decides when to migrate, having been told the rollback story.
- Binary size and build-time increases from vendoring OpenSSL.

## Notes / updates

- 2026-07-28 — Raised by the security/privacy audit. Recommendation: **do the
  0600 mitigation now** (landed) and treat encryption as a deliberate,
  separately-scheduled migration rather than bundling it with a permissions fix.
