# LUM-0148 — A crash before finalize leaves meeting audio unencrypted on disk

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-28
**Updated:** 2026-07-29
**Issue:** #189
**Related:** LUM-0144, LUM-0145, LUM-0150

> ## ⚠ 2026-07-29 — the headline number in this ticket is 0.2% of the exposure
>
> The 18.8 MB of crash orphans below is real and reproduced exactly. It is **not
> the main leak**. `crypto::decrypt_to_temp` writes a **fully decrypted copy of a
> meeting** to `~/.lumen/tmp/{meeting_id}_{uuid}.wav` on every playback and every
> post-meeting batch STT run, at the umask, and nothing has ever deleted them.
>
> Measured read-only on the owner's machine, 2026-07-29:
>
> | | |
> |---|---|
> | plaintext WAVs in `~/.lumen/tmp` | **123** |
> | total | **8,454,662,052 B = 7.9 GiB** |
> | mode | **0644 — 123 of 123** |
> | distinct meetings | 73 |
> | oldest | 2026-07-20 (9 days resident) |
> | worst duplication | one meeting in **10** full copies; 1.6 GiB for another |
>
> This accrues on **completely successful** use, not on crashes. It is 447x the
> orphan volume and it defeats encryption-at-rest in practice. Scope of this
> ticket is widened to cover it.

## Problem

"Audio is encrypted at rest" is true only on the happy path. Recording writes a
**plain `<epoch>.wav`** and encrypts it **at finalize**
(`audio/mod.rs` → `RecordingHandle::finalize_encryption` → `crypto::encrypt_file`,
which writes `.wav.enc` and then deletes the plaintext). Any session that dies
before finalize — crash, force-quit, OS kill — leaves its audio unencrypted,
permanently, at the process umask.

**Measured on the owner's machine (tier-1 real user data, read-only):**

- `~/.lumen/recordings/` holds **20 `*.wav.enc`** and **5 plaintext `*.wav`**.
- The 5 plaintext files total **~18.8 MB** of real meeting audio, mode **0644**
  (world-readable).
- Every one of the 5 begins `52 49 46 46 | 00 00 00 00 | 57 41 56 45` — `RIFF`,
  **size field zero**, `WAVE`. A `.wav.enc` sampled for contrast begins with
  high-entropy bytes, as expected.

A zeroed RIFF size field on all five is the fingerprint: the WAV header was
never finalized. The dates span **2026-07-26 and 2026-07-28** — reproducible
across sessions, not a one-off.

`548df061-…` is the same session that is stuck in `recording`, soft-deleted, and
was unrepairable by the startup filter fixed under LUM-0144. One root cause,
several distinct harms.

Two secondary exposures found in the same path:

- `crypto::encrypt_file` wrote the `.wav.enc` with `fs::write`, i.e. at the
  umask (0644). The ciphertext is only as private as the file holding it, and
  the key lives in the **same directory tree** (`~/.lumen/dev.key`).
- `~/.lumen/.env` is **0644** (876 bytes). `.env` files typically hold
  credentials. `~/.lumen/dev.key` is correctly 0600, so the pattern exists in
  this codebase and `.env` diverges from it. **The app reads this file
  (`main.rs:151`) but never writes it** — verified — so it is created by the
  installer or by hand, and cannot be fixed by changing a write path.

## Goals

- No meeting audio is readable by other local accounts, on any path.
- Audio that is already exposed is protected **without destroying it** — it is
  exactly the material `retranscribe_meeting` recovery needs.

## Non-goals

- Re-architecting the recorder. Streaming encryption is the better long-term
  design but is a larger change than this exposure justifies right now.

## Scope

### In scope

- Encrypting orphaned plaintext WAVs left by earlier crashes.
- 0600 on ciphertext at creation.
- Closing the crash window at the source.

### Out of scope

- SQLCipher for the transcript DB — LUM-0150.
- Moving `dev.key` into the OS keychain — LUM-0145.

## Acceptance criteria

Each box records the **evidence tier it was verified at**. Unit-test green is
the weakest tier and is labelled as such.

- [x] `crypto::encrypt_file` writes `.wav.enc` at 0600 — now **at creation**
      (`open(2)` mode), not chmod'ed afterwards. *(unit + native)*
- [x] A sweep exists that seals orphaned plaintext WAVs **in place**, removing
      the plaintext only after the ciphertext is confirmed written and non-empty.
      Idempotent. *(unit + native)*
- [x] The sweep is **wired into startup** and observed running in the real
      binary against an isolated root. *(native — log quoted in the findings
      doc; `strings` check confirms the binary was not stale)*
- [x] The recorder's staging WAV is created 0600 **at creation**. *(unit: the
      real `create_recording_writer` + real `hound` writer under a concurrent
      mode observer with a working control arm. **Not** observed mid-recording
      in the running app — that needs the UI harness.)*
- [x] The decrypt cache (`~/.lumen/tmp`) is created 0600 and bounded.
      *(unit + native)* — **new scope, see the banner above.**
