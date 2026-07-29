# W24 — LUM-0162 / 0165 / 0166 / 0164 (session 7)

Staff-engineer workstream. HEAD at start of work: `46ae469` (owner committed the
six-session backlog at 10:20 while this ran). Branch `feat/lum-0119-speaker-harness`.
No git state-changing command was run. Every ticket stays **In Progress**.

---

## 1. LUM-0162 (P1) — `cargo test` reached the owner's real `~/.lumen` — **FIXED**

**Evidence tier: native execution + measured filesystem effect, before and after.**
Not unit-test-green. The red/green pair below was produced by running the real test
binary against a redirected `HOME`, and the isolation result by a full bare
`cargo test` with before/after `stat` on the owner's own store.

### The ticket's central factual claim was wrong, and in the dangerous direction

LUM-0162 says the hazard "has **not** fired — but only because nothing in the current
suite happens to write a file through that path", and that during session 6 "**No file
was created**, altered or lost".

**Three tests were writing real files into the owner's live `~/.lumen` on every bare
`cargo test`**, and had been for as long as they have existed:

| Test | Wrote into |
|---|---|
| `ipc::pipeline::playback_availability_tests::validated_playback_plaintext_path_accepts_tmp_wav` | real `~/.lumen/tmp` |
| `ipc::pipeline::playback_availability_tests::validated_playback_plaintext_path_rejects_outside_tmp` | real `~/.lumen/recordings` |
| `playback_http::tests::register_media_returns_loopback_playback_url` | real `~/.lumen/tmp` (via `lumen_data_dir()`, which with no env set *is* the real root) |

Each creates a uniquely-named file, asserts, then removes it with
`let _ = std::fs::remove_file(...)` — **best-effort, result discarded**. That is why
session 6 saw only the *directory* mtimes move and concluded nothing was created.
Create-then-delete is exactly the operation that bumps a directory mtime and leaves no
file behind. The observation was correct; the inference from it was not.

Why this is worse than pollution: a panic between write and remove orphans the file,
and one of the three orphans it in `~/.lumen/recordings`, the directory that holds the
encrypted meetings and that `recording_cleanup.rs:64` and the trash purge walk.

