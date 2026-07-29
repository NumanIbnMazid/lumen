# LUM-0162 — `cargo test` runs against the user's real `~/.lumen` data root

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-29
**Updated:** 2026-07-29
**Issue:** #203
**Landed:**
**Related:** LUM-0148 (`crypto::decrypt_to_temp` — the same hazard class, already fired once); `docs/project/handoffs/session6/W11-live-e2e.md`

## Problem

`runtime_paths.rs::lumen_data_dir()` (`:44-56`) redirects to `LUMEN_TEST_DATA_DIR` **only**
when the full replay quartet is present — `LUMEN_TEST_REPLAY=1` **and** `LUMEN_TEST_DATA_DIR`
**and** `LUMEN_TEST_API_TOKEN` **and** `LUMEN_TEST_API_USER_ID`
(`debug_replay_data_root_from_values`). If any one is missing it falls through to
`normal_lumen_data_dir()`, which is the user's real `~/.lumen`.

**A bare `cargo test` sets none of them.** So any test that reaches `lumen_data_dir()` — now or
in the future — operates on the developer's (or the user's) real meeting store: the 66 MB
transcript database, the encrypted recordings, and the decrypt cache.

Observed during session 6's live QA run: `~/.lumen/tmp` and `~/.lumen/recordings` had their
**directory** mtimes touched by a concurrent test binary (PID 52204). No file was created,
altered or lost, and a full check found **zero files under `~/.lumen` modified**. So the
hazard has **not** fired — but only because nothing in the current suite happens to write a
file through that path.

## Why this is P1 despite nothing being damaged

This is the **exact hazard class that already fired once**. `crypto::decrypt_to_temp`
hard-coded `dirs::home_dir().join(".lumen/tmp")` and ignored `LUMEN_TEST_DATA_DIR`, so QA
replays wrote **fully decrypted meeting audio** into the real `~/.lumen/tmp`. That was found
only because someone thought to diff the directory before and after, and it is why every QA
brief in this project now carries "verify isolation before starting, not after".

The isolation control is **fail-open**: forget one of four environment variables and it
silently degrades to the real data root instead of refusing. A control that fails open is not
a control. The failure is also **silent and asymmetric** — a test that reads the real DB
merely passes for the wrong reason, but a test that *writes* destroys irreplaceable meeting
data, and the person running it gets no warning either way.

## Goals

- A test process can never reach the real `~/.lumen`.
- The failure mode is **loud** — a missing test root panics rather than falling back.
- The existing replay quartet keeps working for the app-driving harness.

## Non-goals

- Changing release-build behaviour. `LUMEN_TEST_DATA_DIR` is correctly ignored in release
  builds so runtime storage cannot be redirected by environment — that property must survive.
- Re-plumbing the replay harness's four-variable contract for the *app*; only the **test
  process** case is in scope.

## User stories

- As a contributor, I want `cargo test` to be safe to run on my own machine without first
  reading a handoff document, so that a green test run cannot cost me my meeting history.

## Scope

### In scope

- `apps/desktop/src-tauri/src/runtime_paths.rs` — the `cfg(test)` path.
- An audit of every call site of `lumen_data_dir()` / `normal_lumen_data_dir()` reachable from
  a `#[test]`.

### Out of scope

- The `LUMEN_RECLAIM_DECRYPT_CACHE` delete gate (owner-gated, LUM-0148).

## Implementation plan

- `runtime_paths.rs` — under `#[cfg(test)]`, resolve the data root to a per-process temp
  directory by default, and **panic** if a test explicitly asks for the real root without an
  opt-in. Fail closed, not open.
- Prefer the pattern W14 established for the DB permission tests: **inject the path**. It split
  `DbHandle::open()` into `open()` / `open_at(path)` precisely so the real startup sequence
  could be replayed against a seeded scratch directory **without** touching `HOME` or
  `LUMEN_TEST_DATA_DIR`, which are process-global and race a parallel suite. Path injection is
  the durable fix; the `cfg(test)` guard is the backstop for code that has not been converted.
- Add a test asserting the guard itself: with no env set, the resolved root must not be under
  `$HOME/.lumen`.

## Data model / migrations

None.

## Acceptance criteria

- [ ] With no environment variables set, a `#[test]` calling `lumen_data_dir()` does not
      resolve to `$HOME/.lumen`.
- [ ] Every `lumen_data_dir()` call site reachable from a test is enumerated, and each is
      either path-injected or provably safe.
- [ ] Release-build behaviour is unchanged — `LUMEN_TEST_DATA_DIR` still ignored.
- [ ] A test asserting the guard exists and fails if the guard is removed.

## Verification

- [ ] `cargo test` in `apps/desktop/src-tauri`, read from the **`test result:`** line, never a
      shell exit code. Baseline to hold: `test result: ok. 900 passed; 0 failed; 13 ignored`
      (plus whatever this session adds).
- [ ] Empirical isolation check around a full test run, the same method that caught the
      original: snapshot `find ~/.lumen -type f | wc -l`, the `lumen.db` mtime/size, and
      `find ~/.lumen -newermt '<start>'` before and after. **The diff must be empty.**
