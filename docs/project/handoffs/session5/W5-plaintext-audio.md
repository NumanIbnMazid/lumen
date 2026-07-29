# W5 — LUM-0148 plaintext meeting audio (staff-engineer / security-privacy)

Session 5, 2026-07-29. **This supersedes the partial W5 block appended earlier
in this file** (which stopped after the measurements). Owned files:
`crypto/mod.rs`, `audio/mod.rs`, `main.rs`, plus `scripts/decrypt-recording.mjs`
handed over mid-task by a peer agent.

---

## HEADLINE — the ticket understated the exposure by 447x, and it is now fixed

`~/.lumen/tmp` held **123 fully-decrypted meeting WAVs, 7.9 GiB, every one
0644**, versus the 18.0 MiB of crash orphans the ticket was filed for. Four
distinct write paths published plaintext (or the AES key) at the process umask.
All four now create at 0600 via `open(2)`, and a startup sweep — **proven
running in the real binary** — secures and bounds what already exists.

---

## 1. What was measured (tier 1: the owner's real machine, read-only)

Nothing under `~/.lumen` was modified, moved, chmod'd or deleted at any point.
Verified after every experiment; final state re-checked at the end (§7).

### 1a. `~/.lumen/tmp` — the decrypt cache, never previously reported

| | |
|---|---|
| plaintext `.wav` | **123** |
| total | **8,454,662,052 B = 7.9 GiB** |
| mode | **0644 — 123 of 123** |
| distinct meetings | 73 |
| oldest | 2026-07-20 22:30 (9 days resident) |
| worst duplication | one meeting in **10** copies; another 2 x 853 MB = 1.6 GiB |
| content check | `RIFF....WAVE` magic confirmed on samples |

Mechanism, read in full rather than inferred: `decrypt_to_temp`
(`crypto/mod.rs`) → `decrypt_file_with_progress` → **`std::fs::File::create(dst)`**
with no mode and **no `restrict_permissions_0600` anywhere on that path** —
unlike the `.enc` path, which had one. The doc comment stated the policy
outright: *"Old files are left on disk until optional cleanup later."* The
cleanup was never written; `grep` finds no reaper.

Callers are **in-app playback** and **post-meeting batch STT**, so this fills on
completely successful use. It is not a crash artifact. Encryption-at-rest was
defeated in practice: 7.9 GiB of world-readable plaintext beside a 0600 key.

### 1b. `~/.lumen/recordings` — crash orphans (prior figure reproduced exactly)

5 files / 18,890,752 B / all 0644, dates 2026-07-26 and 2026-07-28. 20
`.wav.enc` alongside — **all 20 also 0644** (previously unreported;
`encrypt_file` only learned to tighten recently, so everything finalized before
that is still loose).

### 1c. `~/.lumen` DB family — item 3's claim, now settled

Owner's live files remain `lumen.db` 0644 / `-wal` 0644 / `-shm` 0644 / four
`.bak` 0644, and `~/.lumen/.env` **0644 containing vendor credentials**.
`dev.key` is correctly 0600. See §5 for the verdict on why.

---

## 2. A peer's hypothesis, tested and REFUTED

A peer agent proposed that some of the 5 orphans might be output of
`scripts/decrypt-recording.mjs` rather than crash residue — which would move
the fix from "sweep at startup" to "fix the script", a materially different
conclusion. Correctly flagged; **it does not survive measurement.**

The script writes its plaintext *next to the ciphertext it decrypted*. So script
output must have a `.wav.enc` sibling. Measured, per file:

```
cc54d43d-…/1785020203.wav   siblings: 1785020203.wav          RIFF size 00000000
548df061-…/1785247454.wav   siblings: 1785247454.wav          RIFF size 00000000
bc43d4f9-…/1785020114.wav   siblings: 1785020114.wav          RIFF size 00000000
42e7f1ae-…/1785247372.wav   siblings: 1785247372.wav          RIFF size 00000000
36334b9a-…/1785020855.wav   siblings: 1785020855.wav          RIFF size 00000000
```

**Every one is alone in its meeting directory.** No `.wav.enc` exists for any of
them, and all five carry the zeroed RIFF size field of an unfinalized header.
None is script output; the crash-residue story stands.

**This also settles the destructive-design question the brief raised.** These
five orphans are **the only copy** of that audio — there is no ciphertext to
fall back on. A sweep that *deleted* orphans would have destroyed five real
meetings. The sweep encrypts first and removes the plaintext only after
confirming the ciphertext is written and non-empty. That design is now backed by
measurement, not preference.

The peer's other two points were correct and are fixed (§3d).

---

## 3. What was changed

### 3a. `crypto::create_private_file` — the primitive (`crypto/mod.rs`)

```rust
std::fs::OpenOptions::new().write(true).create(true).truncate(true)
    .mode(0o600).open(path)
```