- [x] Pre-existing `.wav.enc` left at 0644 by older builds are tightened.
      *(unit + native; 20 such files on the owner's disk)*
- [x] `scripts/decrypt-recording.mjs` writes its plaintext at 0600 and warns.
      *(exercised end-to-end against an isolated fake `$HOME`)*
- [ ] `~/.lumen/.env` is not world-readable on a fresh install. **Not done** —
      the app reads but never writes it, so no code change fixes it; needs the
      installer or a manual `chmod 600`.

## Verification

- [x] Read-only `ls -l` + header check on the owner's `~/.lumen/recordings`
      reproduces the finding: 5 files, 0644, all with a zeroed RIFF size field.
- [x] **Refuted** the competing hypothesis that some orphans are
      `decrypt-recording.mjs` output: all five are **alone in their meeting
      directory** with no `.wav.enc` sibling, so none can be script output —
      and each is therefore the **only copy** of that audio, which is why the
      sweep encrypts rather than deletes.
- [x] Confirmed the sealed orphan decrypts and the payload is intact
      *(byte-for-byte round trip asserted in the sweep test)*.
- [x] Every sweep branch asserted against an isolated fixture tree — orphan
      with counterpart, orphan that is the only copy, file being written right
      now, content outside a meeting directory. *(unit + native)*
- [ ] Kill the real app mid-recording and confirm the next launch leaves no
      plaintext WAV. **Not run** — needs the live UI harness.

## 2026-07-29 — outcome

Four write paths published plaintext (or the key) at the process umask; all four
now create at 0600 via `open(2)`, so there is no create-then-chmod window:

| site | was | now |
|---|---|---|
| `audio/mod.rs` session WAV | 0644 **for the whole meeting** | 0600 at creation |
| `crypto/mod.rs` decrypt output | 0644, **7.9 GiB accumulated** | 0600 at creation |
| `crypto/mod.rs` `.wav.enc` | `fs::write` + chmod (race) | 0600 at creation |
| `crypto/mod.rs` `dev.key` | `fs::write` + chmod — **race on the AES-256 master key** | 0600 at creation |

`sweep_orphaned_plaintext_recordings` and `OrphanSweepReport` previously had
**one grep hit each — their own definition**. Both are now called from
`main.rs` inside Tauri's `setup` closure, which completes before the event loop
dispatches any IPC, so no recording or playback can be in flight. A 5-minute
mtime grace is a second guard: a live recording is indistinguishable from a
crash orphan on disk, and sweeping one would have destroyed a meeting in
progress. Securing is never age-gated; only deletion is. Unknown mtime is
always treated as "too recent to touch".

`cargo check --all-targets` exit 0; `cargo test` → **`test result: ok. 897
passed; 0 failed; 11 ignored`** (read from the `test result:` line, not an exit
code). No dead-code warning remains for any symbol added or touched.

**⚠ OWNER-GATED before this is called done.** On the next launch of a rebuilt
app the sweep acts on the owner's real files: seals 5 orphans, chmods ~148
files, and **deletes ~116 files / ~7.5 GiB** of redundant decrypted copies.
Deletions are limited to copies whose ciphertext is still present; anything
unprovable is secured and kept. Still, that is not reversible — the reclaim half
can be made opt-in or the 24 h window widened without affecting the
(non-destructive) securing half.

**Item 3 (`lumen.db` 0644) resolved as a side finding:** a fresh DB created by
the rebuilt binary in an isolated root came out `-rw-------` for `lumen.db`,
`-wal` **and** `-shm`. `restrict_local_db_permissions` works; SQLite propagates
the main file's mode to the sidecars it creates afterwards. The owner's 0644
files are a **stale running binary**, now measured rather than assumed. The
`.bak` branch was not exercised at native tier.

## Implementation notes

Landed in `crypto/mod.rs` (owned by the security/privacy pass):

- `restrict_permissions_0600` — best-effort chmod helper, non-fatal.
- `encrypt_file` now tightens the `.wav.enc` it just wrote.
- `sweep_orphaned_plaintext_recordings(&Path) -> OrphanSweepReport` — walks
  `recordings/<meeting>/`, finds `*.wav` with no sibling `*.wav.enc`, encrypts
  each to the same artifact the normal finalize path produces, and removes the
  plaintext **only after** verifying the ciphertext exists and is non-empty. A
  file that fails to encrypt is left exactly as it was.

**Deliberately not wired into startup by this pass** — `main.rs` was owned by a
parallel workstream. Required call site, after the DB opens and before the
recovery sweep:

```rust
// LUM-0148: seal audio a crash left in plaintext before anything else reads it.
let rec_dir = /* same dir the recorder uses: settings recordings path
                 or ~/.lumen/recordings */;
let _ = crate::crypto::sweep_orphaned_plaintext_recordings(&rec_dir);
```

**Constraint for the recovery workstream:** the sweep **encrypts, it does not
delete**. Audio survives as `.wav.enc`, which `der_eval` and playback already
decrypt. But these WAVs have a **zero-length RIFF size field** — decrypting one
yields bytes a strict WAV parser may reject until the header is repaired. The
PCM payload itself is intact. `retranscribe_meeting` must repair the header (or
read the payload length from the file size) rather than trusting the RIFF field.

## Risks / edge cases

- A sweep that runs while a recording is genuinely in flight must not seal a
  file still being written. The sibling-`.enc` check does not cover this; the
  startup call site is safe because no recorder exists yet, but the sweep must
  **not** be moved to a periodic timer without an in-flight guard.
- Sealing changes the on-disk name. Any DB row pointing at the `.wav` path needs
  to resolve the `.enc` sibling — `ipc/pipeline.rs` already does this for the
  normal path, but it should be re-checked for swept files.

## Notes / updates

- 2026-07-28 — Raised during the security/privacy audit after a peer agent
  measured the plaintext files. Independently verified before acting: file
  count, modes, byte headers, and the finalize-time encryption mechanism.
- 2026-07-28 — The owner's files were **not** modified, moved, encrypted or
  deleted. Sealing his existing exposed audio is a change to his real data and
  is left to him to trigger by running the app once the call site lands.