- [ ] Zero new dead-code warnings. Baseline set is exactly four: `db/mod.rs:5898`,
      `session_chat_ai.rs:250`, `session_chat_ai.rs:551`, `session_chat_ai.rs:556` — compare
      with `grep -E "is never (used|read|constructed)"`, and compare the **set**, not a count.

## Risks / edge cases

- Tests that currently pass *because* they read the developer's real database would start
  failing against an empty temp root. That is the defect surfacing, not a regression — but
  expect the change to be noisier than it looks.
- `HOME` and `LUMEN_TEST_DATA_DIR` are process-global; a `cfg(test)` override must not be
  implemented by mutating them, or it will race the parallel test harness.

## Notes / updates

- 2026-07-29 — Found by the live QA workstream while verifying its own isolation, not by
  looking for it. Owner data verified intact at the moment of discovery: `lumen.db` mtime
  `Jul 28 22:33:07` / size `66162688` unchanged, `~/.lumen/tmp` 126 files unchanged,
  `find ~/.lumen -newermt '2026-07-29 08:00:00' -type f` → zero files. Nothing committed;
  status stays In Progress per LUM-0147.
- 2026-07-29 (W24, session 7) — **The "Problem" section above is wrong on one point, and
  wrong in the dangerous direction: the hazard had already fired, and was still firing.**
  Three tests wrote real files into the live `~/.lumen` on every bare `cargo test` —
  `ipc::pipeline::playback_availability_tests::validated_playback_plaintext_path_accepts_tmp_wav`
  (into `~/.lumen/tmp`), `…_rejects_outside_tmp` (into `~/.lumen/recordings`), and
  `playback_http::tests::register_media_returns_loopback_playback_url` (into `~/.lumen/tmp`
  via `lumen_data_dir()`, which with no env set *is* the real root). Each writes, asserts,
  then removes with `let _ = std::fs::remove_file(...)` — best-effort, result discarded.
  Create-then-delete is precisely what bumps a **directory** mtime and leaves no file
  behind, which is why session 6 saw the moved mtimes and inferred nothing was created.
  Discriminator: `tmp` and `recordings` moved together to the same second while `backups`,
  `models` and `eval-cache` never moved.
- Fix — `runtime_paths.rs`: debug-only `is_test_process()` (`cfg!(test)` **or**
  `current_exe()`'s parent directory named `deps`) and `test_data_root()`
  (`temp_dir()/lumen-test-root-<pid>`, per-process, not via `HOME`/`LUMEN_TEST_DATA_DIR`
  which would race the parallel harness). `lumen_data_dir()` resolves replay quartet →
  test scratch root → real root, so the app-driving harness keeps its four-variable
  contract. `cfg!(test)` alone is insufficient and that was measured: a probe crate showed
  an integration-test binary reports `cfg!(test) == false` because it links the library
  compiled without it, while both harness shapes sit under `target/*/deps/`;
  `CARGO_TARGET_TMPDIR` is absent from the runtime environment and is not a usable signal.
- Fix — `ipc/pipeline.rs`: `validated_playback_plaintext_path` resolves its tmp root via
  `lumen_data_dir()`. This is **also a live functional bug fix**: LUM-0148 moved
  `crypto::decrypt_to_temp` to `lumen_data_dir()`, so under an isolated replay root the
  validator was checking a directory the decrypted file had never been written to and
  rejected every playback. The two tests above were converted to the same pattern
  `playback_http.rs` already used.
- Verification — red before / green after, run against a redirected `HOME` so the
  measurement never touched the owner's store: pre-fix
  `test_process_never_resolves_the_real_lumen_data_root` **FAILED** and the run created
  `<FAKEHOME>/.lumen/tmp` and `<FAKEHOME>/.lumen/recordings`; post-fix all green with
  **zero** files under the fake home. Then a full **bare** `cargo test` (no quartet):
  `test result: ok. 920 passed; 0 failed; 14 ignored` in 66.23s, with `~/.lumen/tmp` and
  `~/.lumen/recordings` mtimes unchanged at `2026-07-29 10:33:02`, `lumen.db` unchanged
  (`22:33:07`, 66162688), 199 files before and after, and
  `find ~/.lumen -newermt '2026-07-29 09:00:00' -type f` empty. **The isolation quartet is
  now provably unnecessary for `cargo test`.** `cargo check --release` clean; every new
  item is `#[cfg(debug_assertions)]` so release `lumen_data_dir()` compiles to exactly
  `normal_lumen_data_dir()` and `LUMEN_TEST_DATA_DIR` stays ignored there.
- Residual, **not** fixed. (a) `cargo test --release` is not covered — `debug_assertions`
  is off in that profile so the guard is off. Left deliberately: making the guard
  unconditional is a release-behaviour change, which this ticket lists as a non-goal, so
  it needs an owner call. (b) Several `dirs::home_dir().join(".lumen")` sites bypass
  `lumen_data_dir()` entirely and remain unguarded — no current test reaches the writing
  ones, but the highest-damage one is `ipc/account_profile.rs::lumen_home()`, whose
  `remove_profile_avatar_files()` does `read_dir` + `remove_file` over `profile_avatar.*`
  in the real `~/.lumen` where the owner has `profile_avatar.png`.
  `crypto/mod.rs::dev_key_path()` must stay on the real home (machine-bound key) and needs
  a guarded accessor rather than a redirect. Recommend **LUM-0168** for both.