The mode is an **argument to `open(2)`**, so the file never exists at another
mode. umask can only clear bits and 0600 has none to clear, so the result is
exactly 0600 under any umask. A pre-existing file keeps its own mode (`open(2)`
ignores `mode` unless it creates), so that branch gets an explicit tighten —
irrelevant in practice since every caller writes a fresh unique path.
Companions: `write_private_file`, `create_private_dir_all` (0700 dirs).

Applied to all four leaking sites:

| site | was | now |
|---|---|---|
| `audio/mod.rs` session WAV | `WavWriter::create` → 0644 **for the whole meeting** | 0600 at creation |
| `crypto/mod.rs` decrypt output | `File::create` → 0644, **7.9 GiB** | 0600 at creation |
| `crypto/mod.rs` `.wav.enc` | `fs::write` then chmod (race) | 0600 at creation |
| `crypto/mod.rs` `dev.key` | `fs::write` then chmod (**race on the AES-256 master key**) | 0600 at creation |

The `dev.key` race was not in the brief and is the one place a window is
unarguable: the key was world-readable between two syscalls at generation.

`audio/mod.rs` gained `create_recording_writer(path, spec) -> SharedWriter`, the
single function `RecordingHandle::start` now calls — extracted so the real
writer path is directly testable.

### 3b. Startup sweep — wired, and conservative by construction

`crypto::sweep_plaintext_at_startup(recordings_dir, cache_dir)` called from
`main.rs` inside Tauri's `setup` closure, which completes **before the event
loop dispatches any IPC** — so no recording or playback this process starts can
be in flight. Synchronous on purpose; backgrounding it would trade that ordering
guarantee for a race against the first recording. Measured cost on the fixture:
**0 ms**.

Decision table — what it will and will not do:

| case | action | why |
|---|---|---|
| orphan, no ciphertext, aged | **encrypt → then remove plaintext** | only copy; preserved before anything is removed |
| orphan, **fresh mtime** | chmod 0600, bytes untouched | may be a **live recording** — indistinguishable on disk |
| plaintext **beside** a `.wav.enc` | chmod 0600, kept | `decrypt-recording.mjs` output; the user asked for it and may be playing it |
| pre-existing `.wav.enc` at 0644 | chmod 0600 | 20 such on the owner's disk |
| cache entry, aged, **ciphertext exists** | delete | provably redundant |
| cache entry, **no ciphertext** | chmod 0600, **kept, logged loudly** | might be the only copy |
| cache entry, recent | chmod 0600, kept | possible in-flight playback |
| cache entry, unparseable name | chmod 0600, kept | cannot prove redundancy |
| `.wav` at the recordings root / non-`.wav` | ignored | not a meeting recording |