Corroborating discriminator measured live during this session — `tmp` and `recordings`
carried **identical** mtimes (`10:30:06`, then `10:33:02` after a sibling's run) while
`backups`, `models` and `eval-cache` did not move at all. Only the two directories
those two tests write to moved, together, to the second. That is a mechanism, not an
aggregate.

### Root cause

`runtime_paths.rs::lumen_data_dir()` redirected to `LUMEN_TEST_DATA_DIR` only when the
full replay quartet was present, and otherwise **fell through** to
`normal_lumen_data_dir()` = the real `~/.lumen`. Fail-open.

### Fix

`apps/desktop/src-tauri/src/runtime_paths.rs`

- `is_test_process()` (debug-only, memoised in a `OnceLock`): `cfg!(test)` **or**
  `current_exe()`'s parent directory is named `deps`.
- `test_data_root()` (debug-only): `std::env::temp_dir()/lumen-test-root-<pid>`,
  created once. Per-**process**, and deliberately *not* implemented by rewriting `HOME`
  or `LUMEN_TEST_DATA_DIR` — those are process-global and would race libtest's parallel
  threads (the ticket's own risk note).
- `lumen_data_dir()` order: replay quartet → test scratch root → real root. The quartet
  is checked **first**, so the app-driving replay harness's four-variable contract is
  untouched.

**Why `cfg!(test)` alone is not the mechanism** — measured, not assumed. I built a
throwaway crate with both a unit test and an integration test:

```
UNIT:  exe=…/target/debug/deps/exeprobe-47093ece9e74546a  cfg_test=true   CARGO_TARGET_TMPDIR=None
INTEG: exe=…/target/debug/deps/integ-04c36061b1d57bec     cfg_test=false  CARGO_TARGET_TMPDIR=None
```

An integration test links the library compiled **without** `cfg(test)`, so the constant
reads `false` there. `CARGO_TARGET_TMPDIR` is not in the runtime environment at all and
is useless as a signal. The one property both shapes share is the `deps/` parent, which
`cargo run`, `cargo tauri dev` and an installed bundle never have. The crate has no
`src/lib.rs` today so no integration target exists yet — the check is there so the
*next* one is covered, which is the ticket's stated point.

`apps/desktop/src-tauri/src/ipc/pipeline.rs`

- `validated_playback_plaintext_path` now resolves its tmp root via `lumen_data_dir()`
  instead of `dirs::home_dir().join(".lumen").join("tmp")`. **This is also a live
  functional bug fix, not just hygiene:** `crypto::decrypt_to_temp` was moved to
  `lumen_data_dir()` by LUM-0148, so under an isolated replay root the validator was
  checking a directory the decrypted file had never been written to and **rejected
  every playback**. The two halves disagreed about where the data root is — which is
  precisely how LUM-0148 leaked plaintext audio in the first place.
- The two tests above now use `lumen_data_dir()`, matching the pattern
  `playback_http.rs` already established.

### Proof — red before, green after

Reverted both halves by file copy (no git), rebuilt, ran against a redirected `HOME`:

```
PRE-FIX   runtime_paths::tests::test_process_never_resolves_the_real_lumen_data_root ... FAILED
          "test process resolved the real data root: <FAKEHOME>/.lumen is under <FAKEHOME>/.lumen"
          entries created under <FAKEHOME>:  .lumen/  .lumen/tmp/  .lumen/recordings/
POST-FIX  same three tests ... ok
          entries created under <FAKEHOME>:  (none)   file count: 0
```

The pre-fix run reproduces the owner's observed signature exactly: `tmp` and
`recordings` come into existence, and no file survives.

### Isolation result on the owner's real store

Full **bare** `cargo test` — no quartet, no `LUMEN_TEST_*` set at all:

```
BEFORE  ~/.lumen/tmp         2026-07-29 10:33:02   126 files
        ~/.lumen/recordings  2026-07-29 10:33:02
        ~/.lumen/lumen.db    2026-07-28 22:33:07   66162688   (199 files total)
RUN     test result: ok. 920 passed; 0 failed; 14 ignored; 0 measured; finished in 66.23s
AFTER   ~/.lumen/tmp         2026-07-29 10:33:02   126 files      ← unchanged
        ~/.lumen/recordings  2026-07-29 10:33:02                  ← unchanged
        ~/.lumen/lumen.db    2026-07-28 22:33:07   66162688   (199 files total)
find ~/.lumen -newermt '2026-07-29 09:00:00' -type f  →  empty
```

The `10:33:02` timestamps are a **sibling agent's** `cargo test` firing the hazard live
minutes earlier. My run moved nothing.

**The isolation quartet is now unnecessary for `cargo test`** — that is proven above,
not asserted: a bare run is green and leaves the store mtime-identical.

### Release-build behaviour: unchanged, by construction

Every new item is `#[cfg(debug_assertions)]`. In release `lumen_data_dir()` compiles to
exactly `normal_lumen_data_dir()`, as before. `LUMEN_TEST_DATA_DIR` stays ignored in
release — the explicit non-goal is preserved. (`cargo check --release` run separately.)

### What I could NOT measure / residual exposure — read this

1. **`cargo test --release` is NOT covered.** `debug_assertions` is off in the release
   profile, so the guard is off and a release-profile test would resolve the real
   `~/.lumen` again. I left it that way on purpose: the ticket's non-goal is "Changing
   release-build behaviour", and adding a panic to the shipped app is a behaviour
   change I should not make unilaterally. **Severity: medium, unfixed.** The fix, if
   the owner wants it, is to make the test-process guard unconditional (it is *not*
   env-controlled, so it does not weaken the property the non-goal protects) and panic
   rather than redirect in release. Needs an owner call.
2. **Hard-coded `dirs::home_dir().join(".lumen")` sites that bypass `lumen_data_dir()`
   entirely and are therefore still unguarded.** No current test reaches the writing
   ones — I checked every caller — but nothing stops the next one:
   - `crypto/mod.rs:116 dev_key_path()` → `~/.lumen/dev.key`, reached from
     `load_or_create_key()`, which **creates** the key if absent. Deliberately wants the
     real home (machine-bound key; the replay harness decrypts real recordings with it),
     so it must **not** be routed through `lumen_data_dir()`.
   - `ipc/account_profile.rs:5 lumen_home()` — **the highest-damage one left.**
     `remove_profile_avatar_files()` does `read_dir` + `remove_file` on everything
     matching `profile_avatar.*` in the real `~/.lumen`. The owner has
     `profile_avatar.png` (246163 bytes, Jun 27). No test calls it today. A test that
     did would silently delete it.
   - `crypto/voiceprint_key.rs:95`, `speaker_engine/{embedder,vad,segmentation}.rs`
     (model paths, read-only), `ipc/settings.rs:992,997`, `main.rs:152` (`.env`, read).
   I did not convert these: `account_profile.rs` is a safe conversion and I would do it,
   but it is outside the ticket's stated scope and outside my file ownership boundary
   for this session. **Recommend LUM-0168** to route `account_profile.rs::lumen_home()`
   through `lumen_data_dir()` and add a guarded `real_lumen_home_dir()` (panics in a
   debug test process) for the three sites that genuinely need the real home.
3. I did **not** exercise the app-driving replay harness end to end. The quartet path is
   unchanged code and is checked first, so it cannot have regressed, but I did not run
   a live replay to confirm.

---

## 2. LUM-0165 (P2) — ring drain O(n) — **IMPLEMENTED, but the ticket's magnitude claim is REFUTED**

**Evidence tier: microbenchmark of the real type (native execution). NOT a native replay —
stated explicitly because that is the ticket's own Verification item and I did not do it.**

`AudioRingBuffer::samples` is now `VecDeque<i16>`. No producer-side cap was added, per the
brief. `push` → `extend`, `drain_all` → one `Vec::from`, drain/`skip_to_live` unchanged at
call sites.

### The refutation comes first, because it changes what this ticket is worth

The ticket's "7.2 M samples → 14.4 MB per frame → ~144 MB of memmove per wake" is arithmetic
on the **149.92 s peak backlog measured *before* the ring bound landed.** The bound has since
shipped. With the default `max_ring_seconds = 2.0`: cap = 4 s, ceiling = 10 s;
`should_shed_uplink` sheds above the ceiling regardless of drain rate, and the per-wake loop
re-checks `ring.len() > ceiling_samples` *mid*-drain. A 7.2 M-sample (450 s) ring is
unreachable. `soniox.rs::ring_is_bounded_even_though_skip_to_live_defaults_off` says so in its
own comment: pre-fix "this capped nothing at all — it was a log threshold inside a disabled
branch".

This is the failure mode the project keeps hitting — a mechanism inferred from a number that a
config change had already invalidated.

### Measured, on the real type (debug; one wake = 10 frames x 1600 samples = 100 ms @ 16 kHz)

| ring depth | wake `Vec` | wake `VecDeque` | full drain `Vec` | full drain `VecDeque` |
|---|---|---|---|---|
| 160 k (10 s — the shipped **ceiling**) | 0.527 ms | 0.305 ms | 1.5 ms | 1.1 ms |
| 1.6 M (100 s) | 0.873 ms | 0.163 ms | 38.4 ms | 12.0 ms |
| 14.4 M (900 s) | 5.255 ms | 0.120 ms | 1873.8 ms | 105.3 ms |

At the deepest depth production can reach, the old form cost **0.53 ms per wake against a 1 s
wake budget — 0.05%.** A ~1/5-realtime stall needs ~800 ms lost per 1 s wake. **The title
claim "amplifies runtime starvation" is not supported.** The reproduced sufficient cause
remains head-of-line blocking on the shared current-thread runtime (RUNTIME vs SOCKET, 74x
separation); this change does not touch it.

### What it does buy — real, and worth landing

Per-wake cost stopped growing with depth (0.53/0.87/5.26 → 0.31/0.16/0.12 ms) and the
quadratic full drain fell **17.8x** at 900 s. That is a **measurement-capability** win: the
soniox head-of-line harness records in its own comment that it had to cut a 300 s preload to
30 s because "a 300 s preload (14.4 M samples) made each wake move ~288 MB in a debug build
and the arm never finished". Deep-ring arms are now feasible. Useful to whoever picks up
LUM-0161/0163.

### Could not / did not measure

- **No `current_thread` native-replay arm.** The ticket asks for one and warns that every
  existing `soniox.rs` uplink harness is `multi_thread` while production is `current_thread`
  (`soniox.rs:158`). Confirmed: 1 `multi_thread` vs 2 `current_thread` occurrences in that
  file today. I did not add an arm — given the refutation above, that budget belongs to the
  head-of-line tickets, not to re-validating a 0.2 ms saving.
- **`push` regression not ruled out.** `VecDeque` push measured 1.03 µs per 160-sample tick
  (debug, 100 k pushes including realloc growth) ≈ 0.01% of a 10 ms tick. I did not measure
  the pre-change cost, so this is "small in absolute terms", not "no regression".

Gate after: `test result: ok. 920 passed; 0 failed; 14 ignored`; `~/.lumen` untouched;
dead-code set unchanged.
## 3. LUM-0166 — **half DONE in HEAD, half STILL BROKEN (high severity, reported not fixed)**

**Evidence tier: direct inspection of the landed code walked against the owner's real
files, plus a wire trace across both repos. No live LLM call was made.**

### Half 1 — local DB permissions: **complete in HEAD. Nothing left to write.**

Measured the owner's real exposure read-only: **10 files, 127 624 344 bytes = 121.71 MiB,
all 0644** — across **2** directories, not the 3 the record carried (`~/.lumen` and
`~/.lumen/backups/local-20260520T180145Z/`). I walked all ten against
`is_local_db_artifact` / `restrict_local_db_permissions` / `restrict_db_artifacts_in_dir`
(`db/mod.rs:777-885`): **all ten match.** The `backups/<stamp>/` set is reached by the
explicit one-level descent at `:825-840` with `skip_name = None`, and `is_local_db_artifact`
returns true on `name == base` — which is exactly what the old sibling-only, `.bak`-filtered,
non-recursive scan could not do. It runs from `open_at` (`:1924`), i.e. every
`DbHandle::open`. The residual the brief expected here **does not exist**; W14 already
covered it.

**Owner-gated, NOT run:** those ten files are still 0644 *right now*, because the repair only
executes on the next app start with a build containing it. Reported, deliberately not
executed.

### Half 2 — `finish_reason`: fixed for **chat**, still dropped for **recap**

The record says "the `finish_reason` last hop was fixed in `cloud/api_client.rs`". It was
fixed for the chat path only. Full wire trace, both repos:

| hop | carries the stop reason? |
|---|---|
| provider → gateway, `apps/api/src/providers/llm.ts:167-175` | yes |
| gateway → desktop, `apps/api/src/app.ts:2812-2820` (`proxyAi`) | yes — and `app.post('/recap', …)` at `:1101` uses the **same** `proxyAi`, so `/recap` already returns it |
| wire parse, `cloud/api_client.rs:580-588` | yes, into `ProxyCompletion.finish_reason` |
| `proxy_chat` / `proxy_chat_cross` (`:679`, `:685`) | yes |
| **`proxy_recap` (`:675-677`)** | **NO — discarded** |

```rust
pub fn proxy_recap(meeting_id: &str, messages: &[(&str, &str)]) -> Result<String, String> {
    proxy_llm("recap", meeting_id, messages).map(|completion| completion.content)
}
```

The value is present, parsed, and one `.map` from the caller — and thrown away.
`session_chat_ai.rs:1151` uses `finish_reason == Some("length")` to withhold or annotate a
truncated assistant reply. **The recap path has no equivalent, because the value never
arrives.** A recap cut off at the token ceiling is returned and rendered as if complete.

**Reported, not fixed, and that is deliberate.** The fix changes `proxy_recap`'s return type,
which forces edits in `assemblyai_gateway_recap.rs` (`finish_chat` at `:465`, `:506-511`) —
W20/W21's file this session. Adding a parallel `proxy_recap_with_finish` instead would be a
function nothing calls, i.e. a new dead-code warning, which is the exact failure shape this
project rejects. Exact recommended diff:

```rust
// api_client.rs — return the whole completion, as proxy_chat already does.
pub fn proxy_recap(meeting_id: &str, messages: &[(&str, &str)]) -> Result<ProxyCompletion, String> {
    proxy_llm("recap", meeting_id, messages)
}
```

then in `assemblyai_gateway_recap.rs::finish_chat`, treat `Some("length")` the way
`guard_assistant_reply_with_stop` does. **W21's LUM-0167 is the natural home for the
consumer half — please pick this up there.**

## 4. LUM-0164 — **NOT STARTED. Reporting that plainly rather than half-doing it.**

Deliberate call, not an oversight. Reasons, in order:

1. The primary surfaces (`SessionRecapTab.tsx` — which holds the `aria-live` regions at
   `:942`, `:1437`, `:1512` — and the capture-failure classification in
   `post_meeting/capture_failure.rs`) are **owned and actively edited by W20/W21 this
   session**. Cosmetic edits there would collide.
2. The two LUM-0152 regressions in scope — a vendor *connection* failure misclassified as
   `no_speech_detected`, and the capture-failure banner not clearing after a successful
   recovery — were found in session 6's **live run**. Both are state-transition defects.
   I could guess at them from `captureFailure.ts:72` and `useMeetingRecoveryStatus.ts`,
   but a guess is exactly the evidence tier this project has had to retract twelve times.
   Characterising them honestly needs a live run I did not perform.
3. The ticket is explicitly lowest priority and gated on the first three being done.

**What would settle it:** a live capture with the vendor socket refused at connect (to see
which code is emitted), and a capture that fails then recovers (to see whether the banner
clears). Both are one QA session. Whoever picks it up should start from
`apps/desktop/src/lib/captureFailure.ts` and `hooks/useMeetingRecoveryStatus.ts`.

---

## Final gate results (this workstream)

| gate | result |
|---|---|
| Rust `cargo test` (**bare** — no isolation quartet, unnecessary after LUM-0162) | `test result: ok. 920 passed; 0 failed; 14 ignored` |
| `cargo fmt --check` | clean **for my files**; `post_meeting.rs:1216` still fails — W20/W21-owned, untouched |
| `cargo check --release` | clean |
| `npx vitest run` | `Test Files 209 passed | 1 skipped (210)` / `Tests 1721 passed | 1 skipped (1722)` |
| `pnpm typecheck` | `14 successful, 14 total` |
| `node scripts/check-ticket-status.mjs` | `OK — 165 tickets checked, no new unbacked status claims`; 101 known violations baselined |
| dead-code set | exactly 2 (`Session`, `complete_chat_raw`) — a **subset** of the baseline four; none added |
| owner data | `~/.lumen` file count 199 → 199, `lumen.db` `22:33:07`/66162688 unchanged, `tmp`+`recordings` mtimes unchanged, `find ~/.lumen -newermt '2026-07-29 09:00:00' -type f` empty |

---

## Cross-agent notes

- **`apps/desktop/src-tauri/src/post_meeting.rs:1216` fails `cargo fmt --check`** in the
  current working tree. That file is W20/W21-owned and is being edited right now, so I
  did not touch it. Whoever owns it must run `rustfmt` on it before the fmt gate can
  pass.
- **Dead-code set has SHRUNK from four to two**, compared as a set:
  `variant Session is never constructed`, `function complete_chat_raw is never used`
  (both `session_chat_ai.rs`). `db/mod.rs::flush_live_transcript_buffer` and
  `session_chat_ai.rs::build_system_prompt` no longer warn — resolved by the owner's
  commits or by sibling work in flight, not by me. **No new warning was added.**
- Rust test count moved 916→920 passed, 13→14 ignored. Three of the four new passes are
  mine (`runtime_paths::tests`); the remaining +1 pass and +1 ignore came from sibling
  edits landing in the tree during my run.
- `LUM-0167` is taken (W21). Next free id is **LUM-0168**.