Two gates, deliberately different: **securing is never age-gated** (every file
found is chmod'd immediately); only *deletion* is. Unknown mtime is always
treated as "too recent to touch" — unknown age never licenses deletion.

`LIVE_RECORDING_GRACE = 5 min`: hound flushes through an 8 KiB `BufWriter`, so at
16 kHz mono i16 (32 kB/s) a live recording's mtime refreshes ~4x/second. Five
minutes is far beyond any flush interval and still sweeps a crash orphan on the
very next launch. `DECRYPT_CACHE_MAX_AGE = 24 h` bounds plaintext lifetime to a
statable number.

### 3c. Dead code eliminated

`sweep_orphaned_plaintext_recordings` and `OrphanSweepReport` had **exactly one
grep hit each — their own definition**. Both are now called. `cargo check
--all-targets` reports **zero dead-code warnings for any symbol I added or
touched** (§4).

### 3d. `scripts/decrypt-recording.mjs`

`writeFileSync(outPath, plaintext)` → `writeFileSync(outPath, plaintext,
{ mode: 0o600 })` + `chmodSync` for the re-run case, plus an explicit stderr
warning naming the file and how to delete it. Default output location left
unchanged deliberately: it is a committed tool with documented behaviour, and
the sweep now secures its output anyway.

---

## 4. Evidence, by tier

### Tier: native — the real binary, isolated root

Built fresh (`cargo build` exit 0, binary `Jul 29 04:43`); confirmed the new code
is actually in it via `strings … | grep -c "LUM-0148 startup plaintext sweep"`
→ **1** (the stale-binary trap this project has hit before). Run with `env -i`
and **`HOME` redirected to the fixture**, so `dirs::home_dir()` — and therefore
`dev.key` resolution — could not reach the owner's data even in principle.

Verbatim, from the running app's own log:

```
[crypto] orphaned plaintext recordings: 1 found, 1 sealed, 0 left in place,
         1 too recent to touch, 1 secured beside existing ciphertext,
         1 pre-existing .wav.enc tightened
[crypto] decrypt-cache entry …/meet-vanished_…wav has no ciphertext counterpart;
         securing to 0600 but NOT deleting (may be the only copy)
[crypto] decrypt cache: 3 found, 3 secured to 0600, 1 reclaimed (0.1 MiB), 2 retained
[crypto] LUM-0148 startup plaintext sweep finished in 0 ms: PlaintextSweepReport {
  orphans: OrphanSweepReport { found: 1, encrypted: 1, failed: 0,
                               skipped_recent: 1, secured_redundant: 1,
                               secured_ciphertext: 1 },
  cache:   DecryptCacheSweepReport { found: 3, secured: 3, reclaimed: 1,
                                     reclaimed_bytes: 65536, retained: 2 } }
```

Post-run fixture, every file `-rw-------`:

```
recordings/meet-live/3000.wav          (live: bytes intact, NOT sealed)
recordings/meet-orphan/1000.wav.enc    (only copy: sealed, plaintext gone)
recordings/meet-paired/2000.wav        (script output: kept)
recordings/meet-paired/2000.wav.enc    (legacy 0644 ciphertext: tightened)
tmp/meet-paired_9999….wav              (recent: kept)
tmp/meet-vanished_1111….wav            (no ciphertext: kept)
```
`tmp/meet-paired_aaaa….wav` is absent — the one provable duplicate, reclaimed.

**This proves the sweep is called at startup** and that every branch behaves as
designed against a real filesystem, not a mock.

### Tier: native — item 3 (DB permissions), previously unsettled

The same isolated run created a fresh DB with the rebuilt binary:

```
-rw-------  lumen.db
-rw-------  lumen.db-shm
-rw-------  lumen.db-wal
-rw-------  dev.key
```

**`restrict_local_db_permissions` genuinely works, sidecars included.** The
mechanism is worth recording because it is not obvious: the chmod runs at
`DbHandle::open()` *before* SQLite creates `-wal`/`-shm`, and SQLite propagates
the main database file's mode to them. So the owner's 0644 files are explained by
a **stale running binary**, exactly as the previous round guessed — that guess is
now measured rather than assumed. It takes effect on his next launch of a rebuilt
app. **Not verified: the `.bak` branch** — the isolated root had no `.bak` files.

### Tier: unit — the race, with a working detector

`no_observable_window_at_a_looser_mode_than_0600` runs a concurrent `stat` loop
against the file while it is written in 32 timed blocks.

The methodological point: asserting the *final* mode is 0600 would also have
passed on the **old** create-then-chmod code, so it proves nothing. The test
therefore runs a **control arm executing the old pattern** and **asserts the
detector catches it**. If the control does not trip, the detector is blind and
the experiment is declared void by the test itself. Only then is the fixed arm
required to show `[0o600]` and nothing else. Both arms use identical timing.

`private_file_is_0600_the_instant_it_exists` stats before a single byte is
written, and asserts the ambient umask is permissive (via a `File::create`
control) so the discrimination is not vacuous on a restrictive machine.

**Ran 10x consecutively, no flakes.** Same observer applied to the real
recording path and the decrypt path.

**Honest limit:** a sampling detector cannot prove absence of a window narrower
than scheduler granularity. The proof of absence is structural — the mode is an
argument to `open(2)`. The detector measures that the structure holds.

### Tier: unit — sweep behaviour

Fixture tree covering all nine rows of the §3b table, asserting per file what was
deleted, quarantined and left alone; that the sealed orphan **decrypts back
byte-for-byte** before its plaintext was allowed to go; and idempotence across
two passes.

### Build and test state (read from `test result:`, never an exit code)

```
cargo check --all-targets   exit 0, 0 errors
cargo test    test result: ok. 897 passed; 0 failed; 11 ignored; 0 measured; 0 filtered out
```
Baseline at end of session 4 was 864. **Zero dead-code warnings for any symbol I
added or touched.** (Remaining warnings — `flush_live_transcript_buffer`,
`build_system_prompt`, `complete_chat_raw`, `variant Session` — are other
workstreams' files.)

`scripts/decrypt-recording.mjs` exercised end-to-end against an **isolated fake
`$HOME` with a throwaway key**; output verified `-rw-------`.

---

## 5. NOT fixed / could not verify — say these plainly

1. **The owner's 7.9 GiB is still on disk at 0644 and I did not touch it.** The
   sweep will secure all 123 files and reclaim ~116 of them (~7.5 GiB) on his
   next launch of a rebuilt app. That is a change to his real data — see §6.
2. **`~/.lumen/.env` is 0644 and holds vendor credentials.** The app reads but
   never writes it, so no code change can fix it. Needs `chmod 600` by hand or
   in the installer. Outside my ownership; not actioned.
3. **The four `.bak` files and the existing `-wal`/`-shm` at 0644** are covered
   by `restrict_local_db_permissions` per code reading, but the `.bak` branch was
   **not exercised** at native tier (no `.bak` in the isolated root). What would
   settle it: seed a `.bak` in the fixture root and re-run.
4. **`decrypt_to_temp` ignores `runtime_paths::lumen_data_dir()`** and hardcodes
   `dirs::home_dir()/.lumen/tmp`. So during a `LUMEN_TEST_DATA_DIR` replay,
   decrypted plaintext still lands in the owner's real `~/.lumen/tmp`. I did
   **not** change it: `ipc/pipeline.rs::validated_playback_plaintext_path`
   hardcodes the same root and would reject the relocated file, and that file is
   not mine. Proposed diff in §8.
5. **The mid-recording mode was not observed in the running app.** Starting a
   recording requires driving the Tauri UI (the qa-live-tester's harness). What I
   verified instead: the exact function `RecordingHandle::start` calls, with the
   real `hound` writer, real i16 samples and real finalize, under the race
   observer. The single untested link is one line inside `start()`, covered by
   the type checker. **Do not let this be reported as "verified in the app".**
6. **0600 does not defend against a process running as the owner.** It defends
   against other local UIDs, group members, and `$HOME`-indexing agents (Time
   Machine, Dropbox/iCloud, Spotlight importers) — which is exactly the realistic
   vector for 7.9 GiB sitting in a home directory. It is a real mitigation, not
   encryption. SQLCipher (LUM-0150) remains the answer for the transcript DB and
   is correctly still deferred; permissions ship now and are honest about scope.

---

## 6. OWNER-GATED

**The startup sweep will act on the owner's real files the next time he launches
a rebuilt app.** Specifically it will: seal 5 orphaned WAVs into `.wav.enc` and
remove the plaintext; chmod ~148 files to 0600; and **delete roughly 116 files /
~7.5 GiB** from `~/.lumen/tmp`.

The deletions are of derived copies whose ciphertext is still present, and
anything unprovable is retained — but it is still ~7.5 GiB of his data
disappearing on launch, and it is not reversible. **Flagging rather than
assuming.** If the owner prefers, the reclaim half can be made opt-in behind a
setting, or `DECRYPT_CACHE_MAX_AGE` raised, without touching the securing half
(which is non-destructive and should ship regardless).

Note the sealed orphans have a **zero-length RIFF size field**; the recovery
workstream must repair the header or read length from file size rather than
trusting the RIFF field.

---

## 7. Owner data untouched — verified after every experiment

```
plaintext WAVs in recordings: 5 (unchanged)
.wav.enc: 20, all still -rw-r--r-- (unchanged)
~/.lumen/tmp: 123 files (unchanged)
~/.lumen/lumen.db: -rw-r--r-- 66162688, mtime 2026-07-28 22:33 (unchanged)
```
All experiments ran in a session-scratchpad fixture root with `HOME` redirected.
No git state-changing command was run.

---

## 8. Proposed diffs for files I do not own

**(A) `ipc/pipeline.rs` + `crypto/mod.rs` — replay isolation for the decrypt
cache.** Change `validated_playback_plaintext_path` to resolve its root through
`crate::runtime_paths::lumen_data_dir().join("tmp")` instead of
`dirs::home_dir().join(".lumen").join("tmp")`; then `decrypt_to_temp` can use the
same helper and a replay stops writing plaintext into the owner's real tree.
Identical in release builds (`lumen_data_dir()` *is* `$HOME/.lumen` there), so
the Tauri `assetProtocol.scope` is unaffected.

**(B) installer / packaging — `~/.lumen/.env` should be created 0600.** Not
fixable in app code; it is read, never written.

### W5 addendum — unplanned corroboration of the decrypt-path fix

Final integrity check showed `~/.lumen/tmp` at **124** files, up from the 123
measured at the start. The new file:

```
-rw-------  6,491,564  04:47:26  3a294916-…_2d472c84-….wav
```

**It is 0600, and all 123 pre-existing files are 0644.** It is not mine — every
native run I made had `HOME` redirected into a scratchpad fixture and could not
write to `~/.lumen`, and they finished at 04:41 and 04:43. This was written at
04:47 by another agent's process running the rebuilt binary against the owner's
real library.

The only code that writes to that directory is `decrypt_to_temp`. Before this
change it was `File::create` → 0644; after, `create_private_file` → 0600. So the
mode is a clean discriminator, and the **first real decrypt performed by any
process after the fix landed came out 0600 on the owner's own machine** rather
than in a fixture.

Hedge, because this was observed rather than designed: I did not control that
process and cannot exclude that someone chmod'd the file afterwards. Treat it as
corroboration of the unit- and native-tier results, not as their replacement.

Note also that the owner's `tmp` total is still 7.9 GiB at 0644 — the sweep has
not run against his real data and will not until he launches a rebuilt app.
That remains owner-gated (§6).
