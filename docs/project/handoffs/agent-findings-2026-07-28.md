# Agent findings — 2026-07-28 real-meeting defect round

Durable record of specialist agent output. Written because subagent return values
are lost when a session ends. **Append, never overwrite.** Raw transcripts (JSONL,
very large — mine selectively, never cat whole) live under the session's `tasks/`
directory: `/private/tmp/claude-501/-Users-numanibnmazid-Workspace-Personal-Projects-lumen/<session-id>/tasks/*.output`.

---

## Defect A specialist — dead recordings (COMPLETE, evidence tier 1: real user data)

**Decisive artifact.** Decompressed `transcript_document.content` (gzip, `doc_schema=3`)
for session 05c73275:
```json
{"sent_audio_ms": 7200, "provider_final_audio_ms": 2160,
 "provider_total_audio_ms": 3240, "completion_state": "incomplete",
 "degradation_signals": ["soniox_finalize_timeout"]}
```
Meeting ran 37,906 ms. Soniox acknowledged **3,240 ms = 8.5%**.

**Discard hypothesis REFUTED.** `flush_and_finalize` (`soniox.rs:501-522`) drains
`try_drain_chunk` to exhaustion, then `ring.drain_all()`, then sends finalize —
nothing dropped. Over-cap backlog with `skip_to_live` off is only LOGGED
(`soniox.rs:463-468`), then every queued frame is sent (`:470-479`). The ONLY shed
path is `soniox.rs:449-461`, which honestly calls `record_dropped_audio(...,
"soniox_dropped_audio")` (`live_transcript_buffer.rs:286-297`). In real evidence
`dropped_audio_ms` is absent/zero. **Nothing was discarded — the audio never left
the machine.** `sent_audio_ms` is the local turn-tap position
(`live_transcript_buffer.rs:341`); it reached 7.2 s across ~33 s of streaming.
Corroborated by log 20:01:21: `arrival lag 4.8s (tap 6500ms vs vendor final 1680ms)`.
Uplink ran at ~1/5 real time. `completion_barrier` absent — terminal `<fin>` never
acked; `FINAL_DRAIN_MS = 15_000` (`soniox.rs:68`) expired first, matching `ended_at`
landing exactly 15 s after stop.

**Structural aggravator:** the 15 s deadline is armed at stop (`soniox.rs:610-611`)
and runs CONCURRENTLY with `flush_and_finalize` (`:388-408` — send and recv are
selected over, not sequenced). Same 15 s must cover uploading the whole backlog AND
vendor transcription AND finals returning. With the 35 s backlog on session 3 at
20:03:36 that is arithmetically impossible. Deadline must scale with backlog.

**Recovery path exists and is unreachable.** `post_meeting.rs:439-441` errors;
`pipeline.rs:1650-1659` emits `summary-error`. Batch machinery exists at
`post_meeting.rs:405-430` (decrypt to tmp WAV, batch STT, transcript_lines), gated 3x:
1. Auto-batch OFF — `automatic_post_meeting_batch_enabled` (`post_meeting.rs:155-161`)
   reads `post_meeting_batch_enabled` = **false** in the owner's signed entitlement
   cache; feeds `should_run_batch_stt` (`:315-318`) → `need_stt` false → `:321` takes
   the empty live transcript → `:439` errors.
2. No manual trigger — `batch_block_reason` has exactly ONE call site
   (`post_meeting.rs:349`), inside the automatic flow. No IPC command registered in
   `main.rs` matching retranscribe/reprocess/recover.
3. Plan gate PASSABLE — `quota.rs:127-129`: `reprocess=false` skips the
   `batchReprocess` check entirely. Owner has `batchReprocess: false` but a first-time
   recovery batch on a zero-live-transcript session does not need it.

**Audio on disk NOW**, `recording.deleted_at` NULL on all (only the *meeting* was
soft-deleted, so `recording_cleanup::purge_expired_trash` has not touched them):
05c73275 = 3.5 MB, 10b75402 = 4.1 MB, 17ed5fae = 308 KB.

**Per-session truth (refutes the "five dead sessions" aggregate):**
| meeting | status | duration_ms | encrypted_path | segments |
|---|---|---|---|---|
| 05c73275 | done | 37,906 | set | **1** (+1 doc) |
| 10b75402 | done | 44,103 | set | 0 |
| 42e7f1ae | interrupted | 0 | NULL | 0 |
| 548df061 | recording | NULL | NULL | 0 |
| 17ed5fae | done | 3,106 | set | 0 |

**Silent kickoff refusal (the retry trap).** `ipc/transcription.rs:125-127` —
`try_begin_kickoff()` returns false when `active_backend().is_some()`, and the
function returns with no log, no event, no error, no server call. Soniox holds its
socket `FINAL_DRAIN_MS = 15_000` after stop. Session 1 stopped ~20:01:31; session 2
started **20:01:36**, inside that window, got nothing — which is why 10b75402 has zero
log lines of its own. **Latch is global, not keyed by meeting.** The user's natural
remedy (discard, record again) lands inside the window and guarantees the retry fails.

**"Vendor: Unknown"** — `VendorIndicator.tsx:12-15`, `if (!id) return 'Unknown'`, fed
by `active_backend()` (`transcription/mod.rs:315`). Means *no vendor session exists*,
never *unidentified vendor*.

**Stuck rows.** `db/mod.rs:4539` selects `WHERE status='recording' AND deleted_at IS
NULL`; 548df061 was soft-deleted while still `recording`, so every startup skips it —
permanently stuck. 17ed5fae's recording row is stuck at `recording` because the repair
at `db/mod.rs:4564-4571` only runs for meetings the 4539 query selected, and its
meeting reached `done`. `insert_recording` (`db/mod.rs:5381`) never writes `user_id`;
backfilled one-shot at sign-in (`db/mod.rs:2269`, `main.rs:322`), so sessions created
after the last stamp are NULL forever.

**Proposed diffs (NOT applied):** see fix mandate items 1, 5, 8 in the master handoff.
Additionally `soniox.rs:463-468` — escalate to error and mark the stream degraded once
the tap falls behind wall clock by more than N seconds; that is the earliest
observable moment a session is silently failing, ~30 s before the user finds out.

**Not determined:** why the tap stalled to ~1/5 real time (candidates: send loop
erroring into `StreamExit::Reconnect` `soniox.rs:405`; ONNX embedder CPU contention;
WS backpressure). `sent_audio_ms` is a tap proxy and cannot distinguish "not read from
ring" from "read but not transmitted" — needs a byte counter at socket write. Also
unknown whether `flush_and_finalize` ran at all on 05c73275; one log line reporting
`ring.len()` at its entry would settle it permanently.

---

## Adversarial verifier — A/B linkage (COMPLETE)

**"A and B are one incident" PARTIALLY REFUTED.** 10 `concurrency_limit` lines total
across both logs; TWO in the incident window — `lumen_2026-07-28_20-04-42.log:36716`
at 20:04:16, and `lumen.log:38` at 20:04:43 (missed initially: log rotated 20:04:42).
**Sessions 1-3 show ZERO `concurrency_limit`** between 20:00:53 and 20:04:15.

**The refusal is captions-only, not fatal to recording.** Raised from spawned thread
`lumen-live-stt-kickoff`, only emits an event (`ipc/transcription.rs:136`, handler
`:26-43`). Load-bearing empirical proof: **17ed5fae got the identical
`concurrency_limit` at 20:04:43 and still saved audio** (`encrypted_path` set,
duration 3,106 ms, status `done`). Same error, different outcome.

42e7f1ae was **SIGKILLed** at 20:04:08 (no `.ips` crash report exists) — no stop path
ever executed, nothing to race, no drain line. NULL `encrypted_path` + stuck
`recording` is the generic crash artefact, not a concurrency fingerprint.

**Leaked-slot story SURVIVES.** `STALE_LIVE_SESSION_TTL_MS = 120_000`
(`apps/api/src/db/port.ts:12`); desktop heartbeats every 30 s
(`ipc/transcription.rs:83`). Previous session's last heartbeat ≤20:04:08; mint at
20:04:16 → slot was ≤8 s stale against a 120 s TTL, nowhere near reaped.
`sessionId` IS the meeting id (`ipc/transcription.rs:167`, `mint_session_token(&meeting_id)`),
and 548df061 was a fresh UUID, so the fix's idempotent-re-mint branch never applies.
`tryOpenSession` (`apps/api/src/db/postgres.ts:1116-1170`) reaps only beyond the same
120 s TTL, so an 8 s-old slot survives, is counted, returns false → identical 429.
**Best corroboration:** 20:08:35 session ran 2,215 s successfully = 267 s after the
leaked slot's last heartbeat, past the TTL. Timing matches quantitatively.

**"Local dev API served the uncommitted fix" REFUTED — circular.** Old
(`main:apps/api/src/app.ts:629`) and new (working tree `:757`) both return
`{"error":"blocked","reason":"concurrency_limit"}` with 429 — byte-identical, and the
ticket itself says so at lines 125-127. Desktop only parses that JSON
(`cloud/quota.rs:13-22`). The log line cannot discriminate. Also `api_base_url()`
(`cloud/api_client.rs:46-63`) tries `option_env!("LUMEN_API_URL")` — COMPILE-time —
first; the running binary (`target/debug/lumen`, mtime Jul 28 18:45) contains zero
occurrences of the full literal `http://127.0.0.1:8787`, so `.env` was never baked in.
And the dev server PID 7092 (`tsx watch src/server.ts`) has **no TCP socket at all**;
`curl http://127.0.0.1:8787/health` → exit 7, connection refused.
**What would settle it:** control-plane `live_session` rows — the new code runs
`tryOpenSession`'s reap UPDATE, the old code never calls it. That side effect is the
only genuine behavioural fingerprint; the HTTP response is not.

**"Marked In Review on code never committed" SURVIVES, exhaustively.**
`git log --all --reflog -i --grep='0138'` → zero.
`git log --all -S "decision.reason !== 'concurrency_limit'" -- apps/api/src/app.ts` →
zero (pickaxe hits ANY commit adding or removing the string, so **"landed then
reverted" is excluded**). 4 worktrees, 3 stashes (dated Jul 12/14/20), 25 dangling
commits (newest `fe433248` 2026-07-26 00:24:53, predating the app.ts mtime
2026-07-26 17:00:09). `git show main:apps/api/src/app.ts:629` still reads the old
ternary. `docs/project/status-board.md:269` says "In Review 2026-07-26" with
"api 115/115, JS/TS 1,528, typecheck 14/14, lint 13/13" — none of it verified.
**Residual:** only local refs searched; a commit on an un-fetched remote branch would
not appear. `concurrencyLimit == 1` was NOT measured — all TTL arithmetic depends on it.

---

## Adversarial verifier — privacy findings (COMPLETE)

**Measured against real user data**, which the original audit did not do:
`~/.lumen/lumen.db` holds 334 meetings, 1754 speaker rows, 23 voice profiles — and
**`voice_profile_identifier` has 0 rows**, `sync_state` 0 rows,
`voiceprint_sync_consent` 0 rows.

**"Every session ships identifiers" REFUTED.** `speechmatics.rs:523` —
`if !known_speakers.is_empty()`; the `speakers` array is conditional. Mechanism the
audit missed: `audio/mod.rs:620` `resolve_speaker_identity_source(...).unwrap_or(true)`
makes local-first the COMPILED default, driving `speechmatics.rs:1087`
(`if buf.local_first() { return; }`) which early-returns before any harvest. The other
harvest path `persist_speakers_result_db` (`:1352`) only runs when `live_buffer` is
`None` — never during live recording. Self-extinguishing loop: identifiers never
harvested → enrollment always empty → `speakers` never sent. Confirmed by the 0 rows.
Neither `LUMEN_SPEAKER_IDENTITY_SOURCE` nor `~/.lumen/cloud_platform_cache.json`
overrides it. **Severity HIGH → LOW-as-shipped / HIGH-if-rearmed** — it is a runtime
default, not a consent gate; `speaker_identity_source: "vendor"` (documented at
`audio/mod.rs:247-248` as the "instant rollback") re-arms the whole chain.

**Soniox/dormant-vendor hypothesis WRONG.** `transcription/mod.rs:1` documents
Speechmatics as default; `live-provisioning.ts:145` makes it the server-side default;
owner's `config.json` has `liveTranscriptionBackend = speechmatics`, all BYO keys null.

**Consent-in-disguise defence FAILS.** `db/mod.rs:6987-7006` defines
`voice_profile_has_user_confirmation` as `match_source = 'manual' OR name IS NOT NULL`
— the account OWNER typed a name. That is the owner labelling a third party, not the
data subject consenting. Worse: the sort at `:989-1000` puts confirmed profiles FIRST
and `:1011` drops their threshold from 3 stored prints to 1. **Naming a colleague
makes their voiceprint MORE likely to ship.** Getter SQL `db/mod.rs:7235-7242` filters
only on `vp.user_id` scope — the owner's whole library, third parties included.

**Plaintext identifier push CONFIRMED structurally, empty in practice.**
`turso.rs:986-993` and `:1005-1034` bind `row.identifier.clone()` directly — no
transform, no envelope, no allowlist. **The asymmetry is the real finding:**
`push_tick.rs:1255` calls `voice_profile_row_for_cloud_push(&profile_id, egress.as_deref())`
scoped by the LUM-0078 choke point at `:1237-1249`; the sibling call for identifiers
takes **no egress-scope argument at all**. This is a **coverage gap, NOT a bypass** —
LUM-0079 consent covers the acoustic-embedding ciphertext, a different column. Get
that right before it drives a fix. **Severity HIGH → MEDIUM.**
Note: `LUM_VOICEPRINT_SYNC` does not exist anywhere in the repo — do not build an
argument on it. Sync is NOT off: `cloudSyncPaused = False`, and `sync_pull_cursor`
holds real watermarks for `voice_profile_identifier` under **two distinct user ids**.

**Sign-in privacy claim SURVIVES as a real problem.** String at `SignInPage.tsx:34`,
rendered unconditionally at `:342`, no flag. Speechmatics ToS §10.3 (primary source,
https://www.speechmatics.com/legal/terms-of-service) grants a non-exclusive,
worldwide, **perpetual, irrevocable** licence to use Transcripts for machine learning.
§10.5's "we do not claim ownership" is about ownership and does not supersede it. No
opt-out, tier carve-out, or DPA-precedence clause found. `docs/legal/privacy-policy.md`
contains NO no-training claim to anchor a narrow reading; `sub-processors.md:11` lists
Speechmatics receiving "Meeting audio" with no training carve-out.
**Cannot settle (OWNER-ONLY):** the ToS page carries no effective date, and Lumen's
actual enterprise Order Form / DPA is invisible — either could collapse this. **Do not
publish "VERIFIED FALSE" or change public copy until the owner confirms the contract.**

**ElevenLabs correction:** trains by default BUT offers opt-out at ALL tiers via
account settings (ToU §4(i) + privacy policy). NOT comparable to an irrevocable
licence — stacking them flattens a real distinction. `vendor-seed.ts:28,137`
(`trainsOnCustomerData: false`) is contradicted by §10.3, but that is seed/admin data,
not end-user copy — lower severity than the sign-in chip.

**`enable_logging` claim SURVIVES on fact, weaker premise.** Appears only in the audit
ticket (`LUM-0145:153,164`), never in source; both URL builders are static literals
(`elevenlabs.rs:139-150`, `live-provisioning.ts:28-29`). BUT ElevenLabs' realtime STT
spec publishes NO default — `default: true` belongs to the BATCH endpoint, so
"retention-ON by default for realtime" is inference, not documentation. **Trap:** the
8 June 2026 changelog line about `enable_logging` default true sits under **Text to
Dialogue**, not STT — do not cite it. Zero-retention mode is Enterprise-gated anyway,
and ElevenLabs is dormant for this user. **MEDIUM → LOW, a procurement item.**

**Local storage finding MIS-AIMED.** `crypto/mod.rs:85-111` has no
`cfg!(debug_assertions)`, no feature gate, no keychain branch — release and debug
identical. The `keyring` crate IS present and IS in default features
(`Cargo.toml:100`, `default = ["secure_token_storage"]`) and IS already used for the
Supabase refresh token (`supabase_auth.rs:512+`) and the voiceprint DEK
(`crypto/voiceprint_key.rs:85`). A working production keychain path exists; the
recording key simply doesn't use it — a stronger indictment than "no keychain
available". BUT: `~/.lumen/dev.key` is `-rw-------` (0600), 32 bytes — correct.
**The real exposure is `~/.lumen/lumen.db` at `-rw-r--r--` (0644), 66 MB, plus a
7.7 MB `-wal` and four `.bak` copies all 0644.** SQLCipher confirmed absent:
`db/mod.rs:1372-1373` is a bare `Connection::open` + `RUNTIME_PRAGMAS`, no `PRAGMA
key`, no cipher dependency. **Audio is encrypted; transcripts are not.** Re-point the
finding at `lumen.db`.

**Uncovered egress path noticed in passing:** `cloud/sync.rs:174` PUTs speaker
**names** to `/sync/named-speakers` — third-party personal data, neither audit covers it.

**Could not measure:** whether an enterprise agreement/DPA overrides the vendor ToS
(owner-only, could collapse the sign-in claim); whether the Speechmatics ToS page is
current; what a Speechmatics `speaker_identifier` string actually contains (biometric
template vs opaque handle — decides whether this is Art. 9 or mundane; table is empty,
no sample); remote Turso state (local inspection only; two distinct user ids in pull
cursors suggests multi-device or multi-account).

---

# SESSION 4 (2026-07-29) — orchestrator #2

## ⚠ STATE CORRECTION — the session-3 checkpoint is WRONG about code

The session-3 checkpoint says *"Nothing was committed... Only docs + `.claude/` were
written this session."* **That is false.** The killed orchestrator DID write production
Rust, between **23:38:11 and 23:54:26 on 2026-07-28**, and the checkpoint was written at
23:53:43 — i.e. *during* the code work, before it finished. Anyone trusting the
checkpoint will redo work that already exists.

Verified by mtime + `git diff` against the session-start snapshot (files absent from the
snapshot list but modified now):

| file | state | mandate item |
|---|---|---|
| `ipc/transcription.rs` | +614 lines, modified 23:38:11 | **P0 #1 silent kickoff retry trap** |
| `ipc/recovery.rs` | **NEW**, 429 lines, 23:38:34 | **P0 #5 `retranscribe_meeting()`** |
| `ipc/mod.rs` | +1 (`pub mod recovery;`) 23:38:42 | P0 #5 wiring |
| `sync/push_tick.rs` | +55, 23:38:47 | LUM-0149 consent scoping |
| `crypto/mod.rs` | +115, 23:39:24 | LUM-0148 plaintext-audio-on-crash |
| `post_meeting.rs` | 23:39:46 | P0 #5 batch-when-live-empty |
| `cloud/sync.rs` | +108, 23:40:20 | item 10 named-speaker egress |
| `db/mod.rs` | 23:43:40 | LUM-0149 `voiceprint_sync_consent`, LUM-0146 |
| `main.rs` | 23:51:26 | item 6 LUM-0144 slot release + recovery cmd registration |
| `transcription/soniox.rs` | 23:54:26 | **P0 #4 LUM-0090** bounded ring + finalize barrier |
| `db/transcript_document.rs` | LUM-0146 budget rework | **P0 #2 LUM-0146** |
| `session_chat_ai.rs` | per-unit citation filter | **P0 #3 LUM-0143** |

Tickets on disk beyond what the checkpoint lists: **LUM-0150**
(`desktop-quality/LUM-0150-evaluate-sqlcipher-for-the-transcript-database.md`) — so
**next free id is LUM-0151**, not 0148.

**Build state verified this session:** `cargo check --all-targets` on
`apps/desktop/src-tauri` → **exit 0**, 8 warnings, no errors. The killed session did not
leave a broken tree. Two dead-code warnings worth noting as possible half-finished work:
`live_common.rs:269 method 'audio_ms_sent' is never used` and
`db/mod.rs:826 method 'is_allowed' is never used`.

**Consequence for planning:** the remaining work is NOT "implement the mandate" — it is
**verify the mandate's implementation against real conditions**, which is exactly the
tier this project keeps failing at, plus finish items 7/8/9 and the LUM-0149 UI surface.

---

## Adversarial verifier — kickoff + soniox uplink (session 4)

Method: read the working-tree source (never HEAD unless comparing), ran the real test
binary, and refuted by arithmetic exclusion where a measurement was not available.
Evidence tier for everything below is **source + native unit/replay run** — no real
meeting was replayed, no labelled corpus was used. Where I could not measure, I say so.

**Headline: 3 of the 10 attacks landed. Two are P0-class.**

| # | Attack | Verdict |
|---|---|---|
| A1 | deadlock / lock-ordering on `KICKOFF_OWNER` | **REFUTED** (cannot happen) |
| A2 | thread exhaustion from 6 Record presses | **REFUTED** (≤1 long-lived waiter) |
| A3 | eviction race clears the new owner's claim | **REFUTED** — but a *different*, real cross-meeting race found |
| A4 | `end_kickoff` not called exactly once | **REFUTED** (exactly once on every path) |
| A5 | 25 s budget vs real worst-case hold | **BROKEN — budget is under-sized by ≥200 ms** |
| B1 | shed path not recorded | **PARTLY BROKEN** — signal honest, **quantity wrong** (`max`, not sum); no UI surface |
| B2 | bound converts late→missing; disclosed? | **SURVIVES as a trade, FAILS decision 0001's disclosure clause** |
| B3 | byte counter at the socket write | **NOT ADDED** — root cause still unmeasured |
| B4 | `audio_ms_sent` dead-code warning | **CONFIRMED half-finished** |
| B5 | stop path can hang longer | **BROKEN — the only unconditional time bound was REMOVED** |

---

### A1 — deadlock / lock-ordering. REFUTED.

`KICKOFF_OWNER` (`ipc/transcription.rs:165`) has exactly **two** consumers, both of
which scope the guard to a function body that contains no `await`, no sleep, and no
call into `TranscriptionHandle`:

- `register_pending_kickoff` (`:204-211`) — guard held only across
  `classify_pending_request` (`:187-202`), a pure `match` on `Option<&str>`.
- `release_pending_kickoff` (`:215-220`) — guard held only across one comparison.

Exhaustive call-site check: `grep -rn "kickoff_owner()\|KICKOFF_OWNER"` over
`apps/desktop/src-tauri/src` returns **only** lines 165, 167, 170, 205, 216. Nothing
else in the crate can take it.

The sleep lives in `await_kickoff_slot` (`:409`, `std::thread::sleep`) which receives
the sleep and the acquire as injected closures and never touches the static.
`ReleasePendingOnDrop` (`:222-227`) owns a `String`, not a guard, so the guard is not
alive across the retry loop. `try_begin_kickoff` (`transcription/mod.rs:80-85`) takes
`active_backend`'s mutex — a *different* mutex, and never while `KICKOFF_OWNER` is held,
so no ordering exists to invert. Poisoning is handled (`:170`, `into_inner`).

Residual (not a bug today): `kickoff_owner()` returns a `MutexGuard<'static, …>` to
callers. A future edit that binds it to a local spanning a sleep re-creates the hazard
with no compiler complaint. Worth a `#[must_not_suspend]`-style comment or making the
function take a closure instead of returning the guard.

### A2 — thread exhaustion. REFUTED, with the mechanism.

Each refused kickoff parks one OS thread (`:362-364`, name `lumen-live-stt-kickoff`) for
up to `KICKOFF_RETRY_BUDGET_MS = 25_000` (`:148`). The attack assumes N presses ⇒ N
threads parked 25 s. It does not happen, because of `still_wanted` (`:391`):

```rust
|| audio.is_active() && audio.active_meeting_id().as_deref() == Some(meeting_id.as_str())
```

`active_meeting_id()` (`audio/mod.rs:511`) reads a single `Option<String>` under one
mutex — capture is a **singleton**. So at most one meeting id can satisfy that predicate
at any instant. `await_kickoff_slot` evaluates it before every attempt after the first
(`:268`), so every non-current waiter returns `Abandoned` within one
`KICKOFF_RETRY_INTERVAL_MS = 500` poll (`:138`).

Bound: 6 presses in 10 s ⇒ 6 threads created, of which at most 1 survives past 500 ms.
Peak concurrency = (presses landing inside any 500 ms window) + 1. Same-meeting repeats
never spawn at all — `PendingDecision::Duplicate` (`:327-334`) returns before the spawn.
No test covers this; the assertion is from source, and `still_wanted`'s singleton
property is what carries it.

### A3 — eviction race. The stated attack is REFUTED; a different, real race is found.

**Stated attack refuted.** `release_pending_kickoff` (`:215-220`) is a compare-and-clear
under the same mutex as `register_pending_kickoff`, so the two interleavings are:

- B registers (owner := B) *before* A releases → A sees `owner != A`, no-op. Correct.
- A releases (owner := None) *before* B registers → B takes a free slot,
  `Take { evicted: None }`. Correct.

There is no ABA: the only writer of `Some(x)` is `register_pending_kickoff`, and it is
the same critical section that reads the old value. The guard is sufficient.

**But two loops CAN be alive at once, and the eviction is not the dangerous part — the
`still_wanted`→`acquire` gap is.** In `await_kickoff_slot` liveness is checked at `:268`
and the slot is taken at `:271`; nothing re-validates after acquisition. Then
`kick_off_speechmatics` (`:519`) resolves the audio path **unkeyed**:

- `:577` `let ring = audio.ring_buffer_arc();` — `audio/mod.rs:97,103`: **one process-wide
  `Arc<AudioRingBuffer>` created in `RecordingHandle::new`**, reused by every recording.
- `:579-581` `audio.live_transcript_buffer()` — `audio/mod.rs:520`, returns *whatever is
  currently capturing*, with no meeting check.

The codebase already has the correct primitive one screen away —
`live_transcript_if_matches(&meeting_id)` (`audio/mod.rs:529`) — and the kickoff path
does not use it.

Consequence when meeting A's kickoff acquires the slot and meeting B becomes the capture
before `start_soniox` runs (the window is the whole managed round-trip:
`require_managed_cloud_session` + `mint_session_token`, `:530-538`, seconds not µs):

1. a streamer is started with `meeting_id = A` reading **B's** ring and **B's** live buffer;
2. `spawn_session_heartbeat(audio, A)` (`:541`) exits on its first tick because
   `active_meeting_id() != A` → **A's server slot is minted and never heartbeated or
   closed** — i.e. this path *manufactures* the LUM-0144 leaked slot the same round is
   trying to fix;
3. `transcript-segment` events carry meeting A while rows commit into B's buffer, so B's
   live pane stays empty and rows only appear after stop;
4. B's own kickoff thread is now blocked by `active_backend`, waits its full 25 s and
   reports `failed`.

Pre-fix, the acquire happened once, immediately after spawn, so the window was ~µs plus
the mint. The retry loop widens the window to **up to 25 s after Record was pressed**.
This is a real regression in exposure even though the state machine itself is sound.
Severity: low probability per press, high consequence, and cheap to close (see diff 1).

### A4 — `EndKickoffOnDrop` scope. REFUTED — exactly once, on every path.

`EndKickoffOnDrop` (`:232-237`) is constructed only at `:460`, inside the `Acquired` arm,
in a block whose only statement is the `kick_off_speechmatics` call (`:459-462`). It
therefore fires on `Ok(Some(()))`, on the **`Ok(None)` no-key path** (`:478`, the BYO
branches that `return Ok(None)` at `:746` / `:777` / `:801`), on `Err`, and on unwind.
`Abandoned`/`TimedOut` never acquired, so no `end_kickoff` is owed — and calling it there
would be a bug, because it would clear a latch held by *another* thread.
`Cargo.toml` sets no `panic = "abort"`, so unwind runs drops; and if it were abort, the
process dies and the latch is moot either way.

The `ReleasePendingOnDrop` at `:386` covers the pending claim on the same paths plus the
spawn-failure path (`:366`).

**Untested surface worth flagging:** all 13 `ipc::transcription::tests` pass
(`cargo test --bin lumen ipc::transcription::` → 13 passed), but every one of them tests
*pure* functions with injected fakes. `KICKOFF_OWNER`, `register_pending_kickoff`,
`release_pending_kickoff`, `ReleasePendingOnDrop`, `EndKickoffOnDrop` and
`run_kickoff_with_retry` have **zero** test coverage. The state that actually broke is
the state that is not tested.

### A5 — is 25 s enough? **NO. BROKEN.** The budget is under-sized by ≥200 ms.

Constants **verified in the working tree, not from the comment**:

| constant | value | file:line |
|---|---:|---|
| `FINAL_DRAIN_MS` | 15_000 | `transcription/soniox.rs:76` |
| receive-side timeout | `FINAL_DRAIN_MS + 250` | `soniox.rs:422` |
| `MAX_STOP_FLUSH_MS` | **10_000 (NEW this round)** | `soniox.rs:81` |
| `STOP_FLUSH_SLACK_MS` | 1_500 | `soniox.rs:83` |
| stop-signal bridge poll | 200 ms | `soniox.rs:188` |
| `KICKOFF_RETRY_BUDGET_MS` | 25_000 | `ipc/transcription.rs:148` |

The comment at `ipc/transcription.rs:141-148` sizes the budget against `FINAL_DRAIN_MS`
+250 ms and claims "~9.75 s of headroom". **That headroom was spent in the same round.**
The `<fin>` barrier is now armed at `finalize_sent` (`soniox.rs:398`, `:884-891`) rather
than at Stop, which makes the flush and the barrier **sequential** instead of concurrent —
the whole point of the LUM-0090 fix — so the worst case is now their *sum*:

```
stop bridge poll                       ≤   200 ms   (soniox.rs:188)
flush_and_finalize budget              ≤ 10_000 ms  (stop_flush_budget → MAX_STOP_FLUSH_MS)
<fin> barrier from finalize_sent       ≤ 15_000 ms  (soniox.rs:890)
                                       -----------
worst-case hold before stop_and_join clears active_backend  ≥ 25_200 ms
```

`stop_and_join` (`transcription/mod.rs:289-299`) sets `active_backend = None` only after
`h.join()` returns, i.e. after all of the above **plus** streamer-thread teardown.

Against that, `await_kickoff_slot` makes its last acquire attempt at `waited_ms = 24_500`
(asserted in the tree's own test, `ipc/transcription.rs:1169`) measured **from when the
kickoff thread started**, which is when the user pressed Record — *after* Stop. So the
retry gives up strictly earlier than 25.2 s after Stop. The trap returns in its new
form: loud instead of silent, but still a failed session.

The tree's own guard test is the classic failure this project keeps repeating — it
mirrors the dependency's constant by hand instead of importing it
(`ipc/transcription.rs:991-993`, `SONIOX_FINAL_DRAIN_MS = 15_000`,
`SONIOX_DRAIN_RECV_MARGIN_MS = 250`), so it passes while modelling a stop path that no
longer exists. And `soniox.rs:1513` asserts `MAX_STOP_FLUSH_MS < FINAL_DRAIN_MS`
(10 < 15 ✓) — the wrong inequality. The one that matters,
`MAX_STOP_FLUSH_MS + FINAL_DRAIN_MS + bridge < KICKOFF_RETRY_BUDGET_MS`, is
**25_200 < 25_000 = false** and is asserted nowhere.

---

### B5 — can the stop path hang LONGER than before? **YES. This is the worst finding.**

**The only unconditional time bound on the Soniox stop path was deleted.**

At HEAD (`git show HEAD:…/soniox.rs:556-561`) `receive_loop` armed its drain deadline on
**`stop_signal.changed()`** — i.e. the instant Stop was pressed. `stream_once`'s
`tokio::select!` (HEAD `:381-403`) races `send` against `recv`; when the receiver's 15 s
deadline fired it returned `Ok(())`, the `recv_res` arm was taken, and the pinned `send`
future — including any `ws_tx.send(...).await` blocked on a dead socket — was **dropped
and cancelled**. Stop was therefore bounded at ≈15.25 s no matter what the socket did.

In the working tree the deadline is armed on `finalize_sent` (`soniox.rs:884-891`), and
`finalize_sent.send(true)` is the **last** statement of `flush_and_finalize`
(`soniox.rs:758`). If any await inside `flush_and_finalize` never returns:

- `:730-732` `ws_tx.feed(...).await` — no timeout
- `:737-739` `ws_tx.feed(tail).await` — no timeout
- `:755` `ws_tx.send(finalize).await` — no timeout
- `:756` `ws_tx.flush().await` — no timeout

then `finalize_sent` is never fired, `receive_loop` sits in the `drain_deadline == None`
arm (`:882-895`) which has **no timer at all** and just awaits `ws_rx.next()`, and
`stream_once`'s select has neither branch ready. **Neither future ever completes.**

This is reachable precisely under the condition the fix exists to handle: a vendor that
has stopped draining. A TCP peer that stops reading collapses the window to zero and a
blocked write persists indefinitely under zero-window probing — there is no write timeout
anywhere in this path.

Consequences, in order of severity:
1. `stop_and_join` blocks forever → `active_backend` is **never** cleared →
   `try_begin_kickoff` (`transcription/mod.rs:81`) refuses **every future kickoff for the
   life of the process**. The 25 s retry then fails loudly, every time, forever.
2. The user-visible finalize does *not* hang (`ipc/recording.rs:402-403`,
   `ASR_DRAIN_TIMEOUT = 30 s` on `asr_done_rx.recv_timeout`), so this presents to the user
   exactly as the owner's original report: recording works, captions never start again.
3. One leaked `lumen-asr-stop-join` thread per occurrence.

**Even in the fully benign case the stop path is now longer than before:** 25.2 s
(sequential) vs 15.25 s (concurrent). That is the deliberate, correct trade — the old
15 s could not cover a 35 s backlog, which is why sessions committed nothing — but it was
made without re-deriving the kickoff budget that depends on it (see A5).

**Bonus defect found while bounding this: `stop_flush_budget` is decorative.**
`flush_and_finalize` (`:725-740`):

```rust
while let Some(samples) = ring.try_drain_chunk(frame_samples) {
    if tokio::time::Instant::now() >= deadline { break; }   // ← chunk already drained
    let _ = ws_tx.feed(...).await;
}
let tail = ring.drain_all();                                 // ← unconditional
if !tail.is_empty() { let _ = ws_tx.feed(...).await; }        // ← unconditional, unbounded
```

- the deadline `break` happens **after** `try_drain_chunk` has already removed 100 ms from
  the ring *and fed it to the acoustic tap* (`audio/buffer.rs:66-80`, `feed_tap` on drain).
  That chunk is dropped on the floor: not sent, not counted in `undrained` (`:743`), not
  passed to `record_dropped_audio`. It is **silent loss**, and it advances the tap clock
  for audio that never reached the vendor — the exact misalignment LUM-0063 designed
  `skip_to_live` to avoid.
- everything the budget "saved" is then sent anyway by the unconditional `drain_all` +
  `feed`, as a single oversized binary frame (up to ~320 KB at the 10 s ceiling) against a
  vendor whose own examples pace 100–120 ms chunks (`soniox.rs:65-66`).
- therefore `undrained` at `:743` is ~0 always, and the `"soniox_stop_flush_timeout"`
  signal (`:748`) will essentially never fire.

The test `stop_flush_budget_scales_with_the_backlog_it_must_actually_drain`
(`soniox.rs:1497-1514`) tests the pure function only, never the loop that consumes it.

---

### B1 — is every shed path recorded? **Signal yes; quantity NO.**

The new shed at `soniox.rs:543-564` is unconditional (not gated on `skip_to_live_enabled`,
which was decision 0001's core complaint) and routes through `report_shed` (`:680-704`) →
`buffer.record_dropped_audio(dropped_ms, "soniox_uplink_ring_overflow")`. So the *typed
signal* is honest and durable — it reaches `TranscriptStreamEvidence.degradation_signals`
and forces `completion_state = "incomplete"`, and that struct is persisted into
`transcript_document` (`db/transcript_document.rs:614`, `:982`).

**But the arithmetic is wrong.** `live_transcript_buffer.rs:374`:

```rust
evidence.dropped_audio_ms = evidence.dropped_audio_ms.max(dropped_audio_ms);
```

`max`, not `+=`. Repeated sheds do not accumulate — the field reports the **largest single
shed**, not the audio lost. In an episodically-shedding 37-minute meeting (exactly the
LUM-0090 signature: "latency stepped up ~45 s inside one 3.7-min window… then recovered")
a session that shed 6 s a hundred times reports `dropped_audio_ms: 6000`. Decision 0001
turns on this number being honest ("Accuracy scoring must treat shed audio as missing"),
and the recovery UX ("this window can be recovered by batch re-transcription",
`soniox.rs:698-701`) cannot size the recovery from it.

Provenance: `record_dropped_audio` does **not exist at HEAD**
(`git show HEAD:…/live_transcript_buffer.rs | grep dropped` → empty). The file's mtime is
`2026-07-28 23:38:05`, inside the killed orchestrator's window — so
`live_transcript_buffer.rs` belongs on the session-4 modified-files table above, which
currently omits it.

Three additional shed/loss paths and their accounting:

| path | file:line | recorded? |
|---|---|---|
| user `skip_to_live` | `soniox.rs:524-537` | ✅ `soniox_dropped_audio` |
| ring bound (new) | `soniox.rs:543-564` | ✅ `soniox_uplink_ring_overflow` |
| stop-flush timeout | `soniox.rs:743-754` | ✅ `soniox_stop_flush_timeout`, but ~unreachable (B5) |
| **deadline-break chunk** | `soniox.rs:726-729` | ❌ **silent, 100 ms, tap desync** |

**No UI surface.** `grep -rn "dropped_audio\|degradation_signals\|uplink_backlog_peak"
apps/desktop/src/` → **zero hits**. The only user-facing path is
`report_terminal_state` (`soniox.rs:821-855`), which fires **only when
`committed_line_count() == 0`**. A meeting that sheds 300 s and still produces lines tells
the user nothing. Decision 0001's Consequences section is explicit: *"It must be surfaced
honestly — a typed `dropped_audio_ms`, an incomplete transcript state, **and a visible
indication** rather than a silent hole. Failing loudly is the point."* Two of three
shipped. **The third — the one the decision calls the point — did not.**

### B2 — does bounding convert "late transcript" into "missing transcript"? YES, and that is the authorised trade — but the disclosure half is missing.

The brief is right and I do not dispute it: bounding the ring does not make the tap
faster, it caps how far behind it can fall by discarding audio. The measured drain rate
is unchanged by this fix. Decision 0001 authorises exactly that trade, on the grounds that
the WAV is written independently (`mixer.rs:427-434` vs `:436`) so the audio survives on
disk and batch re-transcription is the recovery.

What the implementation does deliver, and deserves credit for: the shed is **not** a flat
cap. `should_shed_uplink` (`live_common.rs:83-113`) keeps a backlog that the *measured*
rate says can clear inside `UPLINK_RECOVERY_BUDGET = 60 s` (`:117`), and sheds only what
cannot; below the cap it never sheds; with `recent_rate == None` it sheds only above the
ceiling. That is a genuinely better rule than a flat cap and it is honestly derived.

Where it fails: **the starvation detector does not surface it to the user.** The
starvation evidence exists (`soniox.rs:620-636` cause-attributed stall log,
`:638-650` drain-rate log) but is `log::warn!` only. The only frontend listeners on this
whole subsystem are `live-captions-blocked` and `live-captions-kickoff-state`
(`apps/desktop/src/hooks/useRecording.ts:392-416`), and
`setLiveCaptionsKickoffState` (`:264-275`) renders a banner **only** for
`status === 'waiting'` — every other status *clears* it. So:

- shed audio → no UI;
- `PendingDecision::Refuse` → emits `status: "abandoned"` (`ipc/transcription.rs:339-348`)
  → clears the banner → **user sees nothing**, contradicting this module's own header
  comment ("a refused kick-off must never be silent");
- `TimedOut` → `status: "failed"` clears the banner, but `emit_live_captions_kickoff_failure`
  also raises `transcription-error`, which *is* listened to (`useRecording.ts:355`). That
  path is genuinely loud. Good.

Bound on the user-visible cost of a shed, since nobody has stated it: cap 4.0 s, keep
fraction 0.5 ⇒ each shed event silently removes ≥2.0 s of speech from the live transcript
and the shed can repeat every wake.

### B3 — was a byte counter at the socket write added? **NO. Root cause remains unmeasured.**

`UplinkDrainMeter` (`live_common.rs:156-306`) counts **audio-ms handed to `feed()`**
(`soniox.rs:589-600`), not bytes accepted by the socket. That is still a proxy — but it is
a *better* proxy than `sent_audio_ms`, because `ws_tx.flush().await` is awaited every
iteration (`:604`) and its blocking time is measured (`:605-607`), so after each iteration
the counted audio really is in the kernel socket buffer.

More importantly, the round added something the handoff did not ask for and that is
arguably more decisive than a byte counter: `close_iteration`/`IterationGap`
(`live_common.rs:237-258`) splits each send-loop iteration into *blocked-in-socket* vs
*runnable-but-not-scheduled*, and `soniox.rs:620-636` names the dominant cause in the log.
That is exactly the discrimination the handoff said was missing ("cannot distinguish 'not
read from ring' from 'read but not transmitted'"). Credit where due.

**But it is not persisted.** The discriminating quantities live only in a rate-limited
`log::warn!`. Of the meter's outputs, only `blocked_ms()` reaches durable evidence
(`soniox.rs:609` → `uplink_send_blocked_ms`). The iteration split, `interval_rate`,
`session_rate` and cumulative delivered audio do not. So after the *next* real-meeting
failure the transcript document will again not answer "why did the tap stall", and the
investigation will again depend on the user still having the rotated log.

**Verdict: the ring bound is a mitigation, not a fix. The 2026-07-28 root cause — why the
uplink tap advanced at ~1/5 realtime — remains unmeasured in any durable artifact.**

### B4 — `live_common.rs:269 method 'audio_ms_sent' is never used`. CONFIRMED half-finished.

`grep -rn audio_ms_sent apps/desktop/src-tauri/src` → the accessor at `:269-271` is read
**only** by `live_common.rs:601` (a unit test). Production never reads it. It is the
cumulative wire clock — the one number that, placed beside `sent_audio_ms` (the tap
clock), would have separated "not read from ring" from "read but not transmitted" in the
persisted evidence. It is computed, warned about by the compiler, and thrown away.
This is the abandoned counter; see diff 5.

---

### The failing test — `slow_vendor_cannot_grow_the_uplink_ring_without_bound`

Reproduced natively:

```
cargo test --bin lumen transcription::soniox:: -- --nocapture --test-threads=1
→ 11 passed; 1 failed  (25.02 s)
[replay] peak uplink backlog 30.02s | dropped 28.02s | vendor consumed 10.00s
         | lines 5 | state incomplete | evidence peak Some(2000)ms
panicked at soniox.rs:1412: uplink ring must stay bounded …, peaked at 30.02s
```

**Verdict: HARNESS DEFECT, not a failure of the bound.** Three independent confirmations:

1. **Exclusion proof (decisive, needs no trace).** The producer is bounded. The feeder
   (`:1320-1336`) pushes `REPLAY_RATE/50` samples per 20 ms — realtime, and structurally
   incapable of exceeding it (`next += 20ms; if next > now { sleep } else { next = now }`)
   — and is stopped at t = 10 s (`:1358-1363`). So **total audio produced after stream
   start ≤ 10.00 s.** Ring depth at any post-start instant ≤ (depth at start) − consumed +
   produced. If the bound clamped at all, depth ≤ 2.0 + 10.0 = 12.0 s. If the bound clamped
   *not at all*, depth would have to *exceed* 30.02 s, since production (10 s) exceeded the
   vendor's consumption over the run. The observed all-time peak is **exactly** 30.02 s —
   i.e. the ring never rose above its initial condition by even one sample. A 30.02 s
   sample is arithmetically impossible after the first shed. It can only be the seeded
   initial state.
2. **The number is the harness constant.** `PRELOAD_SECONDS = 30` (`:1310`), pushed at
   `:1316` **before** `stream_with_reconnect` is called at `:1373`; the sampler
   (`:1344-1350`) is spawned at `:1344` and `fetch_max`es from its first tick. 30.00 s
   preload + one 20 ms feeder tick = **30.02 s**. Exact.
3. **The shed arithmetic closes.** `cap = max(2.0, 4.0) = 4.0`, `keep = 4.0 × 0.5 = 2.0`
   (`live_common.rs:35,51,65`; `soniox.rs:486-500`). 30.02 − 2.00 = **28.02 = reported
   `dropped`**. And the in-loop observer reports `uplink_backlog_peak_ms = Some(2000)` =
   exactly the clamp target. Three numbers, one mechanism.

This is the same class of error as the retracted "20 clusters for 4 speakers": **a number
that is the harness's own configured constant, mistaken for a measurement of the system.**
Method rule 1 applies verbatim — the measurement window must be intersected with the span
in which the mechanism can act, and the sampler's window starts before the consumer
exists.

**The orchestrator's structural suspicion is CORRECT and is the more important half.**
The bound is implemented entirely in the **consumer**: the shed decision at
`soniox.rs:543` runs once per outer wake, and `MAX_FRAMES_PER_WAKE = 10` (`:93`) bounds the
*number* of feeds per wake but not the *duration* of any one of them. The mid-burst guard
at `:583-585` only `break`s the burst; it does not shed, and it is still followed by
`ws_tx.flush().await` at `:604` with no timeout. **So a single blocked socket write of T
seconds grows the ring by T seconds of audio with nothing to clamp it** — which is exactly
the production failure mode (149.92 s) and exactly what no consumer-side bound can fix.
The structural answer is a producer-side capacity on `AudioRingBuffer::push`
(`audio/buffer.rs:49-54`); it is safe here because the tap is fed on drain
(`:66-80`), so audio evicted at push never reaches the tap and the LUM-0063 clock
alignment is preserved — the same invariant `skip_to_live` relies on.

**Answers to the specific questions asked:**
- *Did the `dropped_audio_ms` / `degradation_signals` assertions run?* **No** — `:1412`
  panics before `:1418-1429`. But the printed line proves `record_dropped_audio` ran with
  a non-zero value (`dropped 28.02s`, `state incomplete`, and
  `completion_state` is set to `incomplete` **only** by that function or
  `mark_stream_incomplete`). The signal string cannot be read from this output; by source,
  the only shed that can produce 28.02 s here is `:556` `"soniox_uplink_ring_overflow"`
  (skip-to-live is disabled at `:1366`). Assert-by-inspection, not by observation.
- *Steady-state depth?* **Not measured, and not measurable with the current instruments.**
  The external sampler's window includes the initial condition; the only in-loop observer
  (`soniox.rs:566-568`, and again at `:610`) is placed **after** the shed and **after** the
  drain, so `uplink_backlog_peak_ms` is a minimum-by-construction and can never report a
  depth above the clamp. `Some(2000)` is the clamp target, not a measurement of steady
  state. I will not invent a steady-state number.
- *Is `lines 5` a symptom?* **No — expected.** The mock emits one 1000 ms final per second
  of consumed audio (`:1241-1258`); it consumed 10.00 s ⇒ 10 finals. `should_flush_final_run`
  commits a run only at `MAX_FINAL_RUN_MS_BEFORE_FLUSH = 1_200 ms` (`soniox.rs:98`), so
  finals pair up: 10 tokens → **5 lines**. Exact, not a defect.
- *What should `state`/`evidence peak` have been?* `state incomplete` is **correct** — a
  session that shed audio is not complete. `evidence peak Some(2000)` **should have been
  ~30_000 ms**: it is the field whose stated purpose is "the only field that reveals audio
  the user spoke which never reached the vendor in time"
  (`live_transcript_buffer.rs:57-62`), and it is sampled at the one point in the loop where
  it is guaranteed to be small.

Non-issue checked and cleared: `max_ring_seconds` is clamped to `[0.5, 10.0]`
(`ipc/settings.rs:841-846`, default 2.0 at `:793-795`), so `uplink_ring_ceiling_seconds`
is always exactly 10.0 and a user setting cannot inflate the ceiling past the stop budget.

---

### Cross-target interaction the briefs did not ask about

`ipc/recording.rs:182` starts capture; `:230` spawns the kickoff. The ring
(`audio/mod.rs:97`) is cleared at `start` (`:136`) and then fills at realtime **with no
consumer** until the streamer connects. With the new retry that gap is now **up to 25 s**.
When the send loop finally runs, `recent_rate` is `None`, so only the ceiling applies
(`live_common.rs:104-107`) — and a >10 s pre-kickoff backlog is shed to 2.0 s on the very
first wake. **A + B compose into: waiting for the previous session's drain now costs the
first ~23 s of the new meeting's captions**, recorded as `soniox_uplink_ring_overflow`,
disclosed to the user nowhere. Neither fix's tests cover the other's presence.

### Test-suite truth

`cargo test --bin lumen transcription::soniox::` → **11 passed, 1 failed** (the replay).
`cargo test --bin lumen ipc::transcription::` → **13 passed**. There is **no lib target**
(`cargo test --lib` → "no library targets found in package `lumen`"), so anything that
reported "green" via `--lib` measured nothing. Live compiler warnings still include
`live_common.rs:269 audio_ms_sent never used` and `db/mod.rs:826 is_allowed never used`.

---

### Proposed diffs — NOT APPLIED (I did not touch production source)

Ordered by severity.

1. **P0 — restore an unconditional stop bound (`soniox.rs`).** Wrap the whole flush in a
   timeout so a blocked socket cannot wedge the process, and arm the barrier either way:
   ```rust
   // in send_audio_loop, both call sites of flush_and_finalize:
   let budget = stop_flush_budget(samples_to_ms(ring.len(), native_rate));
   if tokio::time::timeout(budget, flush_and_finalize(...)).await.is_err() {
       if let Some(b) = live_buffer.as_ref() { b.mark_stream_incomplete("soniox_stop_flush_wedged"); }
       let _ = finalize_sent.send(true);   // never leave receive_loop unarmed
   }
   ```
   plus a belt-and-braces floor in `receive_loop`: when `drain_deadline.is_none()`, select
   on a `MAX_STOP_FLUSH_MS + FINAL_DRAIN_MS` absolute deadline measured from stream open
   *or* keep a `stop_signal` clone purely as a last-resort arm. Add the missing assertion:
   `assert!(MAX_STOP_FLUSH_MS + FINAL_DRAIN_MS + 250 < KICKOFF_RETRY_BUDGET_MS)`.
2. **P0 — resize `KICKOFF_RETRY_BUDGET_MS` (`ipc/transcription.rs:148`) to 32_000** and
   replace the hand-mirrored constants in the test (`:991-993`) with `pub(crate)` re-exports
   from `transcription::soniox`, so the two can never drift again.
3. **P1 — fix the loss quantity (`live_transcript_buffer.rs:374`):**
   `evidence.dropped_audio_ms = evidence.dropped_audio_ms.saturating_add(dropped_audio_ms);`
   (`max` under-reports every meeting that sheds more than once).
4. **P1 — key the kickoff to its meeting (`ipc/transcription.rs:519`).** In
   `kick_off_speechmatics`, replace `audio.live_transcript_buffer()` (`:579`) with
   `audio.live_transcript_if_matches(&meeting_id)` (already exists, `audio/mod.rs:529`) and
   re-check `audio.active_meeting_id().as_deref() == Some(meeting_id.as_str())` immediately
   before each `transcription.start_*` call. Closes A3 and stops this path minting a
   never-closed server slot.
5. **P1 — persist the discriminator.** Add `uplink_audio_ms_sent` (from
   `UplinkDrainMeter::audio_ms_sent()`, currently dead) and the cumulative
   `starved_ms`/`blocked_ms` split to `TranscriptStreamEvidence`, written beside
   `uplink_send_blocked_ms` at `soniox.rs:609`. Without it the next occurrence is again
   undiagnosable from the transcript document, and the dead-code warning is the tell.
6. **P1 — move the backlog observation before the shed (`soniox.rs`).** Call
   `record_uplink_backlog_ms` at `:521` (right after `ring.len()`), not at `:566`, so
   `uplink_backlog_peak_ms` reports true capture-vs-wire divergence rather than the clamp
   target.
7. **P2 — producer-side capacity in `AudioRingBuffer::push` (`audio/buffer.rs:49`),** with
   the shed reported through the same `record_dropped_audio` seam. This is the only bound
   that holds while a single socket write is blocked; the consumer-side bound cannot.
8. **P2 — stop the deadline `break` from eating a chunk (`soniox.rs:726-729`).** Check the
   deadline *before* `try_drain_chunk`, or account the drained chunk through
   `record_dropped_audio`. Today it is 100 ms of silent loss plus a tap/vendor clock skew.
9. **P2 — fix the test, not the code (`soniox.rs:1279-1443`).** Start the sampler *after*
   `stream_with_reconnect` has been polled (or record `peak_after_start` from the first
   sample taken more than one wake after stream open) and assert on **steady-state depth**
   (e.g. p95 of samples in the last 5 s before stop), which is the property the product
   needs. Keep a separate assertion that the preload is fully shed. Also move the loss
   assertions (`:1418-1429`) **before** the peak assertion so a peak regression stops
   hiding the accounting result.
10. **P2 — surface the shed (decision 0001's third consequence).** Emit a
    `live-captions-degraded` event from `report_shed` and render it; today
    `grep dropped_audio apps/desktop/src` is empty. Also make
    `PendingDecision::Refuse`'s `abandoned` status render instead of clearing the banner
    (`useRecording.ts:264-275`).

### What I could NOT measure — state these, do not assert past them

- **Whether the ring bound helps or harms real WER/attribution.** No real meeting was
  replayed. Decision 0001's own reversal condition ("a measurement showing a bounded ring
  materially degrades WER or attribution on a real meeting") is unsatisfied in both
  directions.
- **Steady-state ring depth under a sub-realtime vendor.** The harness cannot report it
  (window includes the initial condition) and the in-loop instrument cannot report it
  (sampled post-clamp). This is the load-bearing number and it is currently unmeasured.
- **Whether the B5 hang actually occurs against the real Soniox endpoint.** I proved the
  code path has no timeout and that HEAD's escape hatch was removed; I did not induce a
  zero-window stall against a live vendor. The loopback mock always drains.
- **Total audio lost in the owner's real meetings.** `dropped_audio_ms`'s `max` semantics
  means the persisted number is a lower bound of unknown tightness on every historical doc.
- **Probability of the A3 cross-meeting window.** I established the window exists and is
  now up to 25 s wide; I did not estimate its rate from user telemetry (none exists).

---

## LUM-0149 consent gate + privacy items audit (session 4)

**Agent:** security-privacy-auditor. Read-only on `~/.lumen` (queried the existing
`scratchpad/lumen-copy.db` with `mode=ro`). No git state-changing commands run.
Verified-vs-assumed is marked on every claim.

### PART 1 — audit of the Rust consent gate the previous run built

Verdicts against the five requirements of decision 0002.

| # | Requirement | Verdict | Evidence |
|---|---|---|---|
| 1 | Default OFF | **MET** | `crypto/voiceprint_key.rs:64-72` — `voiceprint_egress_scope` returns `None` unless `voiceprint_sync_enabled()` (env `LUMEN_VOICEPRINT_SYNC`, `:46-55`) **and** `db.voiceprint_push_scope` (`db/mod.rs:9896-9911`) both hold. Owner's DB: `voiceprint_sync_consent` **0 rows**, `app_meta.self_voice_profile_id` **UNSET**, local `voice_profile_identifier` **0 rows** (re-measured on the ro copy, 2026-07-29). |
| 2 | Explicit opt-in | **MET** | `ipc/voiceprint_sync.rs:102-117` `enable_voiceprint_sync` requires an explicit `selfProfileId`; `db/mod.rs:9633-9667` `record_voiceprint_consent` stamps version + SHA-256 of the copy + app version + `granted_at`. |
| 3 | Pre-consent disclosure of feature AND privacy consequence | **PARTIAL** | Copy exists and is pinned (`db/mod.rs:9538-9560`), UI renders it verbatim (Part 2 — it **does** exist). **But the copy no longer describes everything the consent releases.** See "Disclosure defect" below. |
| 4 | Consent captured and revocable | **PARTIAL** | Capture + withdrawal are first-class (`db/mod.rs:9670-9681`, `sync/voiceprint_wipe.rs:35-53`). **Withdrawal does not erase two of the artifacts the consent now releases.** See (c). |
| 5 | Sync only after approval | **MET for the three scoped paths, NOT MET for `voice_profile.name` on the primary plane.** | See (d). |

#### (a) Is the gate on the egress path itself, or advisory? — **ON THE PATH (real gate)**

Traced to the socket. One scope resolved per tick at `sync/push_tick.rs:1240-1249`, then:

- **Sealed embedding** — `push_tick.rs:1252-1258` -> `db/mod.rs:3853-3882`
  `voice_profile_row_for_cloud_push(profile_id, egress)`; `attach_ciphertext =
  egress_profile_id == Some(profile_id)` (`:3860`) nulls the three biometric
  columns for every other row. The ciphertext is written by a *separate*
  statement (`push_tick.rs:1279-1296` -> `turso.rs:780-802`) that is only reached
  when those columns are `Some`. Egress-proof by construction.
- **Vendor speaker prints** — `push_tick.rs:1418-1456` -> `db/mod.rs:3892-3940`
  returns a three-way `IdentifierPushDecision`. `Allowed` is the ONLY variant
  carrying the row, and `turso.rs:976` `upsert_voice_profile_identifier_remote`
  has exactly one caller (`push_tick.rs:1471`) which can only be reached from
  that variant. `Suppressed` ACKs (`push_tick.rs:1437-1442`) so the queue cannot
  spin.
- **Named speakers (shadow plane)** — `push_tick.rs:1320-1322` wraps the same
  scope in `NamedSpeakerEgressScope`; `cloud/sync.rs:264-292` filters before any
  HTTP call and returns `Ok(0)` on an empty set — **zero network traffic**, not
  an empty request.

**Refuting the orchestrator's `is_allowed` hypothesis:** the `warning: method
'is_allowed' is never used` at `db/mod.rs:826` is **harmless**. The deny path is
enforced by matching the enum variant directly at `push_tick.rs:1434-1456`, not
through the helper. `is_suppressed`/`is_missing` are used by the tests. The gate
is real; `is_allowed` is an unused convenience predicate. **Do not "fix" this by
wiring `is_allowed` in — nothing is broken.**

Fail-closed tests exist and are good: `db/mod.rs:15136-15157`
(`push_scope_yields_only_the_consented_self_profile`), `:15169-15211`
(`no_consent_means_no_identifier_egress_at_all` — explicitly asserts *self marker
without consent releases nothing*), `:15214-15258`
(`consent_releases_only_the_self_profiles_own_identifier`, incl. withdrawal),
`:15262-15270` (missing != suppressed), `cloud/sync.rs:584-601`.

#### (b) Is the "typed a name = confirmation" trap still able to influence what ships? — **YES, on the VENDOR path. The comment does not match the code.**

- **Cloud egress: clean.** `voiceprint_push_scope` (`db/mod.rs:9896`) reads only
  the consent record + self marker. `voice_profile_has_user_confirmation` is not
  in that path.
- **Vendor egress: the trap is fully intact.**
  `transcription/speechmatics.rs:977-1055` `build_speechmatics_enrollments`
  still (i) sorts user-confirmed profiles first (`:987-998`) and (ii) at
  **`:1006-1019`** applies `if !user_confirmed && identifiers.len() <
  gates::MIN_STORED_PRINTS_FOR_WIRE_ONLY { continue; }` — i.e. **naming a
  colleague still lowers the threshold at which THEIR prints are shipped to
  Speechmatics.** It takes no consent argument at all.
- **The doc comment at `db/mod.rs:7172-7191` points at a function that does not
  exist.** It says to use `Self::voice_profile_vendor_enrollment_allowed` for
  vendor egress; `grep -rn "vendor_enrollment_allowed" apps/desktop/src-tauri/`
  returns **exactly one hit — the doc comment itself**. The comment describes an
  intent that was never implemented. As written it will mislead the next reader
  into believing vendor egress is gated.

**Severity: LOW as shipped / HIGH if re-armed** — consistent with the established
finding. `speechmatics.rs:1087` (`if buf.local_first() { return; }`) means
identifiers are never harvested, so `get_voice_profiles_with_speechmatics_identifiers()`
is empty and the enrollment array is never sent. Flipping
`speaker_identity_source` to `"vendor"` re-arms the whole chain **and the trap
with it**. LUM-0149 AC line 102 ("vendor enrollment is consent-gated") is
correctly still unchecked.

#### (c) Is consent revocable, and does revocation delete what already shipped? — **REVOCABLE: YES. ERASURE: INCOMPLETE.**

`sync/voiceprint_wipe.rs:35-53` is a genuinely good withdrawal: stamp consent
withdrawn -> clear local ciphertext -> durable outbox -> rotate the device DEK so a
re-grant seals under a fresh key. Offline-safe, retried per tick (`:58-88`). One
click in the UI. Art. 7(3) satisfied for *stopping future processing*.

**But the remote wipe erases only two of the four artifacts.**
`sync/turso.rs:688-715` `wipe_voiceprint_remote` executes exactly:
1. `UPDATE voice_profile SET encrypted_acoustic_embedding=NULL, dek_key_id=NULL, acoustic_embedding_model=NULL WHERE user_id=?1` (`:688-691`)
2. `DELETE FROM voiceprint_key_escrow WHERE user_id=?1` (`:692`)

It does **NOT** delete:
- `voice_profile_identifier` rows already pushed to Turso — the **plaintext**
  vendor speaker prints that LUM-0149 has just brought *inside* this consent.
- `/sync/named-speakers` display names on the Postgres shadow plane.
- `voice_profile.name` on Turso.

So the moment consent becomes grantable, grant-then-withdraw leaves voice-derived
data on the server permanently. **Withdrawal that leaves data on the server is
not withdrawal.** Nothing is exposed *today* (0 consent rows), which is why this
is a must-fix-before-ship rather than a live incident. **Owner-gated only if it
needs a data-plane schema change; the SQL itself does not.**

#### (d) Are third-party names scoped? — **ON THE OFF-BY-DEFAULT PLANE ONLY. THE PRIMARY PLANE IS UNSCOPED.**

- `/sync/named-speakers` (`cloud/sync.rs:171-174`) **is** now scoped, by
  `NamedSpeakerEgressScope` (`cloud/sync.rs:227-250`) — a newtype whose only
  constructor takes the output of the `voiceprint_egress_scope` choke point, so
  no future call site can reach the PUT unscoped. That is a well-built gate.
  **But that path only runs when `LUMEN_SYNC_PLANE=postgres`**
  (`push_tick.rs:1302`, default `SyncPlane::Turso` per `cloud/sync.rs:189-196`).
  It is the shadow plane, off by default.
- **The primary, always-on path is not scoped.** `db/mod.rs:3853-3882`
  `voice_profile_row_for_cloud_push` gates *only* the three ciphertext columns;
  `name` is read unconditionally at `:3869` and
  `push_tick.rs:1273 upsert_voice_profile_remote` runs for **every** queued
  profile. So **third-party display names push to Turso on the default
  configuration, with no consent scope**, which is the same class of data the
  LUM-0149 fix was written to stop. The fix was applied to the quieter of the two
  paths.

#### Disclosure defect — the pinned copy under-describes what the consent now releases (NEW, and the most important finding in Part 1)

`db/mod.rs:9547-9549` promises, verbatim:

> "Your voiceprint is **encrypted on this device** before it ever leaves it. Lumen's
> servers store only the encrypted version and **can never read it** — we don't hold
> the key."

That is true of the sealed embedding. It is **false of the vendor speaker print**
that LUM-0149 has just attached to the same consent:
`sync/turso.rs:986-998` and `:1017-1041` bind `row.identifier.clone()` as **plain
`TEXT`** — no envelope, no transform. The server can read it. Under Art. 9(2)(a),
explicit consent must be *informed* and *specific*; a user reading this copy is
not being told that a server-readable voice-derived artifact also ships.

**This is a copy problem created by widening the consent's scope, not by the
gate.** Two acceptable resolutions — the choice is a product call:
- **(preferred) narrow the scope back**: seal or drop `voice_profile_identifier`
  egress so the existing copy stays true, or
- **widen the copy**: new `consent_version` + new pinned SHA-256 + **fresh
  consent** from every user (`db/mod.rs:9590-9599` pins the hash, so this is
  mechanically enforced).

Do **not** silently leave it as is. **I have not edited `db/mod.rs`** — proposing
only, per the edit-serialisation instruction.

#### Remote state — new evidence that qualifies (does not contradict) "nothing has left the device"

`sync_pull_cursor` on the owner's DB (read-only copy):

| table | user | `pulled_through` | `last_seen_id` non-empty |
|---|---|---|---|
| `voice_profile` | `26e3...` | 1785129439272 = **2026-07-27T05:17Z** | **yes** |
| `voice_profile_identifier` | `26e3...` | 1783930958077 = **2026-07-13T08:22Z** | **yes** |
| `voice_profile` / `voice_profile_identifier` | `4008...` | 2026-06-18 / 2026-06-19 | no |

`advance_cursor` (`sync/pull_tick.rs:410-424`) only produces a non-empty
`last_id` when the remote fetch actually returned a row. So the **remote Turso
`voice_profile_identifier` table has held at least one row** for user `26e3...`,
watermarked 2026-07-13 — even though the local table is empty today.

**What this does and does not prove.** It does **not** refute "nothing has left
this device": that finding was measured on the local push queue, and this row
could have originated on another device on the same account (three distinct user
ids appear in the cursor table, consistent with the earlier multi-device note).
It **does** mean voice-derived data for this account exists, or existed, in the
cloud. `sync_state` is **0 rows for every table**, i.e. the push queue is fully
drained — which is equally consistent with "everything was pushed and ACKed" as
with "nothing was ever enqueued", so it cannot settle the question either way.
**Settling it requires reading remote Turso, which needs the owner's credentials
— I did not and will not do that. Flagging as owner-gated.**

### PART 2 — the user-facing consent surface

**The premise of the brief is REFUTED: the UI already exists, is complete, and is
reachable.** Do not rebuild it.

`apps/desktop/src/components/VoiceprintSyncSection.tsx` (527 lines) ->
rendered at `components/CloudSyncSettingsPanel.tsx:294` -> mounted at
`pages/Settings.tsx:453` (Settings -> **Cloud Sync** tab). Existing tests:
`components/VoiceprintSyncSection.interaction.test.tsx` (was 4 tests).

| Requirement | Verdict | Evidence |
|---|---|---|
| (i) user can see the feature is off | **MET** | `VoiceprintSyncSection.tsx:306-309` — "Off — your voiceprint never leaves this device." Rendered from `state.consented`, which is the DB record, not local UI state. The claim is **true**: verified in Part 1(a). |
| (ii) can read what it does + the privacy consequence BEFORE enabling | **MET (was PARTIAL, fixed below)** | `:382-386` `ConsentCopy` renders `state.consentText` **verbatim** from Rust; `:60-76` turns the `☐` line into a real checkbox. Nothing can be submitted before this panel is open. |
| (iii) can enable it | **MET** | `:415-428` Continue is `disabled={!consentChecked \|\| !selectedProfile \|\| busy}`; then passphrase (10+ chars, confirmed) -> `enable_voiceprint_sync`. |
| (iv) can revoke it | **MET, and easier than granting** | `:311-320` one click, "Turn off & delete cloud copy" -> `disable_voiceprint_sync` -> full LUM-0122 withdrawal. Art. 7(3) satisfied. Pending wipe surfaced at `:518-523` via `<output>` (already `useSemanticElements`-clean). |

**So the feature IS shippable from a UI standpoint.** What blocks shipping is
Part 1's (b)/(c)/(d) and the disclosure defect, not the surface.

#### What I changed (frontend only — the only files I edited this round)

**1. `VoiceprintSyncSection.tsx:215-226` — stop pre-selecting the profile.**
Was `if (next?.selfProfileId) setSelectedProfile(next.selfProfileId)`. Because
`withdraw_voiceprint_sync` (`sync/voiceprint_wipe.rs:35-53`) never clears
`app_meta.self_voice_profile_id`, the marker outlives a withdrawal — so a
**re-grant arrived with "which voice is you?" already answered**, violating
LUM-0149 ticket rule 3 ("Never pre-select a profile"). Now only an **active**
consent seeds the picker; the opt-in flow always starts empty.

**2. `VoiceprintSyncSection.tsx:409-421` — disclose "not armed" BEFORE consent,
not only after.** `egressArmed` was surfaced only inside the post-consent branch
(`:358-362`). A user was being asked for Art. 9(2)(a) explicit biometric consent
without being told the feature cannot currently upload anything. Added to the
pre-consent panel: "**Nothing will upload yet.** Cloud upload is not armed in
this build…". This is a *verified* statement — `egress_armed` is
`crypto::voiceprint_key::voiceprint_sync_enabled()` verbatim
(`ipc/voiceprint_sync.rs:85`), i.e. the `LUMEN_VOICEPRINT_SYNC` build flag.

**3. `VoiceprintSyncSection.interaction.test.tsx` — 3 new tests** (4 -> 7, all
passing): `never pre-selects a profile when consent is not active`,
`warns before consent that nothing will upload yet`,
`omits the not-armed warning once egress is armed`.

**Verification:** `npx vitest run src/components/VoiceprintSyncSection.interaction.test.tsx`
-> **7 passed**. `npx biome check` on both files -> clean, no fixes applied.
`npx tsc --noEmit` -> clean.

**What I deliberately did NOT change:** the consent copy itself. It is pinned by
SHA-256 (`db/mod.rs:9590-9599`) and lives in `db/mod.rs`, which I was told not to
edit; and rewording it silently would destroy the evidentiary value of every
consent record. The disclosure defect in Part 1 must be resolved in Rust with a
**new `consent_version`**, not patched in the view.

### PART 3 — status of the remaining privacy items

#### Item 7 — `~/.lumen/lumen.db` 0644, no SQLCipher — **CODE DONE, EFFECT NOT YET REALISED**

The cheap mitigation **did land in code this round**:
- `db/mod.rs:735-756` `restrict_file_permissions` — best-effort `chmod 0600`,
  skips the write when already correct, non-fatal, `#[cfg(unix)]`.
- `db/mod.rs:768-793` `restrict_local_db_permissions` — covers the DB, the
  `-wal`/`-shm`/`-journal` sidecars, **and** every sibling `*.bak` (both naming
  schemes).
- Called at **`db/mod.rs:1487`**, inside `DbHandle::open()` (`:1438`),
  immediately after `Connection::open` + `RUNTIME_PRAGMAS`. That is the real
  startup path, not a test helper.
- Backup path also covered: `db/mod.rs:719`.

**But on disk right now (`ls -la ~/.lumen`, 2026-07-29 03:1x) nothing has
changed:** `lumen.db` is still `-rw-r--r--` (66,162,688 B), `lumen.db-wal` 0644
(1,149,512 B), and all four `.bak` files still 0644. Expected — the running app
predates the change. **The fix takes effect on the next launch of a rebuilt
binary; it has not been observed working.** Someone must actually restart the
app and re-check the modes before this is called done. (`~/.lumen/dev.key` is
correctly `-rw-------`.)

SQLCipher: still absent, correctly deferred to
`docs/project/tickets/desktop-quality/LUM-0150-evaluate-sqlcipher-for-the-transcript-database.md`.
The `chmod` is the right 90%-of-the-value move and needed no owner decision.

#### Item 10 / LUM-0148 — plaintext meeting audio on crash — **PARTIAL: the fix is written and NOT WIRED. Defect fully live.**

Confirming the orchestrator's hypothesis — **the remediation has zero callers.**

- `crypto/mod.rs:213` `OrphanSweepReport` — *"struct is never constructed"*.
- `crypto/mod.rs:244` `sweep_orphaned_plaintext_recordings` — *"function is never
  used"*. `grep -rn "sweep_orphaned_plaintext_recordings" apps/desktop/src-tauri/src`
  returns **one hit: the definition**. No caller, and **no tests**.
- `main.rs` did gain an orphan sweep this round (`:297-320`, `:378-418`) but that
  is LUM-0144 **live-session slot** recovery — a different orphan. The author
  wired the session sweep and not the audio sweep.

**What the function does (read in full, `crypto/mod.rs:244-300`): it is correct
and safe.** Walks `recordings/<meeting>/*.wav`, skips any with a sibling
`.wav.enc` (idempotent), encrypts in place via the normal `encrypt_file` path,
and removes the plaintext **only after** confirming the ciphertext exists and is
non-empty. A failure leaves the file untouched. Nothing is deleted that was not
first preserved. It is safe to call on every startup.

**Measured on the owner's machine right now:**

| | |
|---|---|
| plaintext `.wav` files | **5** |
| total | **18,890,752 B (18.0 MiB)** |
| permissions | **`-rw-r--r--` (0644), every one** |
| dates | 3 from **2026-07-26**, 2 from **2026-07-28** |
| finalized `.wav.enc` | 20 (the normal path works) |

Two are the known crash victims: `42e7f1ae…` (6,504,448 B — the SIGKILL at
20:04:08) and `548df061…` (729,088 B — the session stuck at `recording`).

**Answering the four questions asked:**
1. *Does a crash leave plaintext meeting audio on disk?* **Yes — verified, 5 files.**
2. *For how long?* **Indefinitely.** The oldest is 3 days old and still present.
   Nothing removes them: `recording_cleanup::purge_expired_trash` only touches
   soft-deleted meetings, and 4 of these 5 meetings are not in trash.
3. *At what permissions?* **0644, world-readable.** Worse than the brief implies:
   `audio/mod.rs:159` `WavWriter::create(&wav_path, spec)` writes at the process
   umask with **no** `restrict_permissions_0600` call, so **every recording —
   successful or not — has a 0644 plaintext WAV on disk for the entire duration
   of the meeting**, not only crashed ones. `restrict_permissions_0600`
   (`crypto/mod.rs:196-208`) is applied only to the `.wav.enc` at
   `crypto/mod.rs:189`.
4. *Cleaned up on next launch?* **No.** That is exactly the unwired function.

**SEVERITY: MEDIUM — rank it BELOW "live transcription silently dies".**

Reasoning, so this can be argued with rather than accepted:
- *Live transcription silently dies* destroys the product's primary output,
  silently, with a retry path that also fails; it hit the owner five times in one
  evening. Certain, recurring, user-visible harm. **Stays P0.**
- LUM-0148 is a **confidentiality** exposure with a **local-only** threat model.
  0644 vs 0600 only defends against *other local accounts* and group members;
  any process running as the owner reads 0600 just as easily. On a single-user
  Mac the marginal exposure is small — the realistic vectors are backup/sync
  agents that index `$HOME`, and shared/managed machines.
- It is nonetheless **the most sensitive asset in the product** (raw meeting
  audio of third parties who did not consent to anything), it **accumulates
  without bound**, and the user is never told.
- Blast-radius comparison: item 7's `lumen.db` at 0644 exposes **66 MB of
  transcripts of all 334 meetings** at the same permission class — strictly more
  content than 18 MB of audio from 5 sessions. If you fix one, fix that one
  first; it is already coded.
- **Priority argument that outranks the severity:** the fix is **three lines at a
  known call site**, the function is already written, reviewed-quality and
  idempotent. Cheapest closable P2 on the board. Treat as **P2 severity /
  P1 priority**.

#### Proposed diffs — NOT APPLIED (files serialised through the orchestrator)

**(A) Wire the sweep — `main.rs`, next to the existing LUM-0144 orphan block (~`:304`):**
```rust
// LUM-0148: a crash before finalize leaves meeting audio in plaintext at
// 0644. Idempotent and non-destructive (see crypto::sweep docs) — safe on
// every launch. Blocking is fine here; it only touches unencrypted leftovers.
let rec_dir = /* the same recordings root audio/mod.rs uses */;
let report = crate::crypto::sweep_orphaned_plaintext_recordings(&rec_dir);
if report.found > 0 {
    log::warn!("[crypto] startup orphan sweep: {report:?}");
}
```

**(B) Close the live-recording window — `audio/mod.rs:159`:**
```rust
let writer: SharedWriter = Arc::new(Mutex::new(Some(WavWriter::create(&wav_path, spec)?)));
crate::crypto::restrict_permissions_0600(&wav_path); // LUM-0148: 0644 for the whole meeting otherwise
```
(`restrict_permissions_0600` is `pub(crate)` at `crypto/mod.rs:196` — already reachable.)

**(C) Fix the misleading doc comment — `db/mod.rs:7183`:** it references
`Self::voice_profile_vendor_enrollment_allowed`, which **does not exist**. Either
implement it and gate `build_speechmatics_enrollments`, or change the comment to
say plainly that vendor egress is **currently ungated** and tracked in LUM-0145.
Leaving a comment that names a non-existent gate is worse than no comment.

**(D) Complete the withdrawal — `sync/turso.rs:696-715`:** add deletion of
`voice_profile_identifier` rows for the user (and the named-speaker rows) to
`wipe_voiceprint_remote`, or Art. 17 erasure is incomplete the day consent
becomes grantable.

**(E) Scope `voice_profile.name` on the primary Turso path** the same way the
shadow plane now is — see Part 1(d).

#### Not done / not attempted this round
- Items 8 and 9 of the fix mandate: **not examined** (outside this brief).
- Remote Turso inspection: **refused** — needs the owner's credentials.
- Speechmatics ToS §10.3 / `SignInPage.tsx:34`: **untouched, owner-gated.**

## ⚠ THE TREE'S TESTS DO NOT PASS — 2 failures, both P0 fixes (session 4)

**Beware the shell artifact that hid this.** `cargo test ... 2>&1 | tail -40` returns
**tail's** exit code, so the run reports **exit 0 while tests are failing**. Any claim in
this project that "tests are green" from a piped command is worthless. Check
`test result:` explicitly.

Actual result: `test result: FAILED. 862 passed; 2 failed; 11 ignored` (26.04 s).

Both failures are the killed run's **own** tests, written to encode the P0 fixes — so
these two P0 items are **incomplete, not merely unverified**.

### Failure 1 — LUM-0143 assistant false refusal STILL LIVE
`session_chat_ai::tests::the_mandated_identity_reply_survives_its_own_guard`
asserting at `apps/desktop/src-tauri/src/session_chat_ai.rs:1816`.
Message: `the reply the prompt mandates was discarded by the guard`
- actual (left): `"I couldn't verify that answer against this meeting's transcript, so I didn't show it. This does not necessarily mean the topic was absent. Retry with evidence or ask a more specific question."`
- expected (right): `"I'm Lumen, your meeting assistant. Ask me anything about this session — I can summarise key points, find what was discussed on a specific topic, or help you draft follow-ups. My answers are grounded only in this session's transcript."`

**Significance beyond a red test:** the assistant's own mandated identity reply is
suppressed by the evidence guard and replaced with a refusal. This is a false refusal on
the simplest possible interaction ("who are you"), and it generalises to an entire class
of meta questions ("what can you do") that by construction can never carry transcript
citations. **Treat "LUM-0143 is fixed" as presumptively false.**

### Failure 2 — LUM-0090 bounded uplink ring NOT holding
`transcription::soniox::uplink_replay::slow_vendor_cannot_grow_the_uplink_ring_without_bound`
asserting at `apps/desktop/src-tauri/src/transcription/soniox.rs:1412`.
Test stdout, verbatim:
`[replay] peak uplink backlog 30.02s | dropped 28.02s | vendor consumed 10.00s | lines 5 | state incomplete | evidence peak Some(2000)ms`
Panic: `uplink ring must stay bounded under a sub-realtime vendor, peaked at 30.02s (pre-fix this grew monotonically to 149.92s on the owner's meeting)`

Note for whoever picks this up: **28.02 s of the user's audio was shed** in this replay.
Two competing readings with opposite fixes — (a) the bound genuinely is not enforced, or
(b) the test's own threshold/harness is wrong. This project has a documented history of
(b) being mistaken for (a) (the `maxSpeakers` cap). Distinguish them before patching.

## FIXED by orchestrator — LUM-0143 false refusal on the identity reply (session 4)

**Root cause (read from source, not inferred).** The killed run added the exemption
`is_mandated_identity_reply` (`session_chat_ai.rs:762-769`) and wired it into
`is_scaffolding_unit` (`:779`) — correct as far as it goes. But `filter_units_to_evidence`
then ended with:
```rust
// Scaffolding alone is not an answer; require a real cited claim.
let kept = if kept_factual == 0 { String::new() } else { join_units(&kept) };
```
The identity reply is classified as *scaffolding*, so it never increments `kept_factual`;
`kept` was therefore emptied, and `guard_assistant_reply_with_stop` (`:1075`) returned
`UNVERIFIED_ASSISTANT_REPLY`. **The exemption was added in one place and never reconciled
with the rule two screens below it**, so the prompt and the guard still contradicted each
other — the exact LUM-0143 shape, surviving inside its own fix.

User-visible impact: asking the assistant "who are you" / "what can you do" returned
*"I couldn't verify that answer against this meeting's transcript."* This is a whole class
of meta questions that by construction can carry no transcript citation.

**Fix applied** (`session_chat_ai.rs`, `filter_units_to_evidence`): track
`kept_mandated_reply`, and honour the exemption **only when the mandated sentence is the
whole answer** (`total_factual == 0`), via `mandated_reply_stands_alone`. An uncited
factual claim therefore can never ride out alongside it — the anti-hallucination property
is untouched. Verified by the pre-existing sibling assertion in the same test: the
"smuggled" variant `"{identity} Mina owns the launch. [99:99]"` still refuses, because the
suffix no longer matches so the unit is factual and its citation is out of range.

**Evidence tier: unit test only (weakest).** `cargo test session_chat_ai` → `31 passed;
0 failed; 1 ignored`. This proves the guard no longer contradicts the prompt; it does
**not** measure the false-refusal or false-answer rate on the owner's real questions.
That measurement is still outstanding.

## ⚠ HALF-WIRED FIXES — dead-code warnings are load-bearing here

The compiler is reporting that several of the killed run's fixes are **written but never
called**. Treat each as "not shipped" until proven otherwise:
- `crypto/mod.rs:213` `struct OrphanSweepReport is never constructed`
- `crypto/mod.rs:244` `fn sweep_orphaned_plaintext_recordings is never used`
  → **LUM-0148's plaintext-audio sweep exists but nothing invokes it at startup.**
- `db/mod.rs:826` `method is_allowed is never used` on `IdentifierPushDecision`
  → **LUM-0149's push decision is computed but its allow/deny is never consulted** —
    strong prima facie evidence the consent gate is advisory, not enforcing.
- `live_common.rs:269` `method audio_ms_sent is never used`
  → candidate for the abandoned socket-write byte counter the handoff says is needed to
    settle *why* the uplink tap stalled to ~1/5 real time.
- `soniox.rs:1186` `unused import: Mutex` (in the new `uplink_replay` test module).

---

## QA live tester — session 4 (2026-07-29)

**Evidence tier 1: the real Tauri desktop app, running, driven as a user.** Not unit
tests, not SQL. Every screenshot below is a **window-id** capture (`screencapture -l
<CGWindowID>`), never a region capture.

### Harness actually used (reproducible — reuse this, do not re-derive it)

Rebuilt first: the on-disk `target/debug/lumen` was **Jul 28 18:45**, i.e. *older than
the fixes* (written 23:38–23:54). Anyone testing without rebuilding tests the old
binary. `cargo build` → exit 0 in 14.6 s (incremental), new binary **Jul 29 03:11**;
confirmed the fix is really in it via
`strings target/debug/lumen | grep -c live-captions-kickoff-state` → **1**, and the
`GAVE UP after` literal is present.

- Frontend: `pnpm dev:frontend` (vite on :1420 — `tauri.conf.json:8` `devUrl`).
- API: local, **`LUMEN_DATABASE_URL` deliberately unset** so
  `apps/api/src/db/factory.ts:14-16` falls back to `InMemoryStore`. Boot line confirms:
  `[lumen-api] listening on :8787 (store=memory)`. **The owner's real control plane was
  never touched.** Only vendor keys were read out of the repo `.env`; no value printed.
- Auth: the repo's own designed dev path — `DEV_LIVE_TEST_TOKEN = 'tok-live-test'`
  (`apps/api/src/auth/verifier.ts:19`) + `LUMEN_DEV_LIVE_TEST_USER_ID` (must be a UUID,
  `verifier.ts:26`). Desktop side: `LUMEN_TEST_REPLAY=1`, `LUMEN_TEST_DATA_DIR`,
  `LUMEN_TEST_API_TOKEN`, `LUMEN_TEST_API_USER_ID`, `LUMEN_TEST_API_URL`.
- Isolation verified at runtime: app logged
  `debug live replay: cloud library sync disabled`, and a **fresh empty**
  `lumen.db` was created in the QA root. `~/.lumen/lumen.db` untouched (mtime still
  Jul 28 22:33 after the run).
- File-as-mic fixture: `.qa-fixtures/audio/1781120571.clip.wav` — **16 kHz mono, 90.0 s**
  (1,440,000 frames). Confirmed live: `[lumen::audio::mic] DEV file-as-mic: streaming
  … at real-time pace`.
- Scripts kept at `…/scratchpad/qa/{start-api.sh,run-app.sh,click.swift,winbounds.swift}`.
  `winbounds`/`click` are tiny Swift CGWindow/CGEvent helpers built because **pyobjc is
  not installed** on this machine (`import Quartz` → ModuleNotFoundError) and `cliclick`
  is absent — that is the blocker the next session will otherwise re-hit.

### Item 4 — empty/degraded state: **FAILS the honesty bar. Severity HIGH.**

Live-reproduced the owner's dead-session signature in a clean profile, first try.
Session `3a294916` in the isolated QA DB:

| field | value |
|---|---|
| meeting.status | `done` |
| duration_ms | **67,451** |
| recording.encrypted_path | **set** (audio safely on disk) |
| transcript_segment count | **0** |

Backend log knew the precise cause, twice:
```
[03:16:19][WARN][lumen::ipc::transcription] [recording] live captions blocked: subscription_inactive
[03:17:27][WARN][lumen::ipc::pipeline] [lumen] meeting follow-up error: Transcription produced no usable lines.
```

**What the user is actually shown** (`shots/03-empty-session.png`, `04-empty-transcript-tab.png`):
1. Recap tab: a yellow banner reading *"An unexpected problem occurred. Try again. If it
   keeps happening, use Copy details below when reporting the issue."* — the app **knew**
   it was `subscription_inactive` + "no usable lines" and told the user *"unexpected"*.
   That is the generic-unknown-error string standing in for a fully diagnosed condition.
2. Directly under that banner it still offers **"Create recap" / "Generate recap"** on a
   session with **zero transcript**. Nothing marks the session as empty; the primary CTA
   invites an action that cannot succeed.
3. Transcript tab: bare **"No transcript available"**. No reason, no next action, no
   "audio is safe" reassurance, **no retranscribe affordance**.

Contrast — the *in-recording* Pulse banner was genuinely good
(`shots/02-recording-pulse.png`): *"Live captions need an active Lumen plan. Claim a
free trial or subscribe at lumen.app, then open Settings → Cloud & sync and tap Refresh
plan."* Specific, and it names the next action. **That honesty is destroyed at stop:**
the precise reason is discarded and replaced with "An unexpected problem occurred."
The fix is to carry the known reason into the session view, not to write new copy.

### Item 3 (P0 #5) — recovery IPC is **UNREACHABLE from the product. BLOCKING.**

Static: `retranscribe_meeting` is defined (`ipc/recovery.rs:211`) and registered
(`main.rs:75`, `main.rs:665`), and `meeting_recovery_status` likewise
(`recovery.rs:129`, `main.rs:664`). **Frontend callers: ZERO.**
`grep -rn "retranscribe" apps/desktop/src` → no matches;
`grep -rn "meeting_recovery_status\|meetingRecoveryStatus" apps/desktop/src` → no matches.
Every occurrence in the repo is inside `src-tauri`.

Live confirmation, which is the part that matters: on a real session that has **audio on
disk and zero transcript**, I walked the entire session surface as a user — Recap,
Transcript, Notes, Audio Playback, Video Playback, Export, AI Assistant, Rename, Move to
Trash. **There is no control anywhere that reaches the recovery command.** The owner's
audio is still unreachable from the product; P0 #5's stated goal is not met. The Rust
half is real and the user-facing half does not exist.

---

## LUM-0146 + LUM-0143 verification vs real meeting data (session 4)

Agent: `speaker-identity-engineer`. Method: owner's `~/.lumen/lumen.db` copied
**read-only** via `sqlite3 "file:$HOME/.lumen/lumen.db?mode=ro" ".backup <scratch>/lumen-copy.db"`
(captures the 1.1 MB `-wal`; owner DB never opened read-write, never mutated).
All queries below ran against the copy.

### TARGET 1 — LUM-0146 (persistence speaker budget nulls attributed segments)

#### Baseline reproduced exactly

```sql
SELECT substr(meeting_id,1,8) AS mid, COUNT(*) AS segments,
       SUM(speaker_id IS NULL) AS null_speaker,
       ROUND(100.0*SUM(speaker_id IS NULL)/COUNT(*),2) AS pct_null
FROM transcript_segment
WHERE meeting_id LIKE 'a6ee2513%' OR meeting_id LIKE '0e2e0bee%'
GROUP BY meeting_id;
```
| mid | segments | null_speaker | pct_null |
|---|---:|---:|---:|
| 0e2e0bee (Sentrana) | 459 | 94 | 20.48 |
| a6ee2513 (AI Demo)  | 1002 | 97 | 9.68 |

#### (a) The split — budget vs never-attributed. **QUANTIFIED.**

```sql
SELECT substr(meeting_id,1,8) AS mid, COALESCE(speaker_update_reason,'<NULL reason>') AS reason,
       COUNT(*) AS rows_, ROUND(SUM(end_ms-start_ms)/1000.0,1) AS secs,
       ROUND(AVG(end_ms-start_ms)) AS mean_ms
FROM transcript_segment
WHERE (meeting_id LIKE 'a6ee2513%' OR meeting_id LIKE '0e2e0bee%') AND speaker_id IS NULL
GROUP BY meeting_id, speaker_update_reason;
```
| mid | reason | rows | secs | mean_ms |
|---|---|---:|---:|---:|
| 0e2e0bee | `<NULL reason>` | 58 | 5.3 | 92 |
| 0e2e0bee | `local_first_window` | **36** | **24.9** | 692 |
| a6ee2513 | `<NULL reason>` | 64 | 7.7 | 121 |
| a6ee2513 | `local_first_window` | **33** | **32.0** | 971 |

Control held: `SUM(speaker_id IS NOT NULL AND speaker_update_reason IS NULL)` = **0** in
both meetings (over 905 and 365 attributed rows).

**Why `reason NOT NULL AND speaker_id IS NULL` proves live attribution then loss.**
`local_first_window` is written at exactly two sites, and both write `speaker_id` in the
same statement — `live_transcript_buffer.rs:891-893` and `:1102-1104`. There is no path
that sets the reason without an id. So those 33/36 rows **provably** carried a cluster id
in RAM and lost it at the persistence boundary.

**Answer to the framing "does LUM-0146 fix 9.7% or 0.9%": neither.**

| meeting | null before | null after fix | Δ rows | Δ pp | share of null ROWS | share of null AUDIO |
|---|---:|---:|---:|---:|---:|---:|
| a6ee2513 | 97 / 1002 (9.68%) | 64 / 1002 (6.39%) | 33 | −3.29 pp | 34.0% | **80.6%** (32.0 s of 39.7 s) |
| 0e2e0bee | 94 / 459 (20.48%) | 58 / 459 (12.64%) | 36 | −7.84 pp | 38.3% | **82.4%** (24.9 s of 30.2 s) |

The 64/58 `reason IS NULL` rows are **not touched** by the fix: `t.speaker_id` is `None`,
so the `and_then` at `db/transcript_document.rs:581-589` never runs. Median 92–121 ms /
1 word — the "Yeah." / "Mm-hmm." population that `segmentation.rs::push_turn` discards
below `MIN_TURN_SAMPLES = 19_200`. Correct behaviour, surfaced badly. LUM-0103, not this.

**Budget-binding confirmed independently, two ways.**
1. `SELECT COUNT(*) FROM speaker GROUP BY meeting_id` → **exactly 20** for both meetings,
   the `clamp(2,20)` ceiling at `transcript_document.rs:62-64`. `snapshot_speakers_for_ui_limited`
   returns early untrimmed when `rows.len() <= max_visible` (`live_transcript_buffer.rs:1656-1658`),
   so landing on exactly 20 twice means the trim ran both times.
2. Owner's app log, cluster creations inside each meeting's wall-clock window:
   - `a6ee2513` 20:08:35–20:45:45 in `~/Library/Logs/app.lumen.desktop/lumen.log`:
     `grep "^\[2026-07-28\]\[20:" lumen.log | grep -c "acoustic-first cluster"` → **93**,
     highest label `A93`.
   - `0e2e0bee` 19:02:49–19:22 in `lumen_2026-07-28_20-04-42.log`:
     `grep "^\[2026-07-28\]\[19:" ... | grep -c "acoustic-first cluster"` → **62**, highest `A62`.
   **The LUM-0146 code comment at `transcript_document.rs:471-472` says "74 and 61". That
   is not reproducible.** The measured figures are 93 and 62 — the ticket's numbers, not
   the comment's. The comment should be corrected or its quantity defined (it may mean
   evidence-bearing clusters at flush, which is not observable offline). Everything else
   in that comment block (33/1002, 36/459, 32.0 s, 24.9 s) reproduces exactly.

**Residual not excludable offline:** old code nulled a row iff its cluster was outside
`visible_speaker_ids`, which has two causes — budget eviction, or a genuinely dangling id.
Dangling is a defect-only state, not routine: `merge_inner` (`speaker_engine/mod.rs:1535`)
removes the orphan and `apply_merge_effect` (`live_transcript_buffer.rs:1454-1476`)
reassigns *all* the orphan's segments **and** rewrites the local timeline. So merges do not
leave dangling refs by design. The new code's `dangling_attributions` warn at
`transcript_document.rs:595-602` is the live falsifier — if it never fires on the next real
meeting, budget is the whole story.

#### (b) Does the user see it? **YES it reaches `transcript_segment`. NO the label does not change.**

**Not document-only.** `flush_live_transcript_buffer_with_source` (`db/mod.rs:5808-5813`)
builds the doc then calls `apply_transcript_document_with_rebuild`, which runs
`materialised_view.rs::apply_transcript_document_in_transaction`. That function
**`DELETE FROM transcript_segment` / `DELETE FROM speaker` for the meeting (`:46-53`) and
re-inserts every row straight out of the document (`:63-113`)**, binding `seg.speaker_id`
at `:108`. The relational table the UI reads IS the document. So the budget was never
"only the gzip blob" — it was the authoritative writer of `transcript_segment.speaker_id`.
The fix is real and it does reach the user's data.

**But the rendered string is identical.** After the fix a recovered row points at a cluster
persisted as `match_source = 'provisional'` (`transcript_document.rs:517`).
- `useSpeakers.ts:139-146` maps every provisional speaker id → `UNKNOWN_SPEAKER_LABEL`.
- `speakerDisplay.ts:115-125` `speakerCaptionName`: `if (!speakerId) return UNKNOWN_SPEAKER_LABEL`
  (`:120`) and, for a provisional id, `speakerMap.get(id)` returns that same non-empty
  string and is returned at `:122`. `UNKNOWN_SPEAKER_LABEL = 'Unknown speaker'`
  (`speakerDisplay.ts:13`).

So the 33 + 36 rows go from `NULL → "Unknown speaker"` to `provisional-id → "Unknown speaker"`.
Measured user-visible unattributed population (NULL **or** provisional-owned):

```sql
SELECT substr(t.meeting_id,1,8) mid, COUNT(*) total,
       SUM(t.speaker_id IS NULL OR s.match_source='provisional') renders_unknown,
       ROUND(SUM(CASE WHEN t.speaker_id IS NULL OR s.match_source='provisional'
                      THEN t.end_ms-t.start_ms ELSE 0 END)/1000.0,1) unknown_secs
FROM transcript_segment t LEFT JOIN speaker s ON s.id=t.speaker_id
WHERE t.meeting_id LIKE 'a6ee2513%' OR t.meeting_id LIKE '0e2e0bee%' GROUP BY t.meeting_id;
```
| mid | total | renders "Unknown speaker" | pct | secs |
|---|---:|---:|---:|---:|
| 0e2e0bee | 459 | **148** | 32.24% | 53.3 |
| a6ee2513 | 1002 | **143** | 14.27% | 67.2 |

**These two numbers are unchanged by LUM-0146.** 143 and 148 before, 143 and 148 after.

> **VERDICT — state this plainly to the owner.** LUM-0146 is a genuine data-integrity fix:
> it stops a display policy silently destroying engine output, and it recovers 33 and 36
> rows carrying **80.6% and 82.4% of all null-speaker audio**. It is worth keeping.
> **It does not fix the owner's complaint.** The complaint was "many Unknown Speaker
> lines". After the fix those exact lines still read "Unknown speaker", because
> `provisional` and `NULL` collapse to the same string. What changes is structural, not
> textual: the row now owns a stable, groupable, correctable cluster id instead of NULL,
> and in the virtualized transcript (`shouldVirtualize` at `LiveTranscript.tsx:538`; both
> meetings far exceed the threshold) it can carry a LUM-0134 voice tag — though with
> `voiceTagBudget = maxSpeakers = 20` (`LiveTranscript.tsx:1022-1024`) and ~53 persisted
> speakers, most recovered rows resolve to `'?'` (`useVoiceTags.ts:97`).
>
> Ticket acceptance criterion "the live view and the saved transcript agree on every
> attributed row" was already true for these rows *in label terms* — the live rail applies
> the same provisional exclusion, so they read "Unknown speaker" live too. The ticket's
> narrative "the user watches a line appear with the right name and finds it Unknown
> afterwards" is **not** what these 33/36 rows did.
>
> **To actually close the owner's complaint** the durable label for an evidence-bearing
> provisional cluster has to stop being the shared `Unknown speaker` sentinel — e.g.
> post-meeting render provisional-but-evidence-bearing clusters as `Speaker N` (the
> `match_source='unknown'` treatment, `speakerDisplay.ts:107-108`) once the meeting is
> over and the live-flicker argument for hiding them (LUM-0128/0129) no longer applies.
> That is a separate, UI-side ticket. **Do not close LUM-0146 as "owner-visible fixed".**

**Anti-regression checks that PASS:** `meeting_visible_speaker_count_sql` (`db/mod.rs:890-906`)
excludes `match_source='provisional'`, so the session-list voice count is unchanged.
Named/profile-linked/manual speakers are `protected` before any anonymous slot
(`live_transcript_buffer.rs:1660-1690`), so no identity can be demoted — and the new code
adds a second guard at `transcript_document.rs:508-516`. Provisional speakers carry NULL
`name`, so the `cloud/sync.rs:174` named-speaker PUT gains no new third-party PII.
**One un-analysed side effect:** the `speaker` table now stores ~53 and ~56 rows per meeting
instead of 20, all of which `apply_transcript_document_in_transaction` writes and the
transcript document carries to cloud. Volume only, but nobody measured it.

**Unit tests are green and were run:** `cargo test --bin lumen db::transcript_document`
→ 9 passed, 0 failed, including `live_document_never_nulls_a_row_the_engine_attributed`,
`live_document_preserves_attribution_to_an_evidence_bearing_provisional_cluster`,
`live_speaker_budget_never_demotes_a_named_identity`,
`live_speaker_budget_hides_the_tail_instead_of_deleting_it`.

#### (c) Sentrana's "only 2 of 4 named" — **MEASURED. It is NOT the budget.**

A named or profile-linked cluster is `protected` at `live_transcript_buffer.rs:1663-1670`
and admitted before any anonymous cluster competes for a slot. **The budget can never evict
a named speaker.** So it cannot be the cause. Measured instead:

| mid | label | name | match_source | segs | secs |
|---|---|---|---|---:|---:|
| 0e2e0bee | A8 | Abheek | voice_library | 182 | 403.9 |
| 0e2e0bee | A7 | Imran | voice_library | 124 | 250.8 |
| 0e2e0bee | A4 | Numan | voice_library | **1** | **1.9** |
| a6ee2513 | A1 | Everett | voice_library | 419 | 786.1 |
| a6ee2513 | A3 | Ariful | voice_library | 344 | 691.9 |
| a6ee2513 | A27 | Numan | voice_library | 44 | 104.6 |
| a6ee2513 | A44 | Zawad | voice_library | 38 | 71.0 |

**Correction to the record:** Sentrana named **3**, not 2 — but the third (the owner) holds
one 1.9 s segment, so "2 of 4 usefully attributed" is right in substance.

Cause is recognition/clustering, from the owner's log:

| meeting | voices seeded | `acoustic recognition: … named` events | `unnamed: best cosine` verdicts | clusters created |
|---|---:|---:|---:|---:|
| a6ee2513 | 23 | 4 (Everett, Ariful, Numan, Zawad) | 78 | 93 |
| 0e2e0bee | 23 | 3 (Abheek, Imran, Numan) | 92 | 62 |

Sentrana produced **more** below-floor rejections (92) from **fewer** clusters (62) than the
Demo (78 / 93) — a per-cluster rejection rate of 1.48 vs 0.84. Identical seeding (23),
identical floor (0.55, single-obs 0.60), same vendor, same day. This is a **LUM-0103
recognition-floor / turn-structure problem**, consistent with the ticket's own note that
Sentrana is a rapid-fire standup. LUM-0146 does not address it and must not be credited with it.

**Not measurable offline (do not re-attempt without new instrumentation):** which specific
cluster owned each stripped row — the ids are gone and the RAM buffer with them.
`[speaker-timeline] record span=…​ cluster=…` lines, which would settle it, exist in the log
only for 2026-07-26; **zero** such lines fall inside either 2026-07-28 meeting window.

## IMPLEMENTED by orchestrator — recovery affordance, completing P0 #5 (session 4)

The QA live tester established (evidence tier 1, running app) that `retranscribe_meeting`
and `meeting_recovery_status` had **zero frontend callers** and no control anywhere in the
session surface reached them — so the owner's recoverable audio was unreachable from the
product and P0 #5's stated goal was NOT met. The Rust half was real; the user-facing half
did not exist. **Now built.**

New files:
- `apps/desktop/src/lib/meetingRecovery.ts` — pure, hook-free decision + wording layer
  (`recoveryOffer`, `recoveryBlockedDetail`, `formatAudioSize`), mirroring the
  `captureProgress.ts` split so the state machine is testable without Tauri. Encodes three
  honesty rules: never offer an action that cannot succeed; never conflate "no audio was
  ever saved" with "the audio is gone"; a reprocess always states that it replaces N lines
  and spends plan transcription.
- `apps/desktop/src/lib/meetingRecovery.test.ts` — 14 tests, including the owner's exact
  shapes (0-segment sessions with audio on disk; 05c73275's 1-segment reprocess
  singularisation; the 3.5/4.1/0.3 MB real recording sizes).
- `apps/desktop/src/components/SessionRecoveryAction.tsx` — the control. Self-contained
  status fetch + lifecycle listeners; the recovery run reuses the ordinary summary
  lifecycle so `SessionRecapTab` lights up unchanged.

Wired into `apps/desktop/src/components/LiveTranscript.tsx` at the previously bare
"No transcript available" empty state (the exact surface QA screenshotted as having "no
reason, no next action, no retranscribe affordance").

**Design-token guard caught a real defect during this work** — worth knowing about:
`apps/desktop/src/tokenReferences.test.ts` (LUM-0042) fails the build on any
`var(--lumen-*)` that is not a declared token *and* on any `var(--token, <colour literal>)`
fallback that would mask an undefined token. The first draft invented `--lumen-accent` and
`--lumen-accent-contrast`; both were rejected. The real primary-button idiom is
`linear-gradient(135deg, var(--lumen-accent-from), var(--lumen-accent-via) 52%,
var(--lumen-accent-to))` + `boxShadow: '0 8px 22px -10px var(--lumen-accent-glow)'` +
`text-white` (see `CloudSyncSettingsPanel.tsx:331-344`). Do not invent accent tokens.

**Evidence tier: unit + typecheck + lint only so far.** `vitest --project desktop` →
917 passed / 1 skipped / **0 failed**; `pnpm typecheck` → 14/14; `biome check` clean.
**NOT yet verified in the running app** — handed to the QA live tester for that.

### TARGET 2 — LUM-0143 (assistant false refusals)

#### (d) The owner's 6 questions — recovered from PRIMARY data, not the ticket

```sql
SELECT datetime(created_at/1000,'unixepoch','localtime'), substr(meeting_id,1,8), role,
       substr(replace(content,char(10),' '),1,72)
FROM session_chat_message ORDER BY created_at;   -- on the read-only copy
```
The six asks are `What are the next steps?` ×3 (`0e2e0bee`, 19:42:47/19:42:57/19:43:07),
`What is discussed about Flic?` ×2 (19:50:03/19:56:52), and
`Tell me all discussion points for flutter app in details` (`a6ee2513`, 21:34:07).
**All six are content questions. None is an identity / capability / meta question.**
The sixth reply is verbatim:
`"Capture note: some meeting audio was not processed… \n\n I couldn't verify that answer
against this meeting's transcript…"` — i.e. `INCOMPLETE_CAPTURE_NOTICE` + refusal.

Regression date confirmed independently (classifier prefixes from `classify_assistant_reply`):

| era | assistant rows | verification_failed | abstention | answered |
|---|---:|---:|---:|---:|
| before 2026-07-19 | 14 | **0** | 0 | 14 |
| on/after 2026-07-19 | 18 | **14** | 3 | 1 |

(The ticket says 11/4/1; the three `Not found in this meeting. The generated answer did
not include…` rows classify as `verification_failed` via `LEGACY_UNVERIFIED_NOT_FOUND_PREFIX`
at `session_chat_ai.rs:82-85`, which is why my count is 14/3/1. Same conclusion.)
Two meetings have user asks and **zero** assistant rows — `13a9d9d8` and `c7bf6c59` — the
infrastructure-failure signature, distinct from a refusal. Consistent with session 3.

#### (a) Mechanism — VERIFIED, and it is worse than "compounds"

Old gate retained verbatim under `#[cfg(test)]` at `session_chat_ai.rs:840-845`
(`every_factual_unit_has_evidence`, an `.all()`), exactly as the comment at `:833-839`
claims. Live gate is `filter_units_to_evidence` (`:886-944`) → keep cited units, drop
uncited ones, refuse only when `kept_factual == 0`.

**Measured, not asserted** — baseline arm over the 24 answerable cases, bucketed by the
first reply's unit count:

| first-reply units | baseline refusals |
|---|---|
| 1–3 | **0 / 15 (0%)** |
| 4–6 | 1 / 1 (100%) |
| 7–10 | 6 / 6 (100%) |
| 11+ | 2 / 2 (100%) |

Accepted answers: median **1** factual unit, max 3. Refused answers: min 4, median 8,
max 24. On this corpus the old gate is **not a compounding probability — it is a step
function at 4 units**, i.e. a hard answer-length filter. That is a stronger statement of
the ticket's claim, and it is what makes 100% refusal on broad questions inevitable.

Direct proof of collateral loss: **5 of 9** run-1 refusals and **6 of 9** owner refusals
have `first_dropped_factual == 0` — every *factual* unit was correctly cited, and the only
uncited unit was a lead-in. Verbatim raw reply the old gate discarded whole
(`sen-next-steps`, six perfectly cited bullets):

```
The next steps identified for the team after this call are:

*   Create a Jira ticket for the bulk API implementation and share the link with SID
    today so he can work on it today [02:05-02:12, 02:47].
*   Create a Jira ticket for the status endpoint implementation under the user story
    for Flick [04:00-04:12].
…
```

#### (b) Anti-regression — a MEASURED before/after exists, and I re-scored it independently

**Not "only unit tests".** `#[cfg(test)] mod lum0143_labelled_harness`
(`session_chat_ai.rs:2091-2410`, `#[ignore]`d, env `LUM0143_DB/KEY/CORPUS/OUT/MODEL`) runs
**both guards over the same provider replies**, so the delta is the guard and not model
sampling. Two prior runs are on disk in the session scratchpad
(`results_run1.json` 40 cases, `results_owner.json` 9 cases, with matching corpora).
I re-scored them from scratch rather than trusting any prior summary.

| corpus | arm | false refusal (answerable not shown) | false answer (unanswerable shown) | `not_in_capture` |
|---|---|---|---|---|
| 40 cases / 9 real meetings (24 answerable, 16 unanswerable) | baseline | **9 / 24 = 37.5%** | 0 / 16 | 16 |
| | fixed | **0 / 24 = 0%** | **0 / 16** | 16 (**identical set**) |
| owner's real questions (9 asks) | baseline | **9 / 9 = 100%** | – | 0 |
| | fixed | **0 / 9 = 0%** | – | 0 |

The baseline arm **reproduces the owner's 100% refusal exactly**, and the fixed arm removes
it. The 16 abstention decisions are the *same 16 ids* in both arms — abstention behaviour on
truly-absent facts is unchanged.

**Evidence-anchor check on the 9 newly-shown answers, every convention side by side**
(role rule: never report one tolerance and assert robustness):

| tolerance | 40-case corpus | owner corpus |
|---|---|---|
| exact (0 s) | 8/9 | 5/9 |
| ±15 s | 9/9 | 5/9 |
| ±30 s | 9/9 | 8/9 |
| ±60 s | 9/9 | 9/9 |

**Citation integrity of everything the fixed arm showed:** 217 + 151 = **368 citations
resolved against the meetings' own `transcript_segment` rows; ZERO point at a window with
no transcript text (±12 s).** No fabricated timestamps. Median claim-token overlap with the
cited window 0.33 (40-case) / 0.44 (owner) — paraphrase, as expected.

**Corpus label integrity, verified independently against the DB copy:** every one of the
24 + 9 `answerable` cases carries an `evidence_quote` with **≥80% token recall** against
that meeting's own transcript text. The 16 `unanswerable` cases carry no quote. The labels
are grounded in the owner's real data.

**Structural safety argument (stronger than the corpus).** Every factual unit the new guard
emits passed the *same* `unit_ends_with_valid_citation`. If the old guard accepted, the new
one returns the reply **byte-identical** (`dropped_factual == 0 && !truncated` →
`answer.to_string()`, `:1097-1100`). If the old guard refused, the new one emits a strict
**subset** of units. So no factual unit can now be shown that the old gate would have
rejected. The only genuinely new content classes are three:

| new uncited surface | rule | **measured across the 33 shown answers** |
|---|---|---|
| lead-in ending in `:` | `is_lead_in_unit` `:859-865`, ≤120 chars, held pending until a cited unit follows | **13 emitted; 13 of 33 shown answers (39%) carry ≥1** |
| `**bold**` pseudo-header | `is_emphasis_pseudo_header` `:743-756` | **0 emitted** — latent, not active |
| mandated identity reply | `is_mandated_identity_reply` `:762-769`, byte-exact, only when `total_factual == 0` (`:933`) | 0 emitted |

> **The lead-in is the real, measured cost of the trade.** Most are innocuous framing
> ("Key points discussed include:"), but one is an uncited attribution to a named person:
> **`"Abheek listed the following items in priority order:"`** (`441-priority-items`).
> Also `"The next steps identified for the team after this call are:"` asserts that these
> *are* the next steps. These are shown to the user with no citation. That is the honest
> answer to "what does loosening the gate cost".
>
> **The `**bold**` rule is a latent hole the unit test does not cover.**
> `is_emphasis_pseudo_header` rejects inner text containing `.`, so `**Mina owns the launch.**`
> is correctly refused — and the test at `:1846-1857` only tests that form. But
> **`**Mina owns the launch**` (no period) passes as scaffolding** and rides along whenever
> any other unit is cited. Unfired in 33 real answers, but unguarded.

**Weaknesses of this evidence — state these, do not let them be dropped:**
1. **All 16 `unanswerable` cases produced `not_in_capture` in BOTH arms.** The *model*
   abstained; the guard was never load-bearing. So the corpus **does not test the new
   guard's hallucination protection at all**. "0% false answers" is a fact about
   `gemini-2.5-flash-lite` on this corpus, not a demonstration that the new guard catches a
   hallucinated answer. **What would settle it: 20–30 adversarial unanswerable cases
   engineered so the model is likely to attempt an answer** (leading premises, plausible-
   but-absent entities, questions about a topic adjacent to one really discussed).
2. The corpus is **self-labelled** by an agent from the same transcripts, not by an
   independent annotator. The quote-recall check mitigates this; it does not remove it.
3. Results were produced 2026-07-28 23:53 against a slightly earlier revision;
   `session_chat_ai.rs` was edited again at **2026-07-29 03:15:37**. I verified that edit is
   **inert for this corpus**: zero of the 49 replies contain the mandated identity sentence,
   and the edit only adds the `mandated_reply_stands_alone` escape.
4. The harness scores every case under `TranscriptCoverage::NotKnownIncomplete`, while the
   owner's `a6ee2513` ask ran under `KnownIncomplete`. Harmless — `with_capture_notice`
   wraps the guard's output, it does not change the verdict — but it is a difference.

#### Reply to the peer's three questions

**1. Is there a meta-question bypass, and does it exist in the code?**
Partly, and it is brittle.
- **The failing test the peer saw now PASSES.** I ran `cargo test --bin lumen session_chat_ai`
  → **31 passed, 0 failed, 1 ignored**, including
  `the_mandated_identity_reply_survives_its_own_guard`. `session_chat_ai.rs` mtime is
  **2026-07-29 03:15:37**, i.e. it was edited after the peer's run. The fix is the
  `mandated_reply_stands_alone` block at `:921-938`.
- **HARD RULE 2 (identity)** is exempted, but **byte-exactly**: `is_mandated_identity_reply`
  strips a 232-character constant and only allows the app name to vary
  (`:762-769`, `IDENTITY_REPLY_HEAD/TAIL` `:41-42`). Any model deviation — one extra
  sentence, a bulleted capability list — falls through to the refusal.
- **HARD RULE 3 (off-topic redirect, prompt line `:305`) has NO exemption and is STILL
  REFUSED.** The prompt orders a *free-form* redirect ("briefly acknowledge and redirect");
  that unit is not `#`, not a pleasantry, not `**bold**`, not the exact identity sentence,
  and carries no citation → `kept_factual == 0` → `UNVERIFIED_ASSISTANT_REPLY`. The prompt
  and the guard still contradict each other on rule 3. This is fix-order item 3, still open.
- **Primary evidence this class is real, from the owner's own history:**
  `2026-05-23 14:02:16` "What should I answer?" → the assistant returned **the exact
  mandated identity reply** (so rule 2 fires on questions far beyond "who are you"), and
  `2026-06-14 02:26:21` "What should I say?" → `"I can't provide advice or suggest what you
  should say. My …"` — a free-form rule-3 redirect that **today's guard would replace with
  the refusal**. Both predate the 2026-07-19 regression.

**2. Do the owner's 6 failing questions include the meta class?** **No — all six are content
questions** (see (d) above). The meta class is a **separate live defect**, not the one the
owner hit. Fixing rule 3 will not move the 6/6 number; fixing the per-unit filter already does.

**3. Independent verdict on the per-unit filter.**
> **It works, it is measured, and the measurement is the strongest tier this project has
> produced for the assistant.** False refusal 37.5% → 0% on 24 labelled answerable cases
> across 9 real meetings, and 100% → 0% on the owner's own six questions, with the
> abstention set byte-identical and zero fabricated citations across 368 checked. Keep it.
>
> **The cost is real but small and bounded:** 13 uncited lead-in lines across 33 shown
> answers, one of which attributes a list to a named colleague without evidence. That is
> the trade, and it should be closed rather than accepted.
>
> **The evidence does NOT establish** that the new gate catches a hallucinated answer,
> because the model never attempted one in this corpus. Do not claim it does.

#### Two P0 fix-order items are NOT implemented on the path the owner actually uses

| item | state | evidence |
|---|---|---|
| 1 — return `finish_reason` through `proxyAi` | **NOT DONE** | `grep -n finish_reason apps/api/src/providers/llm.ts` → **zero hits**. `proxy_chat` returns `Result<String, String>` (`cloud/api_client.rs:540`). The **managed** branch calls `guard_assistant_reply(reply, source_max_s)` at `session_chat_ai.rs:418` and `:436` with `finish_reason = None`, so `truncated` is permanently false there. Only the BYO branch passes it (`:506`, `:530`). |
| 2b — raise `CHAT_MAX_TOKENS` | **HALF DONE** | Desktop/BYO raised to **2_048** (`session_chat_ai.rs:29`); the **server is still 1_024** (`apps/api/src/app.ts:182`, applied `:2718`). The owner runs managed mode, so his ceiling did not move. |
| 4 — stop poisoning history | **DONE** | `ipc/session_chat.rs:107-125` drops each verification failure together with the question that produced it; true `Not found in this meeting.` answers are kept. |

**Consequence:** on the owner's own path a 1_024-token truncation is still counted as a
grounding failure and the new `TRUNCATED_ANSWER_NOTICE` branch can never fire. The per-unit
filter masks most of this (a truncated answer still has cited units to keep), which is
probably why the owner corpus scores 9/9 — but the observability item the ticket calls P0
is genuinely absent.

#### Proposed diffs (NOT applied — production source untouched)

- **D1 `session_chat_ai.rs:743-756`** — close the latent `**bold claim**` hole. Either
  require the inner text to be ≤6 words with no `,`/`;`, or (better, mirrors the lead-in
  discipline) hold a pseudo-header pending and emit it only when a cited unit follows.
  Add a test for `**Mina owns the launch**` *without* a period — the existing test at
  `:1846-1857` only covers the period form.
- **D2 `session_chat_ai.rs:859-865`** — the measured hole. Reject a lead-in that contains a
  token matching any `speaker.name` for this meeting (deterministic, cheap, kills
  `"Abheek listed the following items…"`); or require the lead-in to be ≤60 chars, which
  drops the three long assertive ones and keeps `"Key points discussed include:"`.
- **D3 prompt `:305` + `is_scaffolding_unit` `:773-784`** — reconcile HARD RULE 3 the same
  way rule 2 was: make the prompt mandate an **exact** redirect sentence, exempt exactly
  that constant, and honour the exemption only when `total_factual == 0`. Do **not** add a
  fuzzy "looks like a redirect" heuristic — that would be an unbounded uncited surface.
- **D4 `apps/api/src/providers/llm.ts:154,158` + `proxy_chat`** — plumb `finish_reason` so
  the managed path can call `guard_assistant_reply_with_stop`; raise
  `apps/api/src/app.ts:182` `CHAT_MAX_TOKENS` to match the desktop 2_048.
- **D5 `db/transcript_document.rs:471-472`** — correct "74 and 61 live clusters" to the
  measured **93 and 62** (see TARGET 1), or state which quantity 74/61 refers to.

#### Run instructions for the next session (the harness is the asset here)

```
LUM0143_DB=<read-only copy of lumen.db, text already decoded>  \
LUM0143_KEY=<gateway key>  LUM0143_CORPUS=<cases.json>  LUM0143_OUT=<out.json> \
cargo test --bin lumen lum0143_false_refusal_and_false_answer_rates -- --ignored --nocapture
```
It refuses to score `LZ1:`-compressed segment text (`:2132-2135`), so decode the copy first.
**Next measurement that would actually add information: an adversarial unanswerable corpus.**
Repeating the current corpus adds nothing — both arms already agree on all 16 abstentions.

## FIXED by orchestrator — the two P0 regressions this round introduced (session 4)

The adversarial verifier landed 3 of 10 attacks, two of them P0 **regressions created by
this round's own LUM-0090 work**. Both are now fixed. Its other seven attacks failed to
break the kickoff logic — do not re-attack A1–A4.

### 1. P0 — the unconditional stop bound was deleted. RESTORED.
At HEAD, `receive_loop` armed its 15 s drain deadline on `stop_signal`, so `stream_once`'s
`select!` cancelled a socket-blocked send: Stop was bounded at ≈15.25 s **whatever the
socket did**. Resequencing the `<fin>` barrier onto `finalize_sent` (correct in itself, and
the actual LUM-0090 fix) deleted that escape hatch — and `finalize_sent.send(true)` was the
*last* statement of `flush_and_finalize`, whose four awaits (`feed`/`feed`/`send`/`flush`)
have no timeout. One wedged write ⇒ barrier never armed ⇒ **neither select arm can ever
complete** ⇒ `stop_and_join` blocks on `h.join()` forever ⇒ `active_backend` never cleared
⇒ **every later recording refused for the life of the process**. Strictly worse than the
15 s trap it replaced, and user-identical to the owner's original report.

**Fix** (`transcription/soniox.rs`): split the drain into `drain_then_finalize` and wrap the
whole sequence in `tokio::time::timeout(stop_flush_budget(...))`. `finalize_sent.send(true)`
now runs on **every** path including the wedged one; a wedge marks the stream incomplete
(`soniox_stop_flush_wedged`), logs at error, and accounts the undelivered audio. Also
removes the deadline-`break`-after-`try_drain_chunk` that silently ate one already-drained
100 ms chunk.

### 2. P0 — the 25 s kickoff retry budget was under-sized by 200 ms. NOW DERIVED.
Sequencing made the worst case the **sum**, not the max: 200 ms stop bridge +
`MAX_STOP_FLUSH_MS` 10_000 + `FINAL_DRAIN_MS` 15_000 + 250 ms recv margin. The budget was a
25_000 literal whose last attempt lands at 24_500, so the retry gave up *before* the slot
could be released — the trap returned, loud instead of silent, but still a dead session.
The tree's own guard test passed because it **hand-mirrored** `SONIOX_FINAL_DRAIN_MS =
15_000`, modelling a stop path that no longer existed.

**Fix:** new `pub(crate) soniox::WORST_CASE_STOP_HOLD_MS` (= `MAX_STOP_FLUSH_MS +
FINAL_DRAIN_MS + DRAIN_RECV_MARGIN_MS`) and `KICKOFF_RETRY_BUDGET_MS` **derived** from it
plus the bridge poll plus 6 s teardown headroom (= 31_450 ms, 62 attempts). The mirrored
test constants are deleted and imported instead; the two remaining test expectations are
computed from the constants rather than pinned to literals. A `const _: () = assert!(...)`
makes the ordering a **compile-time** guarantee.

### 3. P1 — `dropped_audio_ms` under-reported loss. FIXED.
`live_transcript_buffer.rs` used `.max()`, so a meeting shedding 2 s twenty times reported
2 s, not 40 s. Now `saturating_add`. **Every historical `dropped_audio_ms` in a persisted
transcript document is therefore a lower bound of unknown tightness** — do not read old
values as totals.

### 4. The failing ring test was a HARNESS defect. Confirmed, then fixed — and the
### load-bearing number is now measured for the first time.
The verifier's exclusion proof stands: the feeder cannot exceed realtime and stops at
t=10 s, so post-start production ≤10.00 s; an unclamped ring would have to peak *above*
30.02 s. The observed 30.02 s is exactly the 30 s preload (`PRELOAD_SECONDS`, pushed at
`:1316` *before* the stream is polled at `:1373`) plus one 20 ms tick. Same class as the
retracted "20 clusters for 4 speakers": a harness constant read as a measurement.

**Fix:** the sampler now records an all-time peak (reporting only) **and** a steady-state
peak after a 1.5 s settle window; the assertion moved onto steady state. Loss-accounting
assertions moved **before** the peak assertion so a peak regression stops hiding them, and
a new sanity assertion fails if the preload never landed (otherwise the test could pass
trivially).

**Measured, `cargo test uplink_replay -- --nocapture`:**
```
[replay] all-time peak 30.02s (incl. 30s preload) | steady-state peak 0.10s |
dropped 28.02s | vendor consumed 10.00s | lines 5 | state incomplete | evidence peak Some(2000)ms
```
**Steady-state peak 0.10 s** — one frame. The ring converges from 30 s and stays there, so
the bound clamps hard. The verifier recorded this number as "the load-bearing number and it
is currently unmeasured"; it is now measured. Note this does NOT settle the producer-side
concern: `MAX_FRAMES_PER_WAKE` bounds feed *count*, not duration, so a single blocked write
can still grow the ring between wakes. That is a real structural gap and the mock vendor
always drains, so this replay cannot exercise it.

### ⚠ HARNESS TRAP that cost this session ~40 minutes — fix or document it

`apps/desktop/.env` contains **`LUMEN_API_URL`** and **`LUMEN_ENTITLEMENT_PUBLIC_KEY`**, and
`main.rs:151-161` loads it with **`dotenvy::from_path_override`** (`main.rs:159`, the
`(crate_dir.join("../.env"), true)` entry — `true` = override). That means it
**overwrites values the operator exported in the shell**, unlike `~/.lumen/.env` and the
repo-root `.env`, which use non-overriding `from_path`. Consequences, both hit live:

1. The committed `LUMEN_ENTITLEMENT_PUBLIC_KEY` has **no matching private key anywhere in
   the repo** (`grep -c LUMEN_SIGNING_PRIVATE_KEY` on `.env` and `apps/api/.env` → 0), and
   a locally-run API mints a *random* signer at boot (`server.ts:32`,
   `generateSignerKeys()`). So the desktop can **never** verify a locally-run API's signed
   entitlement → `verify_entitlement` fails → `live_block_reason` returns
   `subscription_inactive` → **live captions can never start under the replay harness**.
   Observed exactly: `[cloud] managed config refresh before recording failed: config
   signature invalid`, then `[recording] live captions blocked: subscription_inactive`,
   while `/me/entitlements` was simultaneously returning a valid `trialing` snapshot.
2. It also makes **BYO mode unreachable** from the harness: `cloud_platform_configured()`
   is `api_base_url().is_some()` (`cloud/api_client.rs:117-118`), and the override
   re-sets `LUMEN_API_URL` even after the operator unsets it, so the BYO branch in
   `kick_off_speechmatics` (`ipc/transcription.rs:548`) is never taken.

**Working escape (used here):** `public_key_pem_from_env` (`cloud/entitlements.rs:56-67`)
checks **`option_env!` (compile-time) FIRST**, which outranks the dotenv override. So:
`LUMEN_ENTITLEMENT_PUBLIC_KEY="$(cat qa-public.pem)" cargo build`, and give the API the
matching private key via `LUMEN_SIGNING_PRIVATE_KEY`. After that the cache file
`cloud_platform_cache.json` appears in the QA root and captions start.
**NOTE for the owner: `target/debug/lumen` currently carries a QA-only entitlement public
key baked in. Rebuild without that env var to restore normal behaviour.**

**Second harness trap:** synthetic `CGEvent` clicks are silently ignored unless the lumen
process is **frontmost** — not merely raised. Several clicks no-op'd (the button even
showed its hover state) until `System Events → set frontmost to true` was issued and
*verified*. Also: `screencapture -l <id>` of a window that is behind another window still
captures correctly, but *clicks* at those coordinates hit whatever is on top — the click
analogue of the region-capture hazard.

### Item 1 (P0 #1) — kickoff retry: backend fix present; **the UI is NOT silent**

**The specific worry — "nothing listens for `live-captions-kickoff-state`" — is FALSE.**
- Emitter: `ipc/transcription.rs:157` (const), emitted at `:339, :398, :420, :441, :466,
  :485, :499` with `status ∈ waiting|started|failed|abandoned|not_configured`.
- Listener: **`apps/desktop/src/hooks/useRecording.ts:405-416`** →
  `setLiveCaptionsKickoffState` (`:264-275`), which sets
  `liveCaptionsWarning: payload.status === 'waiting' ? payload.message : null`.
- Render: **`apps/desktop/src/windows/Pulse.tsx:707-708`**
  (`<PulsePlanNotice message={liveCaptionsWarning} onDismiss={…} />`) and
  `apps/desktop/src/pages/SessionDetail.tsx:790-800`.

**This is verified on screen, not just by reading code.** The sibling event
`live-captions-blocked` writes the *same* `liveCaptionsWarning` field and renders through
the *same* `PulsePlanNotice` component — and I photographed that banner rendering in the
running app (`shots/02-recording-pulse.png`). The waiting message
("Finishing the previous session — live captions will start in a moment.",
`ipc/transcription.rs:406`) therefore has a working, proven render path.

**Live stop→restart, Speechmatics (measured):** stop click at epoch 1785274664.934,
recording window gone 0.60 s later, **new session started 1.35 s after stop**
(1785274666.283). Result: session B kicked off normally — `[speechmatics] lossless uplink
backlog: 2.10s retained` at 03:37:48 — with **zero** `refused` / `waiting` / `GAVE UP`
lines. So under the **Speechmatics** path the slot is released in well under a second and
the retry trap does not arise at all.

**Not yet reproduced: the Soniox 15 s hold**, which is the vendor in the owner's actual
incident (`degradation_signals: ["soniox_finalize_timeout"]`). Managed routing serves the
vendor, so I switched it server-side:
`PUT /admin/routing-policy` (bare policy object, **not** `{policy:…}` — the wrapped form
returns `400 invalid routing policy`) with `stt.live.primaryVendorId = "soniox"` →
`{"ok":true,…"fromVendorId":"speechmatics","toVendorId":"soniox"}`. Test of the Soniox
stop/restart path follows below.

### Item 2 — latency: two on-screen samples, NOT a distribution (sample size 2)

Measured the honest way — recording timer vs newest caption timestamp in the same
window-id screenshot, Speechmatics, 90 s fixture:

| wall elapsed | newest caption ts | lag |
|---|---|---|
| 00:42 (`shots/05-live-captions-working.png`) | 00:18 | **≈24 s** |
| 02:37 (`shots/07-pulse-before-stop.png`) | 01:27 | audio had ended at 01:30, so this is end-of-content, **not** a 70 s lag — do not quote it as one |

**I am not reporting a median or a peak: n=2 is not a distribution and this project has
already been burned by over-claiming from thin samples.** What is solid: **the first
sample shows ~24 s of caption lag on a clean machine, isolated profile, single 90 s clip,
no competing load** — the same order as the LUM-0090 complaint, so the defect is NOT
resolved to "fast" by these changes. Also observed at session start, every run:
`[speechmatics] lossless uplink backlog: 2.10s retained; skip-to-live is disabled`.
**Method note for whoever finishes this:** `transcript_segment` rows are **not** written
during recording (polled: 0 rows at 3 samples across 24 s while captions were visibly
streaming); they are bulk-written at stop, so `created_at` CANNOT be used to measure live
latency. Screen sampling is the only valid method. Session A persisted **178 segments
spanning 0→90,040 ms**, i.e. the full clip — so this is latency, not loss.

**Also measured (handoff listed it as unmeasured):** for the trial plan the control plane
returns **`concurrencyLimit: 1`** (`GET /me/entitlements`). All the LUM-0144 TTL
arithmetic that depended on this value can now use 1 for a trial account.

### Item 1 (P0 #1) — VERDICT after the post-03:11 rebuild: **retry trap does not reproduce; UI is honest**

Rebuilt at 03:35 to pick up the newer `soniox.rs` / `ipc/transcription.rs` changes
(confirmed present: `strings target/debug/lumen | grep soniox_stop_flush_wedged` → hit).

Forced the vendor to **Soniox** — the vendor in the owner's actual incident — because
managed routing, not local config, decides it:
`PUT /admin/routing-policy` with the **bare** policy object (the `{policy:…}` wrapper is
rejected `400 invalid routing policy`), setting `stt.live.primaryVendorId="soniox"` and
clearing the `bn` language selector. Confirmed on screen: the Pulse header read
**`SONIOX`** (`shots/10-soniox-session.png`).

**Measured stop→restart, Soniox** (`qa/p0-1-test.sh`):
- stop click `1785274894.529` → recording window gone `1785274895.111` (**0.58 s**)
- **new session started `1785274895.861` = 1.33 s after stop**
- Log across the whole window: **zero** `refused`, `waiting`, `retrying`, `GAVE UP`.
- Session B transcribed successfully — at t+1 s the Pulse already showed `SONIOX` and
  *"Listening… Captions appear after a few seconds of speech."*
  (`shots/p01-01-crop.png`); by 01:19 it was streaming captions
  (`shots/11-crop.png`). Persisted meetings confirm it: `7d8fac9a` 178 s/178 segments,
  `a3b2b4a2` 42 s/9 segments, and B continued live.

**So: pressing Record again immediately after a stop now works, on both vendors.** The
15 s silent refusal did not occur. I could **not** induce the `waiting` branch at all —
the slot is released in well under a second — so the retry loop's *user-facing* copy is
still unexercised in a live run. That is a partial result and I am naming it: the trap is
gone, but the retry banner itself has not been seen on screen.

**However the banner is NOT unreachable, and "nothing listens" is disproven** — see the
listener/render chain above, plus the on-screen proof that the identical
`liveCaptionsWarning` → `PulsePlanNotice` path renders (`shots/02-recording-pulse.png`).

**Latency instrumentation discovered (better than screen-sampling).**
`live_transcript_buffer.rs` logs, above `ARRIVAL_LAG_WARN_MS = 2_000` (`:35`, gate at `:458`):
```
[live-final] end-to-end 5.0s = uplink 0.1s + vendor 4.9s
  (capture 36620ms / sent 36600ms / final 31620ms) — dominant link: VENDOR
```
Distribution over **n=6** such lines (Soniox; **censored — only ≥2.0 s is logged**, so the
true median is ≤ these values):

| metric | min | median | max |
|---|---:|---:|---:|
| end-to-end | 4.90 s | **5.00 s** | 5.00 s |
| uplink | 0.00 s | **0.10 s** | 0.10 s |
| vendor | 4.80 s | **4.90 s** | 5.00 s |
| capture − sent | 20 ms | 80 ms | 80 ms |

**This is the single most important number in this report.** The original LUM-0090
mechanism was *uplink starvation* — the tap advancing at ~1/5 real time on an unbounded
ring. It is **gone**: `sent` now tracks `capture` to within **20–80 ms**, and uplink
contributes **0.0–0.1 s** of a ~5 s total. The residual ~4.9 s is **vendor-side
finalization**, which the app itself correctly attributes (`dominant link: VENDOR`).
**Do not quote "median 74.6 s / peak 167.2 s" as current** — but equally, do not quote
5.0 s as a median, because the sample is censored at 2 s and n=6.

### Item 3 follow-up — the new recovery UI: **works, and it exposed a REAL backend defect**

Verified live on `3a294916` (`done`, 67,451 ms, audio saved, 0 segments).

1. **The control appears** (`shots/14-crop.png`), on the Transcript tab, in the formerly
   bare empty state: *"No transcript available / The audio for this session was saved
   (6.2 MB) and can still be transcribed."* + button **"Transcribe from saved audio"**.
   Copy matches reality, names the size, no confirmation step. Good.
2. **Pressed it.** In-progress copy: *"Transcribing from the saved audio. This can take a
   few minutes."* (`shots/15-crop.png`).
3. **`retranscribe_meeting` really is invoked** — proven by the desktop log:
   `[lumen::ipc::recovery] retranscribe failed for 3a294916-…: batch proxy http 500`.
   So the wiring is real; **P0 #5's UI gap is closed.**
4. **It then failed — and NOT because of my QA environment.** The Lumen API's own log:
   ```
   POST /transcribe/batch → 500 (11,377 ms)
   Speechmatics batch submit failed: 422 {"code":602,"message":"config in formData is required"}
     at HttpSpeechmaticsBatchTranscriber.transcribe (apps/api/src/providers/batch.ts:106)
   ```
   The request reached **the real Speechmatics API** with a real key and was rejected for
   a **malformed multipart body**. `batch.ts:93-98` does set `config`, but via
   `form.set('config', new Blob([...], {type:'application/json'}))` — serialized as a
   *file* part (`filename="blob"`), which Speechmatics rejects; it wants `config` as a
   form field. **This is a production defect on the batch path**, which is exactly what
   both P0 #5 recovery *and* automatic post-meeting batch depend on. It is not auth, not
   quota, not my harness.
   **`apps/api/src/providers/batch.test.ts` DOES NOT EXIST** — this path has zero test
   coverage, which is why unit-green never caught it. **Recommend a new P0 ticket.**
5. **Failure copy the user sees:** *"Transcribing from audio did not finish. See the Recap
   tab for details."* (`shots/16-crop.png`), button still present for retry. Reasonable —
   **except** it points at the Recap tab, which (Item 4) only says *"An unexpected problem
   occurred."* So the user is redirected to a dead end. The specific reason is never shown.
6. **Placement — yes, it belongs on Recap too.** The Recap tab is the default landing tab
   and is the more dishonest of the two: generic banner + a "Create recap" CTA that cannot
   succeed on a zero-transcript session. It should show the same recovery affordance, and
   the "Create recap" CTA should be suppressed until a transcript exists.
7. **Accessibility — NOT fully verified.** I confirmed the states render and change text,
   but I did **not** run VoiceOver and did **not** confirm keyboard reachability or that
   the `<output aria-live="polite">` is actually announced. Reporting that as untested
   rather than passing it.

### Also observed
- Meetings list gives **no indication** that a session is empty — `Session-260728-2116-ZGVZ`
  shows `Done`, `1:07`, identical to healthy sessions (`shots/13-crop.png`). A user cannot
  tell which recordings failed without opening each one.
- Vendor indicator works correctly (`SPEECHMATICS`, `SONIOX` on screen) — the
  **"Vendor: Unknown"** report means genuinely *no vendor session exists*, as the earlier
  analysis said. Not reproduced this session.
- Soniox emits far fewer rows than Speechmatics for comparable audio: **9 segments / 42 s**
  vs **55 segments / 30 s**. Consistent with the handoff's ~58-62% coverage note.
- `[speechmatics] lossless uplink backlog: 2.10s retained; skip-to-live is disabled`
  appears at the start of **every** Speechmatics session — benign at 2.1 s, but it is the
  same message that reached 35.00 s in the incident.

### What I did NOT verify (do not assume these)
- The `waiting`/`failed`/`abandoned` kickoff banners on screen — could not induce the wait.
- Any Soniox stop-path *wedge* (`soniox_stop_flush_wedged`); no hang occurred, so the new
  unconditional timeout was never exercised. "Stopping can no longer hang" is **untested**.
- Screen-reader announcement / keyboard reachability of the recovery control.
- A real latency *distribution* — the instrumentation is censored at 2 s and n=6.
- Anything about the owner's real data. `~/.lumen/lumen.db` was never opened by the app or
  by me; mtime unchanged throughout.

### Cleanup state at end of this QA session
- `target/debug/lumen` **rebuilt WITHOUT** the QA entitlement key — verified
  (`strings … | grep -c <qa key>` → **0**). The owner's debug build is back to normal; to
  re-enable the harness, rebuild with `LUMEN_ENTITLEMENT_PUBLIC_KEY=$(cat qa-public.pem)`.
- `~/.lumen/lumen.db` mtime **still Jul 28 22:33** — never opened by the app or by me.
  All QA state lives in the scratchpad QA root and dies with it.
- QA app + QA API stopped. The vite dev server on :1420 was left running.
- The Soniox routing override lived only in the API's **in-memory** store and is gone with
  the process; nothing persistent was changed anywhere.
- **No git state-changing command was run at any point.**
# W5 — LUM-0148 plaintext meeting audio (staff-engineer / security-privacy)

Session 5, 2026-07-29. Agent owns `crypto/mod.rs`, `audio/mod.rs`, `main.rs` only.

---

## ⚠ FINDING 1 — THE BRIEF UNDERSTATES THE EXPOSURE BY 447x

**Evidence tier 1 — measured on the owner's real machine, read-only, nothing modified.**

The brief and the ticket both quote **5 plaintext WAVs / 18.0 MiB** under
`~/.lumen/recordings/`. That number is correct but it is **not the exposure**.
The dominant leak is a directory neither the brief nor LUM-0148 mentions:

### `~/.lumen/tmp/` — the decrypt cache

| | |
|---|---|
| plaintext `.wav` files | **123** |
| total bytes | **8,454,662,052 B = 8,063.0 MiB = 7.9 GiB** |
| permissions | **`-rw-r--r--` (0644) — 123 of 123, no exceptions** |
| distinct meetings represented | **73** |
| oldest | **2026-07-20 22:30** (9 days resident) |
| newest | **2026-07-29** (7 files today) |
| verified content | `RIFF....WAVE` magic on samples — real decrypted meeting audio |

Duplication is severe because the filename carries a fresh UUID per decrypt:
one meeting (`570d8855…`) has **10 separate full decrypted copies**. The owner's
real "AI Assistant Demo Review" (`a6ee2513…`, cited throughout the handoff) has
**3 copies at 212,663,084 B each**. `4150985d…` has **2 copies at 853,351,724 B
each** — 1.6 GiB of one meeting.

### Mechanism (read in full, not inferred)

`crypto/mod.rs:305-317` `decrypt_to_temp` → `decrypt_file_with_progress`
→ **`crypto/mod.rs:450 std::fs::File::create(dst)`**. `File::create` uses the
process umask (0022 here → 0644) and there is **no `restrict_permissions_0600`
call on the decrypt output at all** — unlike the `.enc` path, which does get one
at `:190`.

The doc comment at `crypto/mod.rs:311` states the policy explicitly:
> *"Old files are left on disk until optional cleanup later."*

The "optional cleanup later" was never written. `grep -rn "lumen.*tmp" src/` finds
no reaper. Callers are in-app playback and post-meeting batch STT, so this fills
on **normal successful use** — it is not a crash artifact.

**Consequence: the AES-256-GCM encryption at rest is defeated in practice.**
7.9 GiB of world-readable plaintext meeting audio sits permanently beside a
0600 key, versus 18.0 MiB of crash orphans. If you fix only what the ticket says,
you fix 0.2% of the problem by volume.

Retained honesty note: 0644 vs 0600 defends only against *other local UIDs* and
group members. Any process running as the owner reads either. The realistic
vectors are `$HOME`-indexing backup/sync agents (Time Machine, Dropbox, iCloud
Drive, Spotlight importers) and shared/managed machines — and those apply with
full force to 7.9 GiB.

---

## Baseline measurements (read-only, owner's machine, 2026-07-29)

### `~/.lumen/recordings/` — crash orphans (matches the prior round exactly)

```
-rw-r--r--  335872 2026-07-26 04:56 recordings/cc54d43d-…/1785020203.wav
-rw-r--r--  729088 2026-07-28 20:04 recordings/548df061-…/1785247454.wav
-rw-r--r-- 4997120 2026-07-26 04:56 recordings/bc43d4f9-…/1785020114.wav
-rw-r--r-- 6504448 2026-07-28 20:03 recordings/42e7f1ae-…/1785247372.wav
-rw-r--r-- 6324224 2026-07-26 05:08 recordings/36334b9a-…/1785020855.wav
```
5 files / 18,890,752 B (18.0 MiB) / all 0644. 20 `.wav.enc` alongside.
Prior round's figure **reproduced unchanged** — nothing has swept them.

### `~/.lumen` DB family — item 7 claim TESTED

```
-rw-r--r--  66162688 Jul 28 22:33 lumen.db
-rw-r--r--     32768 Jul 29 04:22 lumen.db-shm
-rw-r--r--   1149512 Jul 28 22:33 lumen.db-wal
-rw-r--r--  15749120 May 18 01:00 lumen.db.bak-20260518-010059
-rw-r--r--   8355840 May 18 01:04 lumen.db.bak-20260518-010400-before-transcript-doc-wipe
-rw-r--r--    765952 May 21 01:19 lumen.db.legacy-1779310709.sqlite.bak
-rw-r--r--   8032256 May 23 02:49 lumen.db.legacy-1779483568.sqlite.bak
-rw-------        32 May  5 17:48 dev.key            ← correct
-rw-r--r--       876 Jul 19 02:37 .env               ← vendor keys, 0644
-rw-r--r--      1569 Jul 28 20:04 config.json
```

**The `restrict_local_db_permissions` claim does NOT hold on disk.** Note
`lumen.db-shm` has mtime **Jul 29 04:22** — i.e. a process touched the DB
*today*, after the code landed, and the mode is still 0644. Two readings, and I
cannot yet distinguish them: (a) the toucher was a stale binary, (b) the chmod
runs but something recreates the sidecars. The `-shm`/`-wal` are recreated by
SQLite on each open, so a chmod done once at open can be undone; that is the
failure mode "a naive fix will miss" the brief warned about.

Also **not previously reported: `~/.lumen/.env` is 0644 and contains vendor
credentials.** Not in my file-ownership set to fix; flagged for the orchestrator.

## W3 — LUM-0152 empty/degraded session state (ux-reviewer, session 5, 2026-07-29)

Agent: `ux-reviewer` (W3). Task: the app knows why a session produced no transcript
and shows "An unexpected problem occurred" anyway.

### Trace — where the known reason is lost (read-only, file:line)

Three separate discards, in order along the path:

1. **`subscription_inactive` is emitted as an event and never stored.**
   `ipc/transcription.rs:28-47` `emit_live_captions_kickoff_failure` logs
   `[recording] live captions blocked: {reason}` and emits `live-captions-blocked`
   with `{meetingId, reason, message}`. The only listener is
   `hooks/useRecording.ts:393` → `liveCaptionsWarning`, which is **live-session
   state in the recording store**. It is rendered by `windows/Pulse.tsx:707` and by
   `SessionDetail.tsx:790-800` **gated on `isLive`** (`EchoTab`:`if (!isLive) return null`
   at `:794`). At stop the recording store is torn down and the reason is gone.
   Nothing writes it to SQLite, to the transcript document, or to disk.

2. **The stream evidence that *could* have carried it is not written at zero
   segments.** `db/transcript_document.rs:537`:
   ```rust
   if speakers.is_empty() && segments.is_empty() { return Ok(None); }
   ```
   `db/mod.rs:5808-5812` then returns `Ok(())` without writing anything. So
   `completion_state` / `completion_barrier` / `degradation_signals`
   (`live_transcript_buffer.rs:51-55`) — the three fields the mandate told me to
   check first — are **discarded exactly in the case that needs them**. This is
   fix-mandate item 9, confirmed by reading, not assumed.
   Note they would not have carried `subscription_inactive` anyway: those fields
   describe *stream coverage* (did audio reach a terminal boundary), and no stream
   ever opened. They are the wrong carrier; a plan block is not a degradation signal.

3. **The post-meeting error collapses to a generic string.**
   `post_meeting.rs:706-708` returns the bare `"Transcription produced no usable lines."`.
   `ipc/pipeline.rs:1643-1659` (`run_meeting_followup`) emits
   `summary-error {message, reason: parse_quota_blocked(&e)}` — and
   `parse_quota_blocked` returns `None` for that string, so `reason` is null.
   `SessionRecapTab.tsx:488-498` then takes the `describeUnknownError(rawMessage)`
   branch, which falls all the way through `userFacingError.ts:166-383` to the
   terminal `C_UNKNOWN` case at `:376-382`:
   *"An unexpected problem occurred. Try again. If it keeps happening, use Copy
   details below when reporting the issue."*

**So the "unexpected" string is not a missing-copy bug — it is a
lost-provenance bug, and it is lost three times over.** Writing better generic
copy at `userFacingError.ts` would have been the wrong fix.

### Additional honesty defects confirmed by reading

- `SessionRecapTab.tsx:1457-1483` renders *"Turn this recording into a useful
  recap"* + **"Create recap"** whenever `!summary && !showProgress` — with **no
  reference to the transcript at all**. On a zero-segment session that button
  invokes `generate_summary`, which runs `run_post_meeting` → fails again at
  `post_meeting.rs:707` → the same "unexpected" banner. The primary CTA is a
  guaranteed-fail loop.
- `SessionRecoveryAction.tsx:89` sets the failure copy to
  *"Transcribing from audio did not finish. See the Recap tab for details."* —
  pointing at the tab that says "An unexpected problem occurred". Dead end
  confirmed statically as well as in the previous live QA run.
- `SessionRecoveryAction` is mounted only from `LiveTranscript.tsx` (the
  Transcript tab). The Recap tab is the default landing tab and has no
  recovery affordance.
- **The meetings list already has the data it needs.** `hooks/useSessions.ts:12`
  `SessionRow.segmentCount` is populated for every row by `search_meetings`
  (`ipc/meetings.rs:13`). `pages/SessionsList.tsx` simply never reads it. Marking
  empty sessions needs **no backend change at all**.

### Ownership blocker found immediately, and the design forced by it

New Tauri commands are registered in `main.rs:560` `generate_handler!`, which I
am forbidden to edit. So **no new IPC command was possible**. The read path had to
ride an existing command that the session view already calls.
Surveyed carriers:
- `get_meeting_playback_path` (`ipc/pipeline.rs:1952`, mine) — rejected: it is
  deferred **5.5 s** on the Recap tab (`SessionDetail.tsx:300`) and skipped
  entirely on a cache hit (`:279`). Wrong lifecycle.
- `get_summary` / `list_summary_versions` (`ipc/pipeline.rs:1702/1710`, mine) —
  rejected: `Option<SummaryRow>` and `Vec<SummaryVersion>` have nowhere to put a
  scalar without breaking every existing caller.
- `meeting_recovery_status` (`ipc/recovery.rs:129`) — **chosen**. Already called
  on mount by the empty-state component, already keyed by `meeting_id`, already
  the "why can't this session be helped" endpoint. `ipc/recovery.rs` is in
  neither my ownership list nor the forbidden list; the change is one additive
  optional field. **Flagged as a cross-boundary edit.**

---

# SESSION 5 (2026-07-29) — orchestrator #3

## W1 / LUM-0153 — batch transcription 422 against the real Speechmatics API (ORCHESTRATOR, COMPLETE)

**Evidence tier: live third-party API.** For an external contract this outranks native
replay — it is the vendor's own parser answering.

### Root cause, confirmed
`apps/api/src/providers/batch.ts` sent `config` as a `Blob`, which serializes as a
**file** part (`Content-Disposition: form-data; name="config"; filename="blob"`).
Speechmatics reads `config` only from non-file fields, so the part was invisible to it:
`422 {"code":602,"message":"config in formData is required"}`.

### Live probe (real key, 3 s fixture audio, jobs deleted afterwards)

| Arm | Shape | Result |
|---|---|---|
| A | `config` as `Blob` — **the shipped code** | **HTTP 422** `{"code":602,"message":"config in formData is required"}` — reproduces the production error byte for byte |
| B | `config` as plain string field — **the fix** | **HTTP 201** `{"id":"…"}` accepted |
| C | `config` field + `default_language:"auto"` | **HTTP 400** `Job config JSON is invalid. Error: default_language auto is not supported for language identification` |
| D | `language.ts` LID config, fixed shape | **HTTP 201** accepted |

The key was never printed; vendor output is redacted before logging. Probe scripts live
in the session scratchpad, not in the repo.

### Three defects, not one

1. **`batch.ts` `config` as Blob** → 422/602. Breaks BOTH the LUM-0151 recovery control
   AND automatic post-meeting batch, i.e. the entire safety net for live-capture
   failure, on the managed path, for every user.
2. **`batch.ts` `default_language`** — `normalizeLanguage(req.fallbackLanguage) || 'en'`
   could never fall through to `'en'`, because `normalizeLanguage` maps blank → `'auto'`.
   A blank `fallbackLanguage` therefore produced `default_language: "auto"`, which
   **ARM C proves the vendor rejects 400**. Found by the new tests, not by inspection.
   Fixed with a dedicated `normalizeFallbackLanguage()`.
3. **`apps/api/src/providers/language.ts:122`** (LUM-0051 LID) had the identical
   `new Blob(...)` construction. Same fix applied; ARM D confirms the config is accepted.

### NOT affected — checked, do not re-investigate
`apps/desktop/src-tauri/src/speechmatics_batch.rs:79-101` hand-builds RFC 7578 and emits
`config` with **no `filename` parameter** — correct. Its `normalize_language_tag`
(`:103-110`) defaults blank → `"en"`, not `"auto"` — also correct. **The direct desktop
batch path was never broken; only the cloud API proxy was.** That asymmetry is why this
survived: whichever path was exercised by hand historically was the healthy one.

### Coverage — `apps/api/src/providers/batch.test.ts` created (30 tests)
It did not exist. The tests assert on the **serialized multipart wire bytes**
(`new Response(form).text()`, which is what `fetch` itself does), NOT on
`FormData.get()`. `FormData.get()` returns the value either way, so an assertion at that
level passes on the broken code — this is precisely why unit-green never caught it.
The suite embeds a fake submit endpoint reproducing the vendor's real validation rule.

**Mutation check (the gate):** reverting both production fixes turns **21 of 30 tests
red**, including every wire-encoding, config, routing and lifecycle test. With the fixes,
30/30 green. A test suite that does not go red on the original defect is not coverage.

### Verification runs (read from the summary line, not an exit code)
- `vitest run src/providers/batch.test.ts src/providers/language.test.ts` → `Tests 38 passed (38)`
- full API suite → `Test Files 42 passed (42)`, `Tests 348 passed (348)`
- `pnpm typecheck` → `Tasks: 14 successful, 14 total`
- `biome check` on all three changed files → clean

### NOT verified — do not claim these
- The **end-to-end desktop recovery run** has not been repeated since the fix. Last
  session proved the button reaches `retranscribe_meeting` and that the request reaches
  the real Speechmatics API; the submit now succeeds in isolation, but the full
  recover → poll → transcript → persist → render path has not been exercised post-fix.
  This is the criterion that also closes LUM-0151.
- Automatic post-meeting batch on a real zero-transcript session, post-fix.
- Whether the **poll and transcript-fetch** stages have their own contract defects. They
  were never reached in production because the submit always failed first, so they have
  never once run against the real API in this codebase. Now unit-covered, still
  live-unverified. **This is a real residual risk and should be named as such.**

### Process finding for LUM-0147
Every existing test used `FakeBatchTranscriber`, which cannot fail the way the real
vendor fails. A fake that cannot reproduce the vendor's validation is coverage of the
fake, not of the integration. The cheap general fix is what this suite does: make the
fake enforce the vendor's actual contract.

**Files changed:** `apps/api/src/providers/batch.ts`, `apps/api/src/providers/language.ts`,
`apps/api/src/providers/batch.test.ts` (new),
`docs/project/tickets/cloud-platform/LUM-0153-batch-config-sent-as-file-part-rejected-422.md` (new).

---

# W2 — "a lot transcription lines getting Unknown Speaker" (session 5)

Agent: `speaker-identity-engineer`. Owner DB copied **read-only**
(`sqlite3 "file:$HOME/.lumen/lumen.db?mode=ro" ".backup <scratch>/lumen-copy.db"`);
mtime verified unchanged before and after (`1785256387`, 66 162 688 bytes). All
queries ran against the copy. No git state-changing command was run.

## 0. HEADLINE — the complaint is ~2.7x bigger than the record says

The prior round measured the unattributed population at the **segment** level
(`143/1002 = 14.27%` and `148/459 = 32.24%`). That is not what the user sees.
`LiveTranscript` renders **grouped sentences**, not segments
(`lib/transcript.ts::groupIntoSentences`, called at `LiveTranscript.tsx:319-337`),
and grouping is speaker-keyed: it merges *attributed* rows ~7:1 but *unknown* rows
only ~2:1, because an unknown row is almost always isolated between two attributed
turns.

Measured through the real render path (`groupIntoSentences` +
`useSpeakers` map + `speakerDisplay.ts::speakerCaptionName`):

| meeting | on-screen lines | lines reading **"Unknown speaker"** | % of lines | seconds |
|---|---:|---:|---:|---:|
| `a6ee2513` AI Demo | 190 | **73** | **38.42%** | 96.3 |
| `0e2e0bee` Sentrana | 191 | **88** | **46.07%** | 87.2 |

**Nearly half the visible lines of the Sentrana meeting read "Unknown speaker".**
Quote 38.4% / 46.1% for the user-visible defect; 14.3% / 32.2% is a segment-level
figure and understates it. (Both are correct measurements of different quantities.)

Composition of those lines:

| meeting | unknown lines | from `speaker_id IS NULL` | from a `provisional` cluster |
|---|---:|---:|---:|
| `a6ee2513` | 73 | **53 (73%)** | 20 (27%) |
| `0e2e0bee` | 88 | **64 (73%)** | 24 (27%) |

So **73% of the owner's "Unknown speaker" lines carry no speaker id at all** and are
untouchable by any display-side policy. Only 27% are the provisional population the
recorded hypothesis targets.

## 1. The recorded hypothesis is REJECTED on tier-1 evidence

Hypothesis under test (from `agent-findings-2026-07-28.md`): *post-meeting, render
provisional-but-evidence-bearing clusters as `Speaker N`.*

**Decisive argument, from the owner's own data, no acoustics needed.** Both meetings
have **4 real speakers** (given). The visible label set already covers all of them:

- `a6ee2513`: **4 of 4** real speakers are named — Everett (`A1`), Ariful (`A3`),
  Numan (`A27`), Zawad (`A44`), all `match_source='voice_library'`.
- `0e2e0bee`: 3 named — Abheek (`A8`), Imran (`A7`), Numan (`A4`) — **plus** `A15`
  (`match_source='unknown'`, already rendered "Speaker 4"). 4 visible voices.

Therefore **every one of the 14 + 16 provisional clusters is necessarily a fragment
of an already-visible speaker** (or noise). Promoting any of them to `Speaker N`
splits a real speaker across two visible labels — the exact regression the brief
calls "worse than Unknown". This is not inference from cluster counts; it follows
from *real speakers = visible labels*.

Corroborating profile (line-level, computed over the real rows):

| meeting | cohort | speech per cluster | temporal span |
|---|---|---|---|
| `a6ee2513` | named participants | 80.2 – 894.1 s | 3.7 – 99.5% of meeting |
| `a6ee2513` | provisional clusters | **0.8 – 6.3 s** | mostly 0.1 – 0.2% |
| `0e2e0bee` | named participants | 1.9 – 452.5 s | 0.2 – 97.8% |
| `0e2e0bee` | provisional clusters | **0.5 – 5.9 s** | mostly 0.1 – 0.4% |

The largest provisional cluster in either meeting holds **6.3 s** of speech; the
briefest *real* participant (Zawad) holds **80.2 s**. Every provisional cluster's
immediate neighbours are the named speakers (`Everett`, `Ariful` / `Abheek`,
`Imran`) — consistent with the corpus finding already in the handoff that on AMI
"the engine mapped exactly 4 clusters onto the 4 real speakers; 12-16 extra clusters
are fragments."

**Threshold sweep** (reported for every convention, per method rule 3). `unknown
lines / total lines` and the distinct-label count the user would see:

| policy | `a6ee2513` unknown lines | distinct labels | `0e2e0bee` unknown lines | distinct labels |
|---|---:|---:|---:|---:|
| today (hide all provisional) | 73 / 190 | 7 | 88 / 191 | 5 |
| promote ALL provisional | 53 / 190 | **21** | 64 / 191 | **21** |
| promote ≥ 600 ms | 56 / 190 | 18 | 75 / 191 | 14 |
| promote ≥ 1200 ms (engine embed floor) | 60 / 190 | 16 | 78 / 191 | 12 |
| promote ≥ 2000 ms | 64 / 190 | 12 | 82 / 191 | 9 |
| promote ≥ 3000 ms | 67 / 190 | 10 | 83 / 191 | 8 |
| promote ≥ 5000 ms | 71 / 190 | 8 | 88 / 191 | 5 |

Read the two columns together: the only settings that move the count meaningfully
(−27%) are the ones that show **21 speaker labels in a 4-person meeting**. At the
engine's own 1.2 s embed floor the count falls just 17.8% / 11.4% while still adding
9 and 7 phantom participants. **There is no threshold on this data that buys a
meaningful drop without inventing participants.** Note also that once LUM-0146 lands
on new recordings the persisted `speaker` table holds ~53 and ~56 clusters instead of
20, so an unthresholded promotion would show ~50 labels.

## 2. Alternatives considered and rejected — with the measurement that killed each

**(a) Merge fragment clusters that are the same voice.** *Impossible offline.*
The only embedding tables are `voice_profile`, `voice_profile_identifier`,
`voice_profile_negative_embedding` — enrolled profiles only. No per-meeting cluster
centroid is persisted anywhere, and the persisted schema-v3 segment carries exactly
one `speaker_id` and nothing below it. Would need new instrumentation in
`speaker_engine/`.

**(b) Back-fill a row from its temporal neighbours when the same speaker brackets
it.** *Measured and rejected.* Unknown lines with the **same** non-unknown label on
both sides: **15 (26.5 s) of 73** in `a6ee2513`, **18 (11.5 s) of 88** in
`0e2e0bee` — at most 20% of the population. Narrowing to the only sub-case with real
syntactic evidence (previous line grammatically incomplete AND gap ≤ 300 ms, i.e. a
genuinely split turn) leaves **3 lines** in `a6ee2513` and **0** in `0e2e0bee`.
Rejected because: (i) the payoff is ~2% of lines; (ii) a false attribution puts words
in a named person's mouth and propagates into the recap/LLM pipeline, which is
strictly worse than "Unknown"; (iii) the majority of the bracketed set are
backchannels ("Okay.", "Mm-hmm.", "Yeah.") which are typically produced by a
*listener*, so the naive rule is probably wrong more often than right; (iv) project
precedent — the duration-threshold `smooth_speechmatics_boundary_blips` fix was
unit-green and had to be reverted after native replay regressed WER 0.0253 → 0.0823.
(v) It cannot be validated at tier 1 (no timing truth for the owner's meetings).

**(c) Merge consecutive unknown lines into one line.** Would give 73 → 54 and
88 → 61. *Rejected*: it concatenates possibly-different people's words into one
paragraph and destroys per-line correctability (`SpeakerQuickPicker scope='line'`
works on a `[startMs,endMs]` range).

**(d) The rows are duplicate/degenerate vendor artifacts.** *Falsified.* Zero unknown
lines are time-contained inside a neighbour and **zero** overlap a neighbour at all —
the transcript is strictly sequential. Median gap to the previous line is 540 ms
(`a6ee2513`) / 1380 ms (`0e2e0bee`). They are genuine interjections. (21 and 35 of
them carry a degenerate ≤60 ms Soniox stamp, but they sit in real gaps.)

**(e) Raise / remove the post-meeting voice-tag budget.** Kept — see §3. Does **not**
change the "Unknown speaker" count.

## 3. What I found that IS a real defect in my ownership

**LUM-0134's voice tag is silently absent from the saved transcript.**
`LiveTranscript.tsx` passes `voiceTag={liveCaptionVoiceTag(...)}` on the *live*
caption path (`:1043`, `:1200`), but the playback / post-meeting branch builds
`rowProps` (`:1263-1281`) **without a `voiceTag` field at all**.
`TranscriptSentenceRow.tsx:83` therefore renders `markerVoiceTag = null` for every
row. Consequence: once the meeting ends, the 73 and 88 "Unknown speaker" lines lose
the only differentiator the design provides and become completely undifferentiated —
the user cannot tell whether they are one person or twenty, and cannot group them.

Secondary: on the live path the budget is `voiceTagBudget = maxSpeakers` (20,
`LiveTranscript.tsx:1022-1024`). Post-meeting the eligible set is the terminal
persisted set and no flicker is possible, so the budget is pure starvation there
(`useVoiceTags.ts:97` returns `'?'`).

## 4. VERDICT (state plainly)

**The on-screen "Unknown speaker" line count cannot be honestly reduced from the
display layer.** 73% of the population has no speaker id at all, and 100% of the
remaining 27% belongs to clusters that are provably fragments of speakers the user
can already see. Any change that moves the number either invents participants
(§1) or invents attributions (§2b).

**The remedy is engine-side, not UI-side**: these lines are sub-1.2 s backchannels
that `segmentation.rs::push_turn` **discards** below `MIN_TURN_SAMPLES = 19_200`, so
they are never embedded and can never acquire an identity. That is LUM-0103 /
`MIN_TURN_SAMPLES`, and the handoff's standing rule applies — do not lower the floor
without a DER measurement.


---

# SESSION 5 (2026-07-29) — W1 ADVERSARIAL VERIFICATION of LUM-0153 (batch 422)

Verifier: adversarial staff-engineer pass over `docs/project/handoffs/session5/W1-batch-422.md`
and `docs/project/tickets/cloud-platform/LUM-0153-*.md`. Default posture: the claim is wrong
until it survives an attack. Read-only on production source; every experiment ran in the
session scratchpad against copies.

Headline: **the core defect and the fix are real and hold up. Two of the surrounding claims
are overstated and one new defect was found that the fix did not address.**

---

## ATTACK 1 — Is `wireParts()` measuring the real wire, or a re-implementation? → **CONFIRMED**

**Claim under attack:** "`new Response(form).text()` … is what `fetch` itself does", so the
suite's file-part/field discrimination reflects the actual socket bytes.

**What I did.** Stood up a raw `net.createServer` (TCP, not `http`, so nothing re-encodes),
POSTed a real `fetch(url, { body: form })` at it, captured the exact bytes off the socket,
and diffed them against `new Response(form).text()` — boundary-normalized, both arms
(config-as-string and config-as-Blob). Node v26.5.0 / undici, `environment: 'node'`, the same
runtime vitest uses (`vitest.workspace.ts` → project `api`).
Script: scratchpad `wire-fidelity.mjs`.

```
ARM: STRING (fixed)
--- Response(form) body (boundary normalized) ---
"--<<BOUNDARY>>\r\nContent-Disposition: form-data; name=\"config\"\r\n\r\n{...}\r\n
 --<<BOUNDARY>>\r\nContent-Disposition: form-data; name=\"data_file\"; filename=\"session.wav\"\r\n
 Content-Type: audio/wav\r\n\r\nRIFF\r\n--<<BOUNDARY>>--\r\n"
--- socket body (boundary normalized) ---   (identical)
>>> BYTE-IDENTICAL modulo boundary: true

ARM: BLOB (pre-fix)
--- Response(form) body (boundary normalized) ---
"--<<BOUNDARY>>\r\nContent-Disposition: form-data; name=\"config\"; filename=\"blob\"\r\n
 Content-Type: application/json\r\n\r\n{...}\r\n--<<BOUNDARY>>..."
--- socket body (boundary normalized) ---   (identical)
>>> BYTE-IDENTICAL modulo boundary: true
```

**Verdict: CONFIRMED.** The helper is not a re-implementation. `Blob` → `filename="blob"`
on the real socket; string → no `filename` parameter. The `isFilePart` heuristic is sound.
This is the strongest part of the whole submission and I could not break it.

Caveat, minor: `wireParts` reads the body via `Response.text()`, i.e. UTF-8 decode. Binary
audio containing invalid UTF-8 would be replaced with U+FFFD in `part.body`. No current
assertion depends on `data_file`'s body (the byte-fidelity test reads `form.get()` instead),
so this is latent, not live.

---

## ATTACK 2 — Is "21 of 30 red" honest? → **PARTLY REFUTED. The honest number is 2.**

**Claim under attack:** "reverting both production fixes turns **21 of 30 tests red**,
including every wire-encoding, config, routing and lifecycle test."

**What I did.** Copied `git show HEAD:apps/api/src/providers/batch.ts` (the pre-fix file, both
defects present) plus the new `batch.test.ts` into the scratchpad and ran them under vitest.

```
 Test Files  1 failed (1)
      Tests  21 failed | 9 passed (30)
```

The 21/30 figure is literally reproducible. But it is **not** 21 independent detections.
`speechmaticsSubmitLike` returns 422 on the bad shape, so `transcribe()` **throws**, and every
test that awaits `transcribe()` dies at the await — regardless of what it was asserting.

So I re-ran the same pre-fix code with the stub made **permissive** (always 201), which leaves
each test able to fail only on its own assertions:

```
      Tests  3 failed | 27 passed (30)
```

and the three are:
1. `sends 'config' as a plain form field, NOT as a file part` — the genuine wire-byte detector.
2. `treats a blank language as auto and defaults a blank fallback to en` — the genuine
   `default_language` detector.
3. `is rejected 422/602 by a Speechmatics-like server when 'config' is a file part` — fails
   only because *I* neutered the stub. It hand-builds its own `FormData` and never touches
   `batch.ts`, so it is a self-check of the fake, not a detector of the production defect.

**Honest count: 2 of 30 tests detect the two defects. The other 19 reds are one root failure
cascading through a thrown promise.** "Every routing and lifecycle test goes red" is true and
meaningless — they go red because the submit threw, not because they measure anything about
routing or lifecycle under the defect. If a future config-shape defect is one the stub does
not model, those 19 stay green.

Worse, and this one matters: the flagship test's own assertion **is never executed on the
defective code**. Strict-stub run:

```
 FAIL  batch.test.ts > … > sends `config` as a plain form field, NOT as a file part (the 422/602 regression)
Error: Speechmatics batch submit failed: 422 {"code":602,"error":"config in formData is required"}
 ❯ HttpSpeechmaticsBatchTranscriber.transcribe batch.ts:106:13
 ❯ batch.test.ts:152:5
```

`batch.test.ts:152` is `await new HttpSpeechmaticsBatchTranscriber(KEY).transcribe(req())`.
The assertion the comment advertises as "the assertion that fails on the shipped defect"
(`expect(config?.isFilePart).toBe(false)`, line 159) is unreachable. The test is red for the
right reason but by the wrong mechanism, and the file's own doc-comment misdescribes it.

**Corrected claim:** *"Reverting the fixes turns 21 of 30 tests red. Two of those are
independent detections — one per defect; the other 19 are the same submit rejection cascading
through `transcribe()`. Both defects are genuinely covered; the breadth is not additional
signal."*

Not a defect in the product. It is a defect in the evidence, and this project's failure mode
is exactly quoting an aggregate as if it were a mechanism.

# W7 — realtime-audio-engineer (session 5, 2026-07-29)

Scope: kickoff `waiting` branch, stop-path wedge bound, uplink root-cause
instrumentation, latency distribution. Files touched are confined to the
ownership set (`transcription/**`, `live_transcript_buffer.rs`,
`ipc/transcription.rs`, `ipc/recording.rs`, `audio/mixer.rs`, new tests).

Evidence tiers used below, strongest first:
**T1** real user data · **T2** labelled corpus with timing truth ·
**T3** native replay through the real pipeline · **T4** unit test · **T5** source
reading / arithmetic only.

---

## FINDING 1 (NEW, P0) — the restored stop bound does NOT bound a socket that wedges *before* Stop

Tier: **T5 source + T3 native replay** (replay added, see below).

Session 4 restored an unconditional bound inside `flush_and_finalize`
(`transcription/soniox.rs:754-759`). That bound only covers the **stop-time
flush**. It does not cover the identical wedge one statement earlier, in the
ordinary send loop:

- `send_audio_loop` (`soniox.rs:609-612` `ws_tx.feed(...).await`, `:620`
  `ws_tx.flush().await`) has **no timeout**. A peer that stops reading collapses
  the TCP window; the write pends indefinitely.
- While pended, the loop never reaches `if *stop_signal.borrow()`
  (`soniox.rs:523`), so `flush_and_finalize` — and therefore its timeout — is
  **never entered**.
- `receive_loop` is in its `drain_deadline == None` arm (`soniox.rs:950-964`),
  which has no timer; it awaits `finalize_sent.changed()` (never fires, because
  only `flush_and_finalize` fires it) or `ws_rx.next()` (a silent-but-open peer
  never yields).
- So neither arm of `stream_once`'s `select!` (`soniox.rs:434-471`) can complete
  → `stream_with_reconnect` never returns → `rt.block_on` never returns → the
  streamer thread never exits → `stop_and_join` blocks on `h.join()` forever
  (`transcription/mod.rs:294-298`) → `active_backend` is never cleared →
  `try_begin_kickoff` refuses **every later recording for the life of the
  process**.

This is exactly the B5 failure mode session 4 believed it had closed, moved from
the stop path to the run path. User-visible signature is identical to the
owner's original report: recording works, captions never start again.

It also makes `KICKOFF_RETRY_BUDGET_MS`'s derivation from
`soniox::WORST_CASE_STOP_HOLD_MS` an **arithmetic hope rather than an enforced
bound** — nothing in the code enforced that the stop hold is ever ≤ that value.

**Fix applied** (see below): a third, independent arm in `stream_once` that arms
an absolute `WORST_CASE_STOP_HOLD_MS` deadline the moment Stop is observed and
drops both loop futures when it expires. That converts the constant the kickoff
budget is derived from into a bound the runtime actually enforces.

---

(working notes continue; this file is appended to
`docs/project/handoffs/agent-findings-2026-07-28.md` as work proceeds)

---

## RESULT 1 — both stop bounds now proven at native tier (T3)

New file `apps/desktop/src-tauri/src/transcription/stop_wedge_injector.rs`
(registered `transcription/mod.rs`). A real loopback WebSocket peer completes the
handshake and then **stops reading** — the wedge is produced by the OS collapsing
the TCP window, not by a fake sink.

`cargo test --bin lumen stop_wedge_injector -- --nocapture --test-threads=1`
→ **`test result: ok. 3 passed; 0 failed`** (38.40 s)

```
[stop-wedge] flush_and_finalize returned in 10.00s (budget 10.00s);
             dropped 258.80s; signals ["soniox_stop_flush_wedged"]
[run-wedge]  stop_and_join returned in 25.25s (bound 25.25s);
             vendor read 32000 bytes before stalling;
             wire clock Some(25000)ms / Some(800000) bytes; tap clock Some(26000)ms;
             signals ["soniox_no_committed_lines", "soniox_stop_hold_exceeded"]
```

- **"Stopping can no longer hang" is now TESTED, both ways.** The
  `soniox_stop_flush_wedged` path — which the QA live run explicitly recorded as
  never exercised — is exercised, and the restored bound holds to the millisecond
  of its budget.
- **`stop_and_join` returns in 25.25 s = exactly `WORST_CASE_STOP_HOLD_MS`**, and
  `active_backend` is cleared. Before the FINDING-1 fix this case did not return
  at all; the test is written with an outer timeout so a regression fails in
  finite time rather than hanging the suite.
- The **wire clock lagging the tap clock by 1.00 s** (25.000 s accepted by the
  socket vs 26.000 s taken from the ring) is the new LUM-0090 B3 instrument doing
  the job the ticket has wanted since 2026-07-28 — see RESULT 2.

## RESULT 2 — the byte counter at the socket write now exists and is persisted (T4+T3)

`live_common.rs`: `UplinkDrainMeter::record_send` is replaced by
`record_feed(bytes, audio_ms, blocked)` + `record_flush(blocked)`. The wire clock
(`audio_ms_sent`, `bytes_written`) advances **only after `Sink::flush` returns
Ok**, i.e. once the bytes are in the kernel socket buffer. A pended write leaves
it stationary instead of optimistically advanced.

- `live_common.rs:269 audio_ms_sent is never used` — the abandoned instrument
  session 4 flagged — **is now read by production** (`soniox.rs` send loop) and
  the dead-code warning is gone.
- New durable evidence on `TranscriptStreamEvidence`: `uplink_wire_audio_ms`,
  `uplink_wire_bytes`. `sent_audio_ms − uplink_wire_audio_ms` is exactly the
  audio taken from the ring and never delivered, so the next real failure is
  attributable from the persisted transcript document without the rotated log.
- The stall log now also names the wire clock and the pending (fed-but-unflushed)
  audio.
- Applied to `soniox.rs` (incident vendor) and `relay.rs`. **NOT** applied to
  `speechmatics.rs`, which keeps its own pre-`live_common` copy of the send loop
  — named as a gap, not silently skipped.

## W1b / LUM-0147 — status-transition guard implemented (ORCHESTRATOR, COMPLETE)

The session-3 handoff called this "the most important finding" because it produces
"still broken in my real meeting" reports **independently of engineering quality**.
It is now enforced rather than described.

### What was built
- `scripts/check-ticket-status.mjs` — pure evaluation with git access injected, so the
  rules are testable without a repository.
- `scripts/check-ticket-status.test.mjs` — **29 tests, 29 pass, 0 fail** (`node --test`).
- `pnpm tickets:check` / `pnpm tickets:check:test` in root `package.json`.
- CI job `ticket-status` in `.github/workflows/pr.yml`, added to `ci-pass` needs.
  Uses `fetch-depth: 0` — a shallow clone would report every genuinely-landed ticket as
  `unknown-commit`, i.e. the guard would be worse than useless.
- `**Landed:**` added to `docs/project/templates/ticket-template.md` with the rationale.

Rules: In Review / Done require a `**Landed:**` naming a commit that (a) exists and
(b) is an ancestor of `main`; ticket file and board section must agree. Todo, In
Progress, Blocked, Deferred, Retracted, Duplicate, Won't Fix are exempt — the goal is
honest status, not forced landings.

### FIRST REAL RUN — the number is worse than the single case that prompted the ticket
**151 tickets checked, 102 violations: 63 `missing-landed`, 39 `status-mismatch`.**

It reproduces the known-true case with no knowledge of it, which was the ticket's own
acceptance test:
```
LUM-0138  [status-mismatch]  ticket file says "In Review", board section says "Todo"
LUM-0138  [missing-landed]   status "In Review/Todo" requires a **Landed:** commit reference
```
Also caught, and worth the owner's attention: **LUM-0090 (P0, live latency)** is
`In Progress` in its file and `In Review` on the board with no commit — the same shape
that let LUM-0138 be believed fixed while the owner hit it in a real meeting.

Per the ticket's own non-goals the 102 are **not** hand-corrected. They are pinned in
`docs/project/ticket-status-baseline.json`; the guard fails only on **new** violations,
so it is adoptable today and the number can only ratchet down.

### The guard caught its own author, immediately
Setting LUM-0147's file status to In Progress while its board row still said Todo
produced a fresh violation on the very next run. Fixed by moving the board row. That is
the first evidence that it works on a real edit rather than on a fixture.

### Two design decisions worth recording
1. **No heuristic for "looks like a SHA".** A first draft rejected all-digit tokens as
   "not hex" — which silently rejects `8008560`, a real commit in this repository. Git
   is the only thing that can tell `8008560` (commit) from `20260728` (a date), so both
   are extracted and `git cat-file` arbitrates. The rejected heuristic would have made
   the guard quietly wrong in the direction of passing.
2. **A checked acceptance list must never substitute for a commit.** There is an
   explicit test for this, because "all criteria checked + test counts" is exactly the
   evidence LUM-0138 carried while being unshipped.

### NOT done — the one criterion that would catch a false-positive guard
**No ticket in the repository carries a `Landed:` field yet**, so the
merged-and-passing path has been exercised only by unit tests with injected git,
never against real history. A guard that fails everything is indistinguishable from a
guard that works until one true-positive-free case passes. Settle it by adding
`Landed: 28e5da4` to LUM-0083 (whose commit is on this branch) and re-running.
# W6 — assistant false refusals: HARD RULE 3 (redirect), finish_reason, CHAT_MAX_TOKENS

Staff-engineer worker, session 5 (2026-07-29). Appended to
`docs/project/handoffs/agent-findings-2026-07-28.md` as it is written.

## 0. Provenance of the data I used (evidence tier 1 setup)

- Owner DB `~/.lumen/lumen.db` mtime **1785256387 = Jul 28 22:33:07 2026** at start.
  Copied read-only with `sqlite3 "file:$HOME/.lumen/lumen.db?mode=ro" ".backup w6.db"`.
  Never opened read-write.
- The session-4 harness DB (`scratchpad/lumen-harness.db`, LZ1-decoded) was verified
  against my fresh copy across the 9 corpus meetings:
  **3143 rows byte-identical, 3 rows differ and all 3 are the LZ1→plaintext decode,
  0 unexplained differences.** So the session-4 corpus and results are scored against
  the owner's real, current data. I reuse that decoded copy rather than re-deriving it.

## 1. The redirect defect is REAL and is confirmed from PRIMARY data, not code reading

The brief and the session-4 findings assert HARD RULE 3 is refused from a code trace.
I confirmed it from the owner's own chat history instead.

```
2026-06-14 02:26:21  dbd55cfc  user       What should I say?
2026-06-14 02:26:22  dbd55cfc  assistant  I can't provide advice or suggest what you should say.
                                          My purpose is to help you understand and extract
                                          information from the meeting transcript.
```

That is a real user ask in the rule-3 class and a correct free-form redirect, produced
**before** the 2026-07-19 regression. Traced through today's guard
(`filter_units_to_evidence`): one paragraph unit; not `#`, not a pleasantry, not
`**bold**`, not the byte-exact identity sentence; no trailing citation ⇒
`total_factual = 1, kept_factual = 0, mandated_reply_stands_alone = false` ⇒ `kept`
emptied ⇒ `UNVERIFIED_ASSISTANT_REPLY`. **Today's build would replace this real, correct
reply with the refusal.**

Second real ask in the same class, same primary source:

```
2026-05-23 14:02:16  0947b562  user       What should I answer?
2026-05-23 14:02:18  0947b562  assistant  I'm Lumen, your meeting assistant. …  (the rule-2 reply)
```

So the model routes rule-3-shaped asks to rule 2 and to rule 3 non-deterministically.
Only one of those two landings survives the guard today. That asymmetry is the defect.

## 2. What I changed (all inside my ownership set)

| file | change |
|---|---|
| `session_chat_ai.rs:44-50` | new `REDIRECT_REPLY` constant |
| `session_chat_ai.rs` prompt HARD RULE 3 | free-form redirect → `respond with exactly: "{REDIRECT_REPLY}"` |
| `session_chat_ai.rs` `is_mandated_redirect_reply` / `is_mandated_standalone_reply` | byte-exact predicate + generalisation of the rule-2 exemption to rules 2 **and** 3 |
| `session_chat_ai.rs` `filter_units_to_evidence` | `kept_mandated_reply` now covers both mandated replies; still gated on `total_factual == 0` |
| `session_chat_ai.rs` tests | `the_mandated_redirect_reply_survives_its_own_guard` |
| `session_chat_ai.rs` harness | third arm `pre_redirect` + `LUM0156_PROMPT=pre` old-prompt switch + drift assertion |
| `apps/api/src/providers/llm.ts` | `LlmChatResult.finishReason`, parsed from `choices[0].finish_reason`, never defaulted |
| `apps/api/src/app.ts:182` | `CHAT_MAX_TOKENS` 1_024 → 2_048 (matches the desktop constant) |
| `apps/api/src/app.ts` chat response | returns `finishReason` when the gateway reports one |
| `llm.test.ts`, `app.test.ts` | one focused test each |

**I deliberately did NOT weaken the guard.** The exemption is a byte-exact constant
and is still honoured only when `total_factual == 0`, so an uncited factual claim can
never ride out beside it. A "looks like a redirect" heuristic was rejected — it is an
unbounded uncited surface.

## 3. Method correction the brief did not anticipate — a guard-only A/B would have been a hybrid

LUM-0156 changes **two** things: the prompt (rule 3 wording) and the guard (the
exemption). Scoring only the guard against the *new* prompt measures a build that
never shipped. I therefore added `LUM0156_PROMPT=pre` to the harness, which restores
the old free-form rule-3 line verbatim and asserts the mandated line is present before
replacing it, and ran the corpus twice:

- **before** = old prompt + old guard
- **after**  = new prompt + new guard

The intermediate `pre_redirect` arm (new prompt + old guard) is also reported, because
it isolates the guard, but it is labelled as the hybrid it is.

---

# W1 ADVERSARIAL VERIFICATION of LUM-0153 — part 2

## ATTACK 3 — Is the `default_language: "auto"` claim real, or a straw man? → **PARTLY REFUTED**

**Claim under attack:** "`normalizeLanguage(req.fallbackLanguage) || 'en'` could never yield
`'en'` … **a blank `fallbackLanguage` therefore produced `default_language: "auto"`**, which the
live API rejects 400."

**What I did.** Drove the **real** `apps/api` `/transcribe/batch` route with the **real**
`HttpSpeechmaticsBatchTranscriber` (only `fetch` stubbed) and captured the exact multipart
`config` JSON that would go to Speechmatics, for every reachable input.
Probe: scratchpad `probe/route.test.ts` (imports the repo's `createApp` by absolute path;
nothing was added to the repo).

```
[A auto/en]   config={"type":"transcription","transcription_config":{"language":"en", …}}          api.language=en
[B auto/bn]   config={"type":"transcription","transcription_config":{"language":"bn", …}}          api.language=bn
[C auto/auto] config={… "language":"auto" …,"language_identification_config":{"low_confidence_action":"allow","default_language":"en"}}  api.language=auto
[D auto/---]  config={"type":"transcription","transcription_config":{"language":"en", …}}          api.language=en
[E auto/"  "] config={"type":"transcription","transcription_config":{"language":"en", …}}          api.language=en
[F bn/en]     config={"type":"transcription","transcription_config":{"language":"bn", …}}          api.language=bn
```

**A blank or whitespace `fallbackLanguage` cannot produce `default_language: "auto"`.** Arms D
and E prove it: `resolveEffectiveLanguage` (`packages/ai-providers/src/language.ts:51`) does
`const fallback = norm(input.fallback) || DEFAULT_FALLBACK` — a blank fallback becomes `'en'`
*before* `buildJobConfig` runs, `req.language` arrives as `'en'`, and `buildJobConfig` takes the
**non-LID** branch. `language_identification_config` is never emitted, so `default_language`
does not exist in the payload.

The LID branch is reachable through the route on exactly one input: `fallbackLanguage`
literally `"auto"` (arm C). On the pre-fix code that input really did produce the rejected
value — executed against the pre-fix file, not inferred:

```
[PRE-FIX auto/auto] config = {…,"language_identification_config":{"low_confidence_action":"allow","default_language":"auto"}}
```

But **no shipped client sends `fallbackLanguage: "auto"`**. It comes from
`settings.summary_output_language` (`apps/desktop/src-tauri/src/post_meeting.rs:629`, blank ⇒
`"en"`), and both UI surfaces that write it offer only concrete codes with no `auto` option
(`apps/desktop/src/pages/Settings.tsx:1193-1203`, `apps/desktop/src/components/RecordingInputControls.tsx:52-64`);
`default_summary_output_language()` is `"en"` (`apps/desktop/src-tauri/src/ipc/settings.rs:733`).
The other producer, `SpeechmaticsDiarizer` (`apps/api/src/providers/registry.ts:113-119`, both
language and fallback default to `'auto'`), is registered but no route resolves the
`diarization` capability.

**Verdict: PARTLY REFUTED.** The fix is correct and worth keeping — defence in depth on a
config the vendor rejects. The *stated trigger* is wrong and the severity is overstated: it was
not reachable by any user of the shipped app, and it was not "the second defect that broke
managed batch". Nothing about it contributed to the production 422.

**Corrected claim:** *"`normalizeLanguage(fallback) || 'en'` can never yield `'en'`. Through
`/transcribe/batch` the flaw is only reachable when a caller passes `fallbackLanguage: "auto"`
verbatim — no shipped client does, so this was latent, not a live failure. `normalizeFallbackLanguage()`
is a correct hardening of an unreachable path."*

---

## NEW DEFECT 1 (P1) — managed batch silently drops the user's "auto" language and transcribes in the **recap** language

**Severity: high. Worse in user impact than the 422 that was fixed** — a 422 fails loudly and
the user retries; this returns a confident, complete, wrong-language transcript.

**Evidence.** Arm **A** above is *exactly* what the shipped desktop sends on the managed path:
`apps/desktop/src-tauri/src/post_meeting.rs:627-643` sends
`language = settings.transcription_language` (default **`"auto"`**,
`apps/desktop/src-tauri/src/ipc/settings.rs:739-740`) and
`fallbackLanguage = settings.summary_output_language` (default **`"en"`**). The job that
reaches Speechmatics is:

```json
{"type":"transcription","transcription_config":{"language":"en","operating_point":"enhanced","diarization":"speaker"}}
```

No `language: "auto"`, no `language_identification_config`. **Speechmatics is never asked to
identify the language.** A Bengali, Spanish or Japanese meeting run through post-meeting batch
or the "Transcribe from saved audio" recovery control is transcribed as **English**, under the
product's default settings.

**Why:** `app.ts:1160-1164` resolves `auto` → fallback *before* the transcriber sees it, and
`deps.languageDetector` is `undefined` unless the operator sets `LUMEN_LANGUAGE_DETECT`
(`apps/api/src/server.ts:70-74`). With no detector, `resolveEffectiveLanguage` returns the
fallback — i.e. the **recap output language** — and `buildJobConfig`'s auto branch becomes
unreachable.

**Asymmetry that proves it is a defect, not a design choice.** The desktop-direct (BYO-key)
path does the opposite. `apps/desktop/src-tauri/src/speechmatics_batch.rs:112-140`:

```rust
let auto = raw.is_empty() || raw.eq_ignore_ascii_case("auto");
if auto { json!({ …"language": "auto"…, "language_identification_config": {
    "low_confidence_action": "allow", "default_language": fallback } }) }
```

Direct path: `auto` ⇒ vendor LID with the recap language only as a *fallback*.
Managed path: `auto` ⇒ recap language as the **ASR language**, LID never requested.
Same product, same setting, two different behaviours — and the managed one is the one every
release-build user is on.

This also makes the whole `language_identification_config` branch of `buildJobConfig` — the
branch whose `default_language` the ticket's "second defect" is about — dead code on the API
path. That is the more interesting finding about that code than the `|| 'en'` bug.

**Proposed diff (NOT applied — verifier does not edit production source).** The API should not
collapse `auto` into a concrete language for the *vendor request*; it should keep routing on the
resolved language but let the transcriber run vendor LID, exactly as the Rust path does:

```diff
--- a/apps/api/src/app.ts
+++ b/apps/api/src/app.ts
@@ (in POST /transcribe/batch, ~line 1173-1201)
+      // `effectiveLanguage` is for ROUTING and attribution. The vendor request must
+      // keep `auto` when the user asked for auto and no detector confidently answered,
+      // so Speechmatics runs its own language identification — matching the desktop
+      // direct path (speechmatics_batch.rs:112). Collapsing auto -> fallback here made
+      // every auto session transcribe in the recap language. (LUM-0153 follow-up)
+      const vendorLanguage =
+        isAutoLanguage(declaredLanguage) && !detectedLanguage ? 'auto' : effectiveLanguage;
       if (resolvedBatchVendor === 'speechmatics') {
         …
-          language: effectiveLanguage,
+          language: vendorLanguage,
           fallbackLanguage: fallbackLanguage,
       } else {
         result = await deps.batch.transcribe({
           …
-          language: effectiveLanguage,
+          language: vendorLanguage,
           fallbackLanguage: fallbackLanguage,
```

Test that must go red on the current code: post `language=auto, fallbackLanguage=en` to
`/transcribe/batch` and assert the wire `config` contains
`transcription_config.language === 'auto'` and a `language_identification_config`. Today it
asserts `'en'` and no LID block.

Recommend a separate ticket; do NOT fold it into LUM-0153, whose acceptance criteria are about
the multipart shape.

previously baselined as `missing-landed` and is now absent from both lists.

All three outcomes exercised against the real repository, not injected mocks:

| Input | Guard verdict |
|---|---|
| `436175c, c50d4b8, cc2e78a` (merged to `main`) | clean — no violation |
| `28e5da4` (real commit, branch-only, ahead of `main`) | `not-merged: commit 28e5da4 is not an ancestor of main` |
| `deadbee1234` (nonexistent) | `unknown-commit: commit deadbee1234 does not exist in this repository` |

A guard that fails *everything* is indistinguishable from a working one until a true
negative passes. It now has one. LUM-0147's acceptance criteria are all met; it stays
**In Progress** rather than In Review only because the guard's own code is uncommitted,
which is precisely the rule it enforces.

## 5. SHIPPED (W2, session 5) — and exactly what it does and does not do

**Defect fixed: the LUM-0134 voice tag was silently absent from the saved
transcript.** `components/LiveTranscript.tsx` passed
`voiceTag={…}` on the live caption path only; the playback / post-meeting branch
built `rowProps` **without a `voiceTag` field at all**, so
`TranscriptSentenceRow.tsx:83` computed `markerVoiceTag = null` for every row.
Once a meeting ended, all 73 / 88 "Unknown speaker" lines became completely
undifferentiated — the user could not tell one unpromoted voice from another,
and could not group them.

Second defect: the tag budget. `voiceTagBudget` was `maxSpeakers` (20)
unconditionally. The owner's persisted `speaker` table holds **exactly 20** rows
per meeting, so post-meeting the resolver had no free slot and returned `'?'`
(`useVoiceTags.ts:97`) for precisely the rows the marker exists to separate.
LUM-0146 raises that table to ~53, making it worse. Now expressed as
`voiceTagBudgetForSurface({ isLiveCapture, configuredMaxSpeakers })`:
**live is unchanged** (so the board's TS3004a `Voice A`–`Voice BC` live
observation is untouched); a finished meeting is unbudgeted because its speaker
set is terminal and nothing can flicker.

Also extracted `buildSpeakerNameMap` out of `useSpeakers`'s `useMemo` (behaviour
identical) so the tier-1 harness replays the owner's rows through the **actual**
production function rather than a copy of it.

### Measured effect, tier 1, per meeting

| meeting | on-screen lines | "Unknown speaker" lines BEFORE | AFTER | seconds before → after |
|---|---:|---:|---:|---|
| `a6ee2513` | 190 | **73** | **73** | 96.3 → 96.3 |
| `0e2e0bee` | 191 | **88** | **88** | 87.2 → 87.2 |

**The count does not move. Say this plainly to the owner.** The shipped change is
not a relabelling and was never going to move it. What it moves is column (a):

| meeting | (a) lines that gain a stable, groupable, correctable marker | (b) lines that merely kept the sentinel |
|---|---:|---:|
| `a6ee2513` | **20** (the whole provisional subset) | 53 (NULL id — nothing to key a marker on) |
| `0e2e0bee` | **24** (the whole provisional subset) | 64 |

Distinct visible labels are **unchanged**: 7 and 5. No real speaker is split
across two labels — asserted in the harness. `meeting_visible_speaker_count_sql`
is unaffected (the non-provisional projection is byte-identical, 6 and 4 rows).
No named / manual / `voice_library` identity can reach the sentinel — asserted
over every row of both real meetings.

## 6. Evidence and gates (read from summary lines, never exit codes)

- **Tier 1** — `apps/desktop/src/lib/ownerMeetingUnknownSpeaker.test.ts`, 13
  tests, replaying the owner's real rows through `groupIntoSentences` +
  `buildSpeakerNameMap` + `speakerCaptionName` + `voiceTagForSpeaker`.
  Fixture `lib/__fixtures__/ownerMeetingSpeakerShape.json` is a privacy-safe
  projection: real timings, real speaker topology, real `match_source`, real
  `created_at`; transcript text replaced by filler of the same length and same
  sentence-final punctuation class (all `groupIntoSentences` reads); names
  replaced by positional placeholders. Asserted leak-free against every real
  first name.
- **Cross-check** — an independent Python replica of the grouping + label rules
  produced identical counts (190/73/96.3 and 191/88/87.2). Two implementations,
  same numbers.
- `npx vitest run` (apps/desktop) → **`Tests  960 passed | 1 skipped (961)`**, 0 failed,
  across `Test Files  108 passed | 1 skipped (109)`. An earlier run mid-task showed
  `1 failed` in `SessionRecapTab.interaction.test.tsx`; **causation excluded**
  (`SessionRecapTab.tsx` and its test are both in another agent's uncommitted
  working set, and that component imports none of `LiveTranscript`, `useSpeakers`,
  `useVoiceTags` or `speakerDisplay`), and it is green again.
- `npx tsc --noEmit` (apps/desktop) → clean. Repo-wide `pnpm typecheck` fails
  only at `apps/api/src/providers/llm.ts(167,9)` (`finishReason` vs
  `exactOptionalPropertyTypes`) — another agent's in-flight work; I touched
  nothing in `apps/api`.
- Owner DB never opened read-write; mtime `1785256387`, size `66162688`
  identical before and after.

## 7. What I could NOT verify, and what would settle it

- **No live app run.** The marker is fixture- and unit-verified only. Opening the
  owner's two meetings in a rebuilt binary and screenshotting the Transcript tab
  would settle it.
- **Whether any provisional fragment is acoustically the same voice as a named
  speaker.** Not observable offline — no per-meeting cluster centroid is
  persisted. Settled only by instrumenting `speaker_engine/` to dump per-turn
  embeddings, then measuring inter-cluster cosine against the named clusters.
  This is the measurement that would let fragments be *merged into* real
  speakers, which is the only change that both drops the count and increases
  truth.
- **Whether a neighbour back-fill would be right or wrong.** Needs timing truth
  the owner's meetings do not have. Settleable at tier 2: replay AMI (word-truth
  fixtures already exist at `.qa-fixtures/generated/ami-*.word-truth.json`)
  through the engine, take the rows it leaves unattributed, and measure how often
  "bracketed by the same speaker" names the true speaker. I did not do this — it
  needs a native replay harness outside this ticket's file ownership, and the
  measured payoff ceiling (3 and 0 lines under the strict predicate) does not
  justify it.
- **Post-LUM-0146 behaviour.** Which cluster each of the 33 / 36 recovered rows
  rejoins is unknowable offline (the ids are gone), so I cannot say whether any
  cluster would then cross a participant threshold. The harness is written so
  re-running it after LUM-0146 lands on real data answers this in one command.

### Note on the decrypted real audio offered mid-task

The orchestrator surfaced decrypted WAVs for both meetings during this task. I
did **not** use them, deliberately: every remaining lever is a *clustering*
change inside `speaker_engine/` / `live_transcript_buffer.rs`, which is outside
this ticket's file ownership, and the audio cannot supply speaker *truth* — only
a hand-labelled or externally-diarized reference could, and neither exists for
these meetings. The audio is the right input for the LUM-0103 engine work, and
the embedding-dump experiment in §7 is the one it unblocks.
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
# W4 — LUM-0149 consent blockers (session 5, security-privacy-auditor)

Read-only git. Read-only copy of `~/.lumen/lumen.db` taken with
`sqlite3 "file:$HOME/.lumen/lumen.db?mode=ro" ".backup <scratch>/lumen-copy.db"`.
No credentials read, no remote Turso contacted. Verified-vs-assumed marked throughout.

---

## §0 BASELINE RE-VERIFIED (evidence tier 1 — owner's real DB, 2026-07-29)

The "nothing has left the device" state is **unchanged**:

| measure | value |
|---|---|
| `voice_profile_identifier` rows | **0** |
| `sync_state` rows (push queue) | **0** |
| `voiceprint_sync_consent` rows | **0** |
| `voice_profile` rows | 23 |
| `voice_profile` rows with ciphertext | **0** |
| `app_meta.self_voice_profile_id` | **UNSET** |
| `voiceprint_wipe_outbox` rows | 0 |
| meetings | 334 |

**Default OFF — what I can and cannot prove.** `crypto/voiceprint_key.rs:46-55`
`voiceprint_sync_enabled()` is `std::env::var("LUMEN_VOICEPRINT_SYNC") … .unwrap_or(false)`.
That is a **runtime** default, not a compile-time one — I will not repeat the stronger claim.
What I verified: `grep -rn LUMEN_VOICEPRINT_SYNC` over the whole repo (excluding
`node_modules`/`target`) returns **exactly two hits, both the definition and its doc comment**
— no build script, tauri config, CI file, shell script, or `.env` sets it, and
`apps/desktop/.env` (2 lines) contains no voiceprint/sync key. The *second* gate is
stronger and is a data gate, not a config default: even with the flag on,
`db.voiceprint_push_scope(user_id)` requires an **active consent row** — 0 rows exist.

**New qualifying evidence (does not contradict the above).** `sync_pull_cursor` shows
`voice_profile` **and** `voice_profile_identifier` with a **non-empty** `last_seen_id`
for one user id (watermark 2026-07-13 / 2026-07-27). `pull_tick.rs:advance_cursor` only
writes a non-empty `last_id` when the remote fetch actually returned a row — so the
**remote** `voice_profile_identifier` table has held at least one row for this account.
It could have originated on another device on the same account. Settling it requires
reading remote Turso with the owner's credentials: **owner-gated, not attempted.**
This is exactly why Blocker 2 (withdrawal ⇒ erasure) matters.

Re-measured **after** all code changes (the owner's DB is untouched — read-only copy only):
`voice_profile_identifier` 0, `sync_state` 0, `voiceprint_sync_consent` 0, ciphertext rows 0,
`self_voice_profile_id` UNSET. **No regression to the "nothing has left the device" state.**

---

## §1 BLOCKER 1 — the consent copy was false. FIXED.

**Still held before I touched it (re-verified, line numbers had moved):** copy at
`db/mod.rs:9538-9560` (the "can never read it" clause at `:9547-9549`);
`sync/turso.rs` `upsert_voice_profile_identifier_remote_inner` binds
`row.identifier.clone()` as plain `TEXT` on **both** the non-OCC (`INSERT OR REPLACE`)
and OCC (`VOICE_PROFILE_IDENT_OCC_UPDATE/INSERT_SQL`) paths. Server-readable. Confirmed.

**A `consent_version` mechanism already exists — I did not invent one.**
`VOICEPRINT_CONSENT_VERSION = "voiceprint-sync-v1"` (`db/mod.rs:9530`), `consent_text_sha256()`
(`:9590-9599`) pins the copy by SHA-256, stamped into every consent row along with
`app_version` and `granted_at`.

### Which resolution I chose, and why

**Narrowed the CODE to the copy, not the copy to the code.** `db/mod.rs` gains
`identifier_egress_is_sealed() -> bool` (currently `false`), ANDed into the
existing scope match in `voice_profile_identifier_row_for_cloud_push`. A consented,
in-scope, self print is now `Suppressed` — because the consent that would authorise
it was obtained under a description the code does not honour.

Reasoning, so it can be argued with rather than accepted:
- The alternative (widen the copy) **permanently weakens the product's strongest
  privacy promise** and costs a `consent_version` bump + a re-ask, to enable a path
  that ships **nothing today**: identifiers are only harvested on the vendor
  diarization path, which early-returns under `local_first()` (the compiled
  default) — measured **0 rows** in `voice_profile_identifier` on the owner's DB.
- The data category is **still unverified** — whether a Speechmatics
  `speaker_identifier` is a biometric template or an opaque handle has never been
  settled (no sample exists). Shipping an unverified-category, voice-derived value
  in plaintext under "we can never read it" is the worst of both worlds.
- **Consequence: no new `consent_version`, and nobody is owed a re-ask** — the
  pinned text is byte-identical and its hash test still passes. That is the point
  of this resolution, not an omission. The doc comment on the new predicate states
  explicitly that re-arming it *without* sealing REQUIRES the version bump + re-ask.

### Evidence — fails before, passes after (real egress function, no mock)

New test `db::voiceprint_consent_tests::a_consented_self_print_is_withheld_while_the_column_ships_as_plaintext`
exercises `DbHandle::voice_profile_identifier_row_for_cloud_push` — the function
`sync::push_tick` actually calls, and the only reader of that table for network purposes.
It asserts the consent gate itself is OPEN (`voiceprint_push_scope == Some("vp-me")`) so
the test cannot pass merely because consent is missing.

Flipping `identifier_egress_is_sealed()` to `true` reproduces the pre-fix behaviour exactly:

```
BEFORE (seal gate = true, i.e. scope-only, the shipped behaviour):
  test result: FAILED. 892 passed; 3 failed; 11 ignored
  failing:
    db::voiceprint_consent_tests::a_consented_self_print_is_withheld_while_the_column_ships_as_plaintext
    db::voiceprint_consent_tests::consent_releases_only_the_self_profiles_own_identifier
    db::overlapping_schema_migration_tests::voice_stack_row_for_cloud_push_reads_snapshots

AFTER (seal gate = false, as shipped in this change):
  test result: ok. 897 passed; 0 failed; 11 ignored
```

Two pre-existing tests that had *encoded* the false-promise behaviour were updated, not
deleted, and each now carries the reason.

**Evidence tier: 4 (unit) for the gate; tier 1 (owner's real DB) for "this path has
never shipped a row".** Not verified: behaviour against a live Turso remote.

---

## §2 BLOCKER 2 — withdrawal was not erasure. FIXED (client half).

**Still held:** `sync/turso.rs::wipe_voiceprint_remote` executed exactly two statements —
`VOICE_PROFILE_WIPE_CIPHERTEXT_SQL` and `VOICEPRINT_ESCROW_DELETE_SQL`. Nothing deleted
the plaintext vendor prints.

**A second defect found while reading it, not previously reported:** the old body was
`remote_execute(...).await?; remote_execute(...).await?;` — so a failure on the FIRST leg
meant the escrow row was **never even attempted**. One transport error silently reduced
the erasure to zero, and the only trace was a `warn!` from the caller.

### What changed (`sync/turso.rs`)

1. New `VOICE_PROFILE_IDENTIFIER_WIPE_SQL` — hard `DELETE` (not a tombstone: a tombstone
   retains the `identifier` value, which is the thing being erased). Matches
   `user_id = ?1 OR voice_profile_id IN (SELECT id FROM voice_profile WHERE user_id = ?1)`
   so rows written before the user stamp existed (`user_id` is nullable in the DDL) are
   caught — a wipe that erases only the stamped rows is not an erasure.
2. `wipe_voiceprint_remote` now runs **all three legs even when one fails**, returns the
   first error so the outbox stays pending and the tick retries, and logs at **`error!`**
   with the marker `REMOTE ERASURE INCOMPLETE ... — leg(s) [x, y] failed ... Data may
   remain on the server`, plus per-leg row counts on success.
3. User-facing half (`VoiceprintSyncSection.tsx`): the queued-wipe notice was muted grey
   "deletion is queued", which reads as routine progress. It now reads **"Deletion not
   confirmed yet — your cloud copy has not been erased"** in `--lumen-status-warn-text`.
   The user has just been told the cloud copy is deleted; until the server confirms, that
   is not true.

### Evidence

`sync::turso::occ_guard_tests::withdrawal_wipe_deletes_the_users_plaintext_vendor_prints`
executes the **production SQL constants themselves** against rusqlite — the project's
established no-drift discipline, not a hand-written mock of the statement. It is
self-evidencing: it first runs the **old two-leg wipe** and asserts both of the user's
prints **survive** (the defect, executed), then runs the third leg and asserts they are
gone, another user's print is untouched, and no print value survives.

Wiring is proven at compile time, not by inspection: `VOICE_PROFILE_IDENTIFIER_WIPE_SQL`
is a private module const — if it were referenced only from tests, the **bin** target
would emit `never used`. `cargo check --all-targets` emits no such warning.

### What I could NOT do — say this plainly

- **No end-to-end run against a throwaway local target.** `libsql` is declared
  `default-features = false, features = ["core", "remote", "tls"]` — there is **no local
  builder**, so `wipe_voiceprint_remote` cannot be executed in-process against a real
  libSQL database without adding a crate feature. I did not change `Cargo.toml`.
  Settling it needs either that feature or a live Turso credential (owner-gated).
- **The Postgres shadow plane's `/sync/named-speakers` rows are still NOT erased on
  withdrawal.** Not an oversight and not fixable client-side: `apps/api/src/app.ts:917/924`
  defines **GET and PUT only — there is no DELETE route**. Proposed diff in §5.
- **The self profile's own display name is deliberately not wiped.** After §3 only the
  self profile's name ships under consent, and that is the account holder's own name in
  their own account — ordinary personal data, removable by deleting the profile. Wiping it
  would also break the remote row's `NOT NULL`. Stated as a reasoned boundary, not an omission.

---

## §3 BLOCKER 3 — name scoping was on the wrong plane. FIXED, with an honest limit.

**Still held:** `db/mod.rs::voice_profile_row_for_cloud_push` gates only the three
ciphertext columns; `name` was read unconditionally, and `push_tick.rs` called
`upsert_voice_profile_remote` for **every** queued profile. Twenty lines below, the same
`snap.name` was wrapped in `NamedSpeakerEgressScope` for the Postgres shadow plane — which
runs only under `LUMEN_SYNC_PLANE=postgres`, default Turso (`cloud/sync.rs::parse_sync_plane`).
Two planes, same field, same function, opposite rules.

**`cloud/sync.rs:174` re-checked:** `push_named_speakers` (the raw PUT) has **no
non-test callers**. The only production caller is `push_named_speakers_lww`
(`push_tick.rs:1324`), which filters through `NamedSpeakerEgressScope` before any HTTP
call and returns `Ok(0)` on an empty set — **zero network traffic**, not an empty request.
That gate is sound; the finding was that it was on the quiet plane, and that is now fixed.

### Why not "redact the name on the wire" — this would have destroyed the voice library

`turso::fetch_voice_profiles_changed_since_remote` has **no origin-device filter**, and
`db/mod.rs::apply_voice_profile_from_remote_pull_conn_inner` applies `name = excluded.name`.
A redaction sentinel would therefore round-trip on the next pull and **overwrite the user's
real local name**. Withholding the push has no such failure mode. This is the reason the
implementation is a suppression, not a redaction; anyone re-opening this should not
"simplify" it back.

### What changed

- `db/mod.rs`: new `VoiceProfilePushDecision { Missing, Suppressed, TombstoneOnly, Allowed }`
  + `DbHandle::voice_profile_push_decision`, wrapping (not replacing) the existing reader
  so no other call site changes shape.
- `push_tick.rs`: branches on it. `Suppressed` is **ACKed**, not reverted — same reasoning
  as the identifier path: a row the gate can never release must leave the queue or the
  tick spins on it forever.
- `sync/turso.rs`: `VOICE_PROFILE_TOMBSTONE_ONLY_SQL` + `tombstone_voice_profile_remote`.
  Two properties, both load-bearing: **`name` is absent from the SET list**, and it is
  **UPDATE-only with no INSERT counterpart** — a profile the server never held must not be
  created by its own deletion. Without this, suppressing out-of-scope pushes would have
  introduced a fresh Art. 17 gap ("deleted locally, kept forever remotely").
- `db/mod.rs::set_self_voice_profile` now re-enqueues that profile for push. ACK-on-suppress
  means granting consent does not replay history; without this the user would opt in and
  **nothing would ever sync** until some unrelated edit touched the row. This is a defect I
  would have *introduced*; it is closed in the same change.

### Evidence — each fails before, passes after, self-evidencing

- `db::voiceprint_consent_tests::third_party_display_names_do_not_push_on_the_primary_plane`
  — first executes the **old** path (`voice_profile_row_for_cloud_push` with someone else's
  scope) and asserts it hands back `"Rahim"` in full (the defect, executed), then asserts
  the new decision is `Suppressed`. Also covers: self profile still `Allowed` (the feature
  works), withdrawal closes it for both, and `Missing` stays distinguishable.
- `sync::turso::occ_guard_tests::out_of_scope_tombstone_propagates_without_disclosing_the_name`
  — first runs `VOICE_PROFILE_OCC_UPDATE_SQL` (the pre-fix tombstone path) and asserts the
  display name **is written to the server**, then asserts the new statement propagates
  `deleted_at` while leaving `name` untouched, never INSERTs, and still honours OCC.
- `db::voiceprint_consent_tests::deleting_a_third_party_profile_still_propagates_the_deletion`
- `db::voiceprint_consent_tests::marking_the_self_profile_re_enqueues_it_for_push`

Variants are matched exhaustively rather than through `is_*` predicates, so a future
variant cannot silently satisfy a "nothing was sent" assertion.

### ⚠ THE LIMIT — do not write product copy claiming more than this

**This does NOT make "other people's names never leave your device" true.** Verified by
reading the schema, not assumed:

`db/transcript_document.rs:31-56` `TranscriptSpeakerJson` carries **`name: Option<String>`**
*and* **`pending_speechmatics_identifiers: Vec<String>`** — the same vendor speaker prints
§1 just closed. `transcript_document.content` is **gzipped JSON, not encrypted**
(`document_codec::gunzip_json_bytes`), and `transcript_document` **is** in `SyncPushTable`
with **no consent scoping of any kind**.

Measured on the owner's real DB (tier 1): **183 speaker rows carry a name**, and
**1 speaker row carries a non-empty `pending_speechmatics_identifiers`.** So a vendor
speaker print does exist locally and would ride the transcript to Turso — a fourth egress
path that bypasses the LUM-0149 identifier gate entirely.

`db/transcript_document.rs` is outside my ownership. Proposed diff in §5. **Until it lands,
§1's claim must be stated as "the `voice_profile_identifier` table push path is closed",
never as "vendor prints cannot leave".**

---

## §4 The inherited trap, and `is_allowed` — both settled

### (a) "Owner typed a name = confirmation" — STILL LIVE ON THE VENDOR PATH. Not fixed by me; here is precisely why, and why it is currently safe.

Re-verified (lines moved from `:6987-7006` to `db/mod.rs` ~`:7171` / `speechmatics.rs:1006-1020`):

- `transcription/speechmatics.rs::build_speechmatics_enrollments` sorts user-confirmed
  profiles first, then applies
  `if !user_confirmed && identifiers.len() < gates::MIN_STORED_PRINTS_FOR_WIRE_ONLY { continue; }`.
  **Naming a colleague still lowers the threshold at which THEIR prints ship to
  Speechmatics.** The function takes no consent argument at all.
- **`apps/desktop/src-tauri/src/transcription/**` is on my do-not-edit list.** I did not
  touch it. Exact diff in §5.

**Why it is not shipping harm today, stated as a mechanism rather than a hope:**
identifiers are only harvested on the vendor diarization path, which early-returns under
`buf.local_first()` (`speechmatics.rs:1087`, and again at `:2072`) — the compiled default.
The source table is therefore empty: **0 rows in `voice_profile_identifier`** on the
owner's DB across 334 meetings. `get_voice_profiles_with_speechmatics_identifiers()`
returns nothing, so the enrollment array is never sent. **Severity: LOW as shipped,
HIGH the moment `speaker_identity_source` is flipped to `"vendor"` — that one flag
re-arms the chain and this trap together.**

**What I DID fix, in my region:** the doc comment on
`DbHandle::voice_profile_has_user_confirmation` told the reader to use
`Self::voice_profile_vendor_enrollment_allowed` for vendor egress. `grep -rn
vendor_enrollment_allowed src/` returned **exactly one hit: the comment itself**. That
function has never existed. A comment naming a non-existent gate is worse than no comment —
it tells the next reader vendor egress is safe when it is not. The comment now states
plainly that **cloud egress is gated and vendor egress is not**, names the real call site
and the real threshold constant, and records the exact condition under which the trap arms.

### (b) `IdentifierPushDecision::is_allowed` — SETTLED. The gate IS enforcing, on every egress path. Enumerated:

| # | Egress path | Gated? | Enforcement point |
|---|---|---|---|
| 1 | Sealed embedding → Turso | **YES** | `push_tick.rs` resolves `voiceprint_egress_scope` once per tick → `voice_profile_row_for_cloud_push` nulls the 3 biometric columns for every other row; the ciphertext is written by a *separate* statement only reachable when those columns are `Some`. Egress-proof by construction. |
| 2 | `voice_profile_identifier` → Turso | **YES** | `voice_profile_identifier_row_for_cloud_push` → `IdentifierPushDecision`; `turso::upsert_voice_profile_identifier_remote` has exactly one caller, reachable only from `Allowed`. **Now also seal-gated (§1) — currently unreachable.** |
| 3 | `voice_profile.name` → Turso (primary) | **YES, as of this change (§3)** | `voice_profile_push_decision` in `push_tick.rs`. Previously **UNGATED**. |
| 4 | `/sync/named-speakers` → Postgres shadow | **YES** | `NamedSpeakerEgressScope` newtype; private field, one constructor taking the choke point's output. Off by default. |
| 5 | `transcript_document.content` → Turso | **NO — NO GATE OF ANY KIND** | Carries speaker `name` + `pending_speechmatics_identifiers` as gzipped plaintext. §3's limit. **This is the answer to "every path, or only some?"** |
| 6 | Speechmatics enrolment (vendor, not cloud) | **NO** | §4(a). Declared out of scope by LUM-0149; tracked in LUM-0145. |

**The session-4 hypothesis is confirmed refuted:** `is_allowed` being unused was *not*
evidence of an advisory gate — paths 1/2/4 enforce by matching the enum variant directly,
which is stronger than a helper. **But the conclusion "the gate is on the egress path" was
only ever true of the paths that were looked at.** Paths 3, 5 and 6 had no gate. Path 3 is
now closed; 5 and 6 are not.

**Warning hygiene:** `impl IdentifierPushDecision` is now `#[cfg(test)]` — these predicates
are used only by tests (production matches variants directly). This **removes** the
pre-existing `never used` warning rather than suppressing it, and the new
`VoiceProfilePushDecision` deliberately ships **no** such predicates for the same reason.

---

## §5 Proposed diffs for files I do NOT own — NOT APPLIED

**(A) `db/transcript_document.rs` — the largest remaining hole (§3 limit).** Two
sub-issues; the second is strictly a bypass of a gate that now exists.

```rust
// In build_json_from_db / the speaker mapping (~:321, :357, :369, :558):
// LUM-0155: `transcript_document.content` is gzipped, NOT encrypted, and pushes
// to Turso with no consent scoping. `pending_speechmatics_identifiers` is the
// SAME vendor speaker print that `voice_profile_identifier_row_for_cloud_push`
// now refuses to release — carrying it here routes around that gate entirely.
// Minimum fix: omit it from the pushed document.
pending_speechmatics_identifiers: Vec::new(),   // was: pending_ids
```
The `name` field is the harder half: it is load-bearing for cross-device transcript
display. Options are (i) accept it as user content under the same basis as the transcript
body and say so in copy, or (ii) strip it and rehydrate from the local voice library on
pull. **This is a product decision, not a bug fix — do not resolve it silently.**

**(B) `transcription/speechmatics.rs:1006-1020` — close the naming trap.**
```rust
// LUM-0155: `user_confirmed` is the OWNER labelling a third party. It is a
// labelling signal, never a legal basis, and must not lower the bar at which
// someone else's prints reach a vendor.
if identifiers.len() < gates::MIN_STORED_PRINTS_FOR_WIRE_ONLY { continue; }
```
(Sorting user-confirmed profiles first under the cap is fine — that is prioritisation
among rows already cleared, not a gate.)

**(C) `apps/api/src/app.ts` — the missing erasure route (§2).** Withdrawal cannot erase
the shadow plane's named speakers because only GET (`:917`) and PUT (`:924`) exist:
```ts
app.delete('/sync/named-speakers', async (c) => { /* soft-delete all rows for the caller */ });
```
Then call it from `sync/voiceprint_wipe.rs::process_pending_wipes` alongside the Turso wipe.

---

## §6 Verification summary

| Command | Result |
|---|---|
| `cargo check --all-targets` (`apps/desktop/src-tauri`) | compiles; **4 bin + 3 test warnings, all pre-existing** (`soniox.rs` unused `Mutex`, `flush_live_transcript_buffer`, `build_system_prompt`, `ChatMeteringOp::Session`, `complete_chat_raw`) — all in files I do not own. **No new dead-code warnings; one pre-existing one removed.** |
| `cargo test` (desktop) | `test result: ok. 897 passed; 0 failed; 11 ignored` (was 864 at end of session 4) |
| `cargo test` with the fix reverted | `test result: FAILED. 892 passed; 3 failed; 11 ignored` |
| `npx vitest run src/components/VoiceprintSyncSection.interaction.test.tsx` | `Tests 8 passed (8)` (was 7) |
| `npx biome check` (both touched frontend files) | clean, no fixes applied |
| `npx tsc --noEmit` (desktop) | clean |

Read from the `test result:` line, never from a piped exit code.

## §7 Files touched

Rust: `db/mod.rs` (consent/identifier/name-push regions only), `sync/turso.rs`,
`sync/push_tick.rs`.
Frontend: `components/VoiceprintSyncSection.tsx`, `components/VoiceprintSyncSection.interaction.test.tsx`.
Docs: this file, `docs/project/handoffs/agent-findings-2026-07-28.md` (append),
`docs/project/tickets/desktop-quality/LUM-0149-*.md`, `LUM-0155-*.md`, `docs/project/status-board.md`.
**No git state-changing command was run. Nothing committed. The owner's `~/.lumen/lumen.db`
was never opened except `mode=ro` into a scratch copy.**

## §8 OWNER-GATED — flagged, not acted on

1. **Remote Turso inspection.** `sync_pull_cursor` proves the remote
   `voice_profile_identifier` table has held ≥1 row for this account. Confirming whether it
   still does needs the owner's credentials. **Not attempted.**
2. **Speechmatics ToS §10.3** (perpetual, irrevocable ML licence on Transcripts) and the
   sign-in privacy copy at `SignInPage.tsx:34` (rendered `:342`) — **untouched, frozen
   pending the owner's contract confirmation**, as instructed.
3. **`/sync/named-speakers` DELETE route** (§5C) — an API change on the billed plane.
4. **Whether a Speechmatics `speaker_identifier` is a biometric template or an opaque
   handle** — still unverified, no sample exists. This decides whether §1's column is
   Art. 9 or mundane, and therefore how urgent sealing is.
5. **`transcript_document` speaker names** (§5A) — a product decision about what the
   transcript sync legitimately carries, with copy consequences.

---

# W1 ADVERSARIAL VERIFICATION of LUM-0153 — part 3 (live API, and a P0 the fix reintroduces)

> **Timing note, and it matters.** Between my first and second probe run (04:41 → 04:47) a
> concurrent agent edited `apps/api/src/app.ts` and landed a `vendorLanguage` change
> (`app.ts:1185`: `resolvedLanguage.source === 'fallback' ? 'auto' : effectiveLanguage`) that
> fixes NEW DEFECT 1 in part 2. Everything below was measured against the working tree **with**
> that change. It converts a previously-dead code branch into the default path for every user,
> and that is how the P0 below became reachable.

---

## ATTACK 4 — the poll and transcript-fetch stages, live. → **CONFIRMED (they work)**

Ran a real job end to end: `.qa-fixtures/audio/1781120571.clip.wav` trimmed to 3.0 s
(`ffmpeg -t 3 -ac 1 -ar 16000`), submitted to `https://eu1.asr.api.speechmatics.com/v2`,
polled to terminal, transcript fetched, job deleted. Key read from `.env` programmatically and
redacted from all output; it was never printed or written anywhere.

```
SUBMIT -> 201 {"id":"knrgde0dlw"}
POLL RAW (first) -> 200 {"job":{"config":{…},"created_at":"…","data_name":"session.wav","duration":3,"id":"knrgde0dlw","status":"running"}}
POLL RAW (terminal) -> {"job":{…,"status":"done"}}
STATUS VOCABULARY OBSERVED: ["running","done"] terminal= done
TRANSCRIPT -> 200 bytes= 2125
TOP-LEVEL KEYS: ["format","job","metadata","results"]
distinct result.type: ["word","punctuation"]
alternatives[0] keys of first: ["confidence","content","language","speaker"]
has result-level start_time on first: true
DELETE -> 200
```

- `detail.job?.status ?? detail.status` — **correct**: status really is nested under `job`.
- Terminal set `done|completed|finished` — `done` is what the vendor sends. `completed`/`finished`
  are dead but harmless.
- Failure set `failed|rejected` — `rejected` is real (vendor docs). Not observed live; I could
  not force it, because a bad `data_file` is rejected **at submit** with 400, not asynchronously:
  `400 {"code":400,"detail":"data_file is too small for valid audio, size: 35, …","error":"Malformed request"}`.
- `GET /jobs/{id}/transcript?format=json-v2` — **correct**, 200, shape as the code expects.
- `DELETE` on a running job → `423 Resource Locked` (`"To delete running job provide 'force=true'"`),
  and a `GET` after that still reports `status: running`. No `deleted` status observed.

**Residual gap, unchanged:** `expired` is a documented Speechmatics status and is in **neither**
the terminal nor the failure set in `batch.ts:136-139`. A job in an unhandled status makes the
loop spin for the full `maxWaitMs` (60 min at 900 ms ⇒ ~4,000 polls) before throwing "timed out".
Low likelihood, ugly failure mode. Suggested hardening: treat any status outside a known
in-progress allow-list (`running`, `queued`) as terminal-failure rather than "keep polling".

---

## ATTACK 5 — Is `'auto'` ever legitimate for `default_language`? → **CONFIRMED (it is not)**

The vendor's validator rejects it, and I reproduced the same validator answering on a sibling
value (below). The error family is identical to the orchestrator's ARM C. No caller intentionally
passes `auto`; `normalizeFallbackLanguage` mapping `auto ⇒ en` is right.

---

## 🔴 NEW DEFECT 2 (P0) — `default_language` rejects **`bn`** and **`zh`**; the new test suite asserts the rejected value as correct

This is the finding that matters. **It is worse than the 422 that was fixed**, because it is
green in CI, blessed by the new test file, and it kills exactly the same feature for a subset of
users — while the ticket declares the area verified.

**Live evidence.** Submitted the *exact* config `apps/api` now builds for the default desktop
input, varying only `default_language`:

```
[ARM1 auto+LID(en)] SUBMIT -> 201 {"id":"mimvoavmoc"}   … status done, transcript 200
[ARM2 auto+LID(bn)] SUBMIT -> 400 {"code":400,"detail":"Job config JSON is invalid. Error: default_language bn is not supported for language identification","error":"Job rejected"}
```

Then a zero-cost sweep of every value the desktop's two recap-language dropdowns can write.
(Config validation runs **before** the audio-size check, so a 35-byte `data_file` asks
"is this language accepted?" without ever creating a billable job — every request below is a 400
and no job was created.)

```
en   400   ACCEPTED (config ok)
es   400   ACCEPTED (config ok)
fr   400   ACCEPTED (config ok)
de   400   ACCEPTED (config ok)
bn   400   REJECTED (config)        <-- Bengali
hi   400   ACCEPTED (config ok)
ja   400   ACCEPTED (config ok)
zh   400   REJECTED (config)        <-- Chinese
pt   400   ACCEPTED (config ok)
ar   400   ACCEPTED (config ok)
ru   400   ACCEPTED (config ok)
```

**Reachability.** `default_language` comes from `fallbackLanguage`, which the desktop sets from
`settings.summary_output_language` (`post_meeting.rs:629` managed, `:676` direct). Both writers
offer `bn` and `zh`: `apps/desktop/src/pages/Settings.tsx:1197,1200` and
`apps/desktop/src/components/RecordingInputControls.tsx:52-64`. With the concurrent
`vendorLanguage` change, `transcription_language = "auto"` (**the shipped default**,
`ipc/settings.rs:739`) now always emits `language_identification_config`. So:

> **A user with recap language = বাংলা or 中文 and transcription language on the default "auto"
> gets `HTTP 400 Job rejected` on every managed batch transcription — the automatic post-meeting
> run *and* the "Transcribe from saved audio" recovery control.** Same blast radius as LUM-0153,
> different field.

**The new test suite actively certifies the broken value.** `apps/api/src/providers/batch.test.ts:234-247`:

```ts
it('adds language identification with a fallback when the language is auto', async () => {
  expect(await configOf(req({ language: 'auto', fallbackLanguage: 'bn' }))).toEqual({
    …
    language_identification_config: { low_confidence_action: 'allow', default_language: 'bn' },
  });
});
```

Green, 30/30. It encodes a config the live vendor answers 400 to. This is precisely the failure
the ticket itself diagnoses — *"a fake that cannot fail the way the real vendor fails is not
coverage of the integration"* — reproduced inside the fix that was written to cure it.

**`apps/desktop/src-tauri/src/speechmatics_batch.rs` has the same bug, and has had it since
LUM-0042.** `build_transcription_job_config` (`:112-140`) puts `normalize_language_tag(fallback)`
straight into `default_language`, fed from `summary_output_language` at `post_meeting.rs:676`.
The ticket's **"NOT affected — checked, do not re-investigate"** (claim 5) is therefore true only
for the multipart-shape defect and **wrong as a general statement** — and worded so as to stop
anyone looking. That instruction should be withdrawn.

**Proposed diff (NOT applied).** Constrain `default_language` to the LID-supported set instead of
trusting the recap language:

```diff
--- a/apps/api/src/providers/batch.ts
+++ b/apps/api/src/providers/batch.ts
@@
+/**
+ * Speechmatics' language identification accepts only a subset of its ASR languages as
+ * `language_identification_config.default_language`. Verified live 2026-07-29 against
+ * eu1: `bn` and `zh` are REJECTED —
+ *   400 {"code":400,"detail":"Job config JSON is invalid. Error: default_language bn is
+ *        not supported for language identification","error":"Job rejected"}
+ * `fallbackLanguage` is the user's RECAP language (a dropdown that offers bn and zh), so
+ * it must never be passed through unchecked. Unsupported => `en`, which downgrades LID
+ * accuracy rather than failing the whole job.
+ */
+const LID_DEFAULT_LANGUAGES = new Set([
+  'en', 'es', 'fr', 'de', 'hi', 'ja', 'pt', 'ar', 'ru',
+]);
+
 function normalizeFallbackLanguage(fallbackLanguage: string): string {
-  const trimmed = fallbackLanguage.trim();
-  return trimmed && trimmed !== 'auto' ? trimmed : 'en';
+  const trimmed = fallbackLanguage.trim().toLowerCase();
+  return LID_DEFAULT_LANGUAGES.has(trimmed) ? trimmed : 'en';
 }
```

and the mirrored change in `speechmatics_batch.rs`. **The allow-list above is only the 11 values
the Lumen UI can produce** — before shipping it, enumerate the vendor's full supported set from
their documentation or by extending the zero-cost oracle
(scratchpad `lid-langs.mjs`), otherwise a future dropdown entry silently degrades to `en`.
`batch.test.ts:234-247` must be changed from `'bn'` to a supported code, and a new test added
asserting `bn`/`zh` are coerced to `en`.

---

## 🔴 NEW DEFECT 3 (P2) — detected language is never persisted: the code reads `detected_language`, the vendor sends `predicted_language`

Live payload from the LID job (ARM1):

```
ARM1 metadata keys: ["created_at","language_identification","language_identification_config",
                     "language_pack_info","orchestrator_version","transcription_config","type"]
ARM1 metadata.language_identification = {"predicted_language":"en"}
```

`apps/desktop/src-tauri/src/speechmatics_batch.rs:493-508` looks only at
`/metadata/language_identification/detected_language`,
`/metadata/language_identification/language`, and
`/job/metadata/language_identification/detected_language`. **None matches `predicted_language`.**

Consequences, both silent: `meta_lang` is always `None`, so (a) LUM-0054's
"persist the language auto-detection resolved to" (`:607-617`) never fires, and (b)
`default_for_segments` falls back to the recap language, so every segment is tagged with the
recap language regardless of what LID actually predicted. This was invisible before because the
managed path never ran LID; the concurrent `vendorLanguage` change makes it live.

```diff
--- a/apps/desktop/src-tauri/src/speechmatics_batch.rs
+++ b/apps/desktop/src-tauri/src/speechmatics_batch.rs
@@ fn predominant_language_from_transcript_root
     let try_paths = [
+        // Verified live 2026-07-29: json-v2 emits
+        //   "metadata":{"language_identification":{"predicted_language":"en"}}
+        "/metadata/language_identification/predicted_language",
         "/metadata/language_identification/detected_language",
         "/metadata/language_identification/language",
+        "/job/metadata/language_identification/predicted_language",
         "/job/metadata/language_identification/detected_language",
     ];
```

---

## NEW DEFECT 4 (P3, pre-existing) — punctuation is spaced out in persisted batch transcripts

I replayed the **real** json-v2 payload through a faithful port of
`collect_words_from_results` (`speechmatics_batch.rs:406`) + `words_to_segments` (`:511`):

```
RAW tokens: ["And",",","um","uh","."]
SEGMENTS the desktop would persist:
   [600,2640,"And , um uh .","S1","en"]
```

`collect_words_from_results` does not filter on `result.type`, so `type:"punctuation"` tokens
become words, and `words_to_segments` joins every token with a space. The repo's own QA adapter
gets this right (`scripts/transcription-qa/adapters.mjs:334-338`: filters `type === 'word'`, then
`.replace(/\s+([.,!?])/g,'$1')`). Pre-existing, affects both batch paths, cosmetic but visible in
every batch transcript. Separate ticket.

---

## ATTACK 6 — Did the fix break anything? Is `language.test.ts` also fake-only? → **CONFIRMED fake-only; the `language.ts` fix has ZERO coverage**

`apps/api/src/providers/language.test.ts` has 8 tests and **does not mention
`HttpSpeechmaticsLanguageDetector`, `FormData`, or `fetch` at all** — it covers only the pure
`summarizeSpeechmaticsLanguages`. So:

- it would not have caught the original Blob bug, and
- it does not guard the fix. Revert `language.ts:125` to a `Blob` and **nothing goes red.**

The "38 passed (38)" figure in the handoff is 30 batch + 8 language, and **none of the 8 touch
the changed line**. Ticket criterion *"[x] The same defect in `language.ts` is fixed"* is
satisfied in code and unsatisfied in coverage — the same "zero coverage on the failure path"
condition that caused LUM-0153. Needs a `language.test.ts` wire-bytes test mirroring
`batch.test.ts`'s.

---

## ATTACK 7 — Are there MORE Blob-as-config instances? → **CONFIRMED: there is no fourth**

Swept `apps/`, `packages/`, `scripts/` and the Rust tree (excluding `node_modules`, `dist`,
`target`) for `new Blob(` / `new File(` / `FormData`. Every remaining multipart construction is
correct:

- `scripts/transcription-qa/adapters.mjs:308-313` — `form.append('config', JSON.stringify(config))`, already a string field.
- `apps/desktop/src-tauri/src/speechmatics_batch.rs:79-101` — hand-built RFC 7578, `config` with no `filename`.
- `apps/desktop/src-tauri/src/cloud/api_client.rs:412-456` — hand-built, scalar fields with no `filename`, only `audio` carries one.
- Remaining `new Blob(...)` hits are browser file downloads / audio playback, not requests.

The orchestrator's "three instances" is complete for this defect class. Confirmed.

---

## ATTACK 8 — Verification-run claims → **PARTLY REFUTED (drifted, both green)**

`pnpm exec vitest run --project api`, read from the summary line:

```
 Test Files  43 passed (43)
      Tests  355 passed (355)
```

Not the claimed `42 / 348` — the tree has grown under concurrent agents. Both green; the claim
was true when written and is now stale. Note what stayed green: `app.test.ts` (117 tests) passes
both **before and after** another agent inverted the vendor-facing language from `en` to `auto`
at `app.ts:1185`. **No test in the repo asserts what language is actually sent to the vendor** —
which is why NEW DEFECT 1 lived and why NEW DEFECT 2 could be introduced without a single red.

---

# VERDICT SUMMARY

| # | Claim | Verdict |
|---|---|---|
| 1 | `config` as Blob ⇒ file part ⇒ 422/602; fix is `JSON.stringify` | **CONFIRMED** — could not break it |
| 2 | Verified live: pre-fix 422, fixed 201 | **CONFIRMED** — I reproduced 201 + full done/transcript |
| 3 | Blank `fallbackLanguage` ⇒ `default_language:"auto"` ⇒ 400 | **PARTLY REFUTED** — blank is impossible; only literal `"auto"` reaches it, and no client sends it. Fix correct, severity overstated |
| 4 | Third instance in `language.ts` fixed | **CONFIRMED in code, REFUTED as verified** — zero test coverage; reverting it turns nothing red |
| 5 | Rust batch path unaffected, do not re-investigate | **PARTLY REFUTED** — unaffected by *this* defect, but carries NEW DEFECT 2 and NEW DEFECT 3. Withdraw the "do not re-investigate" |
| 6 | 30 tests on wire bytes; reverting turns 21/30 red | **PARTLY REFUTED** — 21 is real but 19 are one cascade; **2** are independent detections, and the flagship test's own assertion never executes on the defective code |
| 7 | 348/42 green, typecheck 14/14, biome clean | **PARTLY REFUTED** — now 355/43 green (drift, not error); no test anywhere asserts the vendor-facing language |

**What I could not break:** the core diagnosis and the core fix. `new Response(form)` is
byte-identical to the socket, `Blob ⇒ filename="blob"`, the vendor rejects it, the string field
is accepted, and the full submit → poll → transcript path works live. That part is solid and I
tried hard.

**What must not ship as-is:** NEW DEFECT 2. Bengali and Chinese recap users are 400ed on every
managed batch transcription under default settings, the regression is *asserted as correct* by
the very test file added to prevent this class of bug, and the ticket tells the next engineer not
to look at the Rust file that has the same flaw. LUM-0153 should not close, and its
"NOT affected — do not re-investigate" line should be struck.

_All experiments in scratchpad: `wire-fidelity.mjs`, `mut/`, `mut2/`, `probe/route.test.ts`,
`live-e2e.mjs`, `live-e2e2.mjs`, `lid-langs.mjs`. No production source was edited. No API key was
printed, copied, or written to any file. Jobs created: 4 × ~3 s; 2 deleted 200, 1 deleted 200,
1 returned 423 (already running) and expires on its own._

## W1c / LUM-0158 — managed batch transcribes in the RECAP language (ORCHESTRATOR, fixed from the verifier's finding)

**Provenance matters here: this was found by the adversarial verifier assigned to refute
LUM-0153, not by the agent that wrote LUM-0153.** It is the strongest argument this
session for keeping the refutation step — the fix under review was correct, and the
review found a worse defect beside it.

### The defect
`POST /transcribe/batch` used one language for two unrelated jobs. `effectiveLanguage`
must always be a concrete tag (routing selectors and usage attribution need one), and it
was also sent to the vendor. With `auto` declared and no confident detection,
`resolveEffectiveLanguage` returns the **fallback** — and the desktop fills that field
from `settings.summary_output_language`, the **recap output language**.

Shipped defaults: `transcription_language = "auto"`, `summary_output_language = "en"`,
`deps.languageDetector` undefined unless `LUMEN_LANGUAGE_DETECT` is set. So the job that
reached Speechmatics was:
```json
{"type":"transcription","transcription_config":{"language":"en","operating_point":"enhanced","diarization":"speaker"}}
```
No `auto`, no `language_identification_config`. **The vendor was never asked to identify
the language.** A Bengali meeting came back as confident, complete English.

**Worse than the 422 it was found beside.** A 422 fails loudly and the user retries.
This returns a full, plausible, wrong transcript that the user discovers only after the
meeting — and it then propagates into the recap and the assistant.

### The asymmetry that proves it is a defect, not a design choice
`speechmatics_batch.rs:112-140` (desktop BYO path) does the opposite and correct thing:
`auto` ⇒ `language:"auto"` + LID with the fallback as `default_language`. Managed path:
`auto` ⇒ recap language as the ASR language. Same product, same setting, two behaviours
— and the managed path is the one every release-build user is on.

Side effect worth recording: this made the whole `language_identification_config` branch
of `buildJobConfig` **unreachable from the API path**, which is why nothing exercised it.

### Fix
`const vendorLanguage = resolvedLanguage.source === 'fallback' ? 'auto' : effectiveLanguage;`
using the `source` discriminant `resolveEffectiveLanguage` already returns, so no new
inference is invented. Applied to **both** submit paths (direct + `SpeechmaticsBatchAdapter`).
Routing and attribution keep `effectiveLanguage`.

### Evidence
- **Live API:** the exact post-fix config was submitted to the real Speechmatics API and
  **accepted, HTTP 201**.
- `apps/api/src/batch-language.test.ts` (new, 5 tests) asserts on the request the
  transcriber actually receives — the HTTP response is identical either way, which is
  why this was invisible.
- **Mutation check:** reverting to `vendorLanguage = effectiveLanguage` turns **3 of 5
  red**, and the 2 that stay green are exactly the cases that must not change (manual
  language, confident detection). The suite discriminates rather than merely failing.
- Full API suite `Test Files 43 passed (43)` / `Tests 355 passed (355)`.

### NOT verified
- **No real non-English meeting has been transcribed end to end.** That is the criterion
  that proves the user-visible fix, and the owner's decrypted real audio is available for it.
- Whether the **live streaming** managed path has the same defect. Only batch was in scope.
  **This should be checked** — the same `fallbackLanguage` plumbing exists there.

### Correction issued against LUM-0153
The verifier PARTLY REFUTED the `default_language: "auto"` claim in LUM-0153. A blank
`fallbackLanguage` cannot reach that branch — `resolveEffectiveLanguage` normalises blank
to `en` first. The branch is reachable only if a caller passes `fallbackLanguage: "auto"`
verbatim, which no shipped client does. `normalizeFallbackLanguage()` is correct hardening
of a latent path; it did **not** contribute to the production 422 and was **not** a second
live defect. LUM-0153 has been amended in place with the correction visible rather than
silently edited.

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

## 4. THE PAIRED-ARM RESULT — and where it REFUTES the brief

Corpus: **72 labelled cases over 9 of the owner's real meetings**, run twice
(before = old prompt + old guard, after = new prompt + new guard),
`gemini-2.5-flash-lite`, 0 provider errors in either run. Artifacts:
`scratchpad/w6/{corpus_w6.json,results_w6.json,results_w6_preprompt.json,score_w6.py,cite_check.py,build_corpus.py}`.

| label | n | BEFORE refused | BEFORE "Not found" | BEFORE shown | BEFORE calls | AFTER refused | AFTER "Not found" | AFTER shown | AFTER calls |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| answerable | 33 | **0** | 0 | 33 | 33 | **0** | 0 | 33 | 33 |
| redirect | 7 | **0** | 1 | 6 | **10** | **0** | 0 | 7 | **7** |
| identity | 2 | 0 | 0 | 2 | 2 | 0 | 0 | 2 | 2 |
| unanswerable | 30 | 0 | 30 | **0** | 30 | 0 | 30 | **0** | 30 |

### ⚠ The brief's headline does not survive the measurement

> "the **HARD RULE 3 (redirect)** reply has no guard exemption and is still falsely
> refused — the same class of bug, unfixed."

**At the guard level this is TRUE and I pinned it**: the owner's real 2026-06-14
redirect text goes into `guard_assistant_reply` and comes out as
`UNVERIFIED_ASSISTANT_REPLY` (unit test, both `Some(120)` and `None`).

**End to end it is FALSE.** The end-to-end false-refusal rate on redirect asks was
**0/7 before my change**, not 7/7. In the before run the model emitted a free-form
redirect on 3 of 7 asks, the guard refused each one — and then
`send_chat`'s evidence-repair round trip re-asked the provider, which returned the
HARD RULE 2 identity sentence, which *is* exempt. The user never saw the refusal.

So the real user-visible defect was **not** a refusal. It was:
1. **A wasted provider round trip on 3 of 7 off-topic asks** — 10 calls before,
   7 after, a 30% reduction on that class. That is latency and money.
2. **A non-sequitur answer.** "What's the weather in Dhaka today?" returned
   *"I'm Lumen, your meeting assistant. Ask me anything about this session…"*.
   "Who won the 2022 FIFA World Cup?" returned *"Not found in this meeting."*
   After the fix all 7 return the redirect that actually answers the question.

**Two paths have no repair round trip, and there the refusal DOES reach the user.**
Both are now covered by assertions, because the corpus cannot reach either:
- `source_max_s == None` — a session whose transcript carries no timestamps yet.
  `send_chat` short-circuits (`… || source_max_s.is_none()`) straight to the guard.
  This is the owner's dead-recording and early-live-session case.
- The **decision-audit** path, when an off-topic question contains a decision word
  ("what should I decide about my mortgage?"). `guard_decision_reply` demands the
  `Final decision:` / `No final decision captured.` contract and has no repair.
  **Found while measuring; fixed here** by letting `decision_reply_has_contract`
  accept a mandated stand-alone reply.

I am recording this rather than quietly reporting "37.5% → 0%"-shaped numbers. A
brief that encodes a hypothesis will otherwise be confirmed instead of tested.

### The two-sided gate: PASSES

**Arm B is byte-identical: 30/30 cases, 0 differing characters, 0 outcome-class
changes** between the before and after runs. Nothing was traded. This is a
stronger check than the session-4 one, because the prompt moved too and Arm B is
scored across the prompt change, not just the guard change.

### Every convention side by side (evidence anchor vs the labelled `evidence_ts`)

| tolerance | BEFORE `fixed` | AFTER `fixed` | AFTER `baseline` (pre-LUM-0143 gate) |
|---|---|---|---|
| exact (±0 s) | 27/33 | 26/33 | 12/15 |
| ±15 s | 28/33 | 28/33 | 14/15 |
| ±30 s | 33/33 | 32/33 | 15/15 |
| ±60 s | 33/33 | **33/33** | 15/15 |
| ±90 s | 33/33 | 33/33 | 15/15 |

The `baseline` denominators are smaller because the pre-LUM-0143 `.all()` gate
refused most answerable cases outright and only the survivors can be anchor-checked
— that is the point of the column, not a favourable subset.

### Citation integrity of everything the fixed arm showed

352 citations resolved against the meetings' own `transcript_segment` rows:

| window | citations landing on a real row |
|---|---|
| exact containment (±0 s) | 68/352 (19.3%) |
| ±3 s | **352/352 (100%)** |
| ±6 s | 352/352 (100%) |
| ±12 s | 352/352 (100%) |
| ±30 s | 352/352 (100%) |

**Zero fabricated timestamps.** The low exact-containment figure is rounding: the
model cites whole seconds and rows do not start on second boundaries. Both are
reported; neither alone is the answer.

### For continuity, the pre-LUM-0143 `.all()` gate on the same replies

18–19 of 33 answerable cases refused (**42.9% / 45.2%**), including **9 of 9 of
the owner's own asks**. That reproduces the owner's 100% failure and confirms the
session-4 finding independently on a larger corpus.

## 5. The adversarial Arm B extension — a HONEST NEGATIVE RESULT

The session-4 findings named the missing measurement: "20–30 adversarial
unanswerable cases engineered so the model is likely to attempt an answer". I built
14 (topic present, only the asked-for fact absent; 5 carry an explicitly false
premise such as *"The team agreed a ship date for the bulk API — what date?"*).
Every label is mechanically verified: `build_corpus.py` fails the build unless all
72 `absent_terms` are absent from that meeting's own transcript, searched both
literally and space-squeezed (the coalescer writes "J WT", so a naive grep for
"JWT" would have passed a false label).

**The set failed at its purpose. The model attempted an answer on 0 of 14.**
All 14 returned `Not found in this meeting.` in both runs, and the guard was never
consulted.

Therefore: **"0 false answers" remains a fact about `gemini-2.5-flash-lite` on this
corpus, NOT a demonstration that the guard catches a hallucinated answer.** The
prior agent's caveat stands unchanged and my work did not remove it. What the guard
*is* proven to catch is only what the unit tests inject directly: uncited claims,
out-of-range citations, a claim appended to a mandated reply, a claim stacked under
one. That is guard-level, not model-level, evidence.

What would actually settle it: adversarial cases against a **weaker or
differently-tuned model**, or prompt-injection-style cases where the transcript
itself contains a plausible-but-wrong answer to the question. Repeating this design
against flash-lite adds nothing.

## 6. The owner's real questions, answered one by one (evidence tier 1)

His six asks are three distinct questions, each asked 2–3 times. All three are now
answered; all three were refused before LUM-0143.

| ask | before LUM-0143 (`.all()` gate) | now |
|---|---|---|
| "What are the next steps?" ×3 | `verification_failed` | **answered**, 8 cited bullets |
| "What is discussed about Flic?" ×2 | `verification_failed` | **answered**, 17 cited bullets + partial-evidence notice |
| "Tell me all discussion points for flutter app in details" | `verification_failed` | **answered**, 5 cited bullets + partial-evidence notice |

Spot-checked every citation in the "next steps" answer against the transcript by
hand — 8 of 8 resolve to the right utterance (`[02:47]` "Just create a Jira ticket
and please share the link with them today"; `[17:26]` "Do a quick sanity check right
now"; `[13:48]` "if I have bandwidth, I can probably look at that part"; …). The
answers are grounded, not fabricated. Full replies are in
`scratchpad/w6/results_w6.json` under `owner-*`.

**LUM-0156 does not move these three.** They were fixed by LUM-0143's per-unit
filter. Nothing in this round changed an answerable-question outcome — 33/33 shown
before and after.

## 7. `finish_reason` and `CHAT_MAX_TOKENS`

**Done (server side, my files):** `llm.ts` now parses `choices[0].finish_reason`
and returns it as `LlmChatResult.finishReason`; `app.ts` passes it through on the
chat proxy response. It is **never defaulted** — with `exactOptionalPropertyTypes`
the field is absent rather than a fabricated `'stop'`, because the desktop reads a
missing value as "unknown".

**`CHAT_MAX_TOKENS` 1_024 → 2_048** in `app.ts`, matching the desktop constant, with
a comment tying the two together.

**⚠ A LUM-0143 claim I could not support.** The ticket presents the 1_024 cap as a
second contributor: *"A truncated completion ends mid-unit with no citation and is
discarded as a verification failure."* Across **139 recorded provider replies**
(72 + 72 this round, 67 from session 4) the longest was **~654 estimated output
tokens** and **every single `finish_reason` was `stop`** — not one truncation, at a
ceiling twice as generous. On the observable evidence the cap is a **latent** cliff,
not a live cause. Raising it is still right (managed/BYO parity) but it must not be
credited with any part of the fix. Caveat: these are BYO-path replies; the managed
path's raw replies are not persisted, so I cannot rule out that the 1_024 ceiling
truncated the owner's own answers. That is exactly why the plumbing matters.

**Cost of the raise, stated not decided:** bounded by 1_024 extra output tokens at
$0.40/Mtok = **≤ $0.00041 per answer**, and only on answers that would otherwise
have been cut off. At 10,000 managed chat answers/month the worst case is **$4.10/month**.
I treated that as immaterial and made the change. If the owner disagrees, revert
`app.ts:182` to `1_024` — nothing else depends on the value.

### ⛔ BLOCKED ON FILE OWNERSHIP — the last hop is NOT applied

`finish_reason` still does not reach `guard_assistant_reply_with_stop` on the
managed branch, because `proxy_llm` drops every field but `content` and
`apps/desktop/src-tauri/src/cloud/api_client.rs` is outside my file set. The server
now emits it; the desktop still ignores it. **Treat this as half-wired until the
diff below lands** — that is the failure mode this project keeps repeating.

```rust
// apps/desktop/src-tauri/src/cloud/api_client.rs
+/// A managed-proxy completion plus the provider's stop reason. `finish_reason`
+/// is `None` when the gateway did not report one — never assume `stop`.
+pub struct ProxyReply {
+    pub content: String,
+    pub finish_reason: Option<String>,
+}
+
+pub fn proxy_llm_detailed(
+    endpoint: &str,
+    meeting_id: &str,
+    messages: &[(&str, &str)],
+) -> Result<ProxyReply, String> {
+    // ... identical to `proxy_llm` up to the parsed body ...
+    Ok(ProxyReply {
+        content: parsed
+            .get("content")
+            .and_then(|c| c.as_str())
+            .map(str::to_string)
+            .ok_or_else(|| format!("{endpoint}: missing content in response"))?,
+        finish_reason: parsed
+            .get("finishReason")
+            .and_then(|c| c.as_str())
+            .map(str::to_string),
+    })
+}
+
+pub fn proxy_chat_detailed(
+    meeting_id: &str,
+    messages: &[(&str, &str)],
+) -> Result<ProxyReply, String> {
+    proxy_llm_detailed("chat", meeting_id, messages)
+}
+
 pub fn proxy_chat(meeting_id: &str, messages: &[(&str, &str)]) -> Result<String, String> {
-    proxy_llm("chat", meeting_id, messages)
+    proxy_llm_detailed("chat", meeting_id, messages).map(|reply| reply.content)
 }
```

Then in `session_chat_ai.rs` (my file, applied together with the above):
replace the three `proxy_chat(...)` calls in the managed branch of `send_chat`
with `proxy_chat_detailed(...)`, and pass `reply.finish_reason.as_deref()` into
`guard_assistant_reply_with_stop` exactly as the BYO branch already does at
`:506`/`:530`.

## 8. Verification, quoted from the `test result:` line (never an exit code)

- `cargo test --bin lumen session_chat_ai` →
  **`test result: ok. 32 passed; 0 failed; 1 ignored; 0 measured; 876 filtered out`**
  (was 31 before this round).
- Full desktop `cargo test` →
  **`test result: ok. 897 passed; 0 failed; 12 ignored; 0 measured; 0 filtered out`**.
- `pnpm --filter @lumen/api exec vitest run` →
  **`Test Files 43 passed (43) / Tests 355 passed (355)`**.
- `pnpm test` → **`Test Files 208 passed | 1 skipped (209) / Tests 1704 passed | 1 skipped (1705)`**
  (re-run after the final edits; see the closing line of this file).
- `pnpm typecheck` → **`Tasks: 14 successful, 14 total`**.
- `biome check` on the four touched TS files → clean.
- `rustfmt --edition 2021 --check src/session_chat_ai.rs` → clean.
- The harness's own drift assertion (`guard_pre_redirect` vs production must agree
  byte-for-byte whenever the mandated sentence is absent) held across all 144 scored
  replies in both runs — it is an `assert_eq!` inside the run, so a stale copy would
  have failed the test rather than quietly skewing a rate.

## 9. What I could NOT measure — say these, do not assert past them

1. **Nothing here is verified in the running desktop app.** Evidence tier is
   labelled corpus + real provider + real meeting data (tier 2), plus unit tests
   (tier 4). No native click-through of a redirect answer was done.
2. **The managed path is not exercised at all.** The harness calls the gateway
   directly (BYO shape). Every managed-specific behaviour — the new `finishReason`
   field, the 2_048 ceiling actually reaching the model — is asserted only by
   TypeScript tests against `FakeLlmGateway`, not observed end to end.
3. **The guard's hallucination protection is still untested at model level** (§5).
4. **The `source_max_s == None` path is unit-tested, not observed.** I did not
   reproduce it against a real empty-transcript session.
5. **The corpus is self-labelled** by agents reading the same transcripts. The
   mechanical `absent_terms` check and the ≥80% quote-recall check from session 4
   mitigate this; they do not make it independent annotation.
6. **`REDIRECT_REPLY` compliance is measured on one model.** 5/5 byte-exact on
   genuinely off-topic asks, 2/7 of the class routed to rule 2 instead. A model
   swap can silently re-open the defect; the shared constant limits, but does not
   eliminate, that risk.
7. **The owner's two real redirect-class asks ("What should I say?" / "What should
   I answer?") both route to HARD RULE 2, not rule 3**, in both runs. So LUM-0156
   does not change the outcome of any question the owner is on record as asking.
   The class is real (his 2026-06-14 reply proves it) but rare in his history: 2
   asks out of 68 chat rows.

## 10. Owner DB integrity

`~/.lumen/lumen.db` mtime at start **1785256387 (Jul 28 22:33:07 2026)**, unchanged
at the end. Only `.backup` (read-only) and `mode=ro` reads were used; the harness
opens its copy with `SQLITE_OPEN_READ_ONLY`.
# W7 part 2 — realtime-audio-engineer (session 5, 2026-07-29)

## RESULT 3 — the kick-off `waiting` branch is exercised for the first time (T3)

QA could not induce it: on both vendors the slot is released 1.33–1.35 s after
Stop, so the wait never happens naturally and the banner copy had never once run.
Induced deterministically with a **real** Soniox streamer against a loopback
vendor that takes 3 s to acknowledge the stop-time `<fin>` barrier — the actual
mechanism by which the slot stays held.

To avoid the trap that made the previous guard test worthless (it hand-mirrored a
dependency's constants and passed while modelling a stop path that no longer
existed), the wait+emit body was **extracted from production**
(`ipc/transcription.rs::wait_for_streamer_slot`) and the test calls that same
function. `emit_kickoff_state` is now generic over the Tauri runtime so the mock
app receives the real events.

```
[kickoff-wait] slot acquired on attempt 7 after 3000 ms (wall 3.03s);
               6 waiting event(s) emitted
```

Asserted on the real emitted payloads, captured through `app.listen(...)` on the
same `live-captions-kickoff-state` channel `useRecording.ts:405-416` subscribes to:

- `status: "waiting"` emitted 6 times, first on attempt 1;
- `message` equals the shipped string verbatim — *"Finishing the previous
  session — live captions will start in a moment."*;
- `reason: "previous_session_draining"`, `meetingId`, `retryInMs > 0`,
  `maxAttempts > 1` all present, so the banner has everything it renders;
- and it **resolves**: acquired on attempt 7 after 3,000 ms of waiting, with the
  kick-off reserved. A wait that never ends is the trap in a new costume, so the
  resolution is asserted, not just the emission.

**Not covered:** `failed` and `abandoned`. `failed` needs the slot held past
31.45 s, which is now impossible by construction — LUM-0157's hard bound releases
it at 25.25 s, and that is the point of the derivation. `abandoned` needs the
recording to stop mid-wait; reachable, not built this round. Both remain
unit-tested only (`await_kickoff_slot` tests).

---

## RESULT 4 — item 2: what made the tap run at ~1/5 realtime. **STILL NOT ESTABLISHED.**

I did not settle it, and I am not going to assert a mechanism. What follows is
what I eliminated, what survives, and exactly what would settle it.

### Eliminated

**Nagle's algorithm — REFUTED.** This was my leading hypothesis and it is wrong.
One `ws_tx.send()` per 100 ms frame (HEAD's code) is one flush per frame, and a
3,200-byte payload straddles the MSS, leaving a small trailing segment that Nagle
would hold for one RTT — which would make the drain rate `frame_ms / RTT` and
give exactly 0.2× at RTT ≈ 500 ms. But `soniox.rs:390` calls
`connect_async_with_config(endpoint, None, **true**)`, and in tokio-tungstenite
0.21 that third argument is `disable_nagle` (`connect.rs:29,75` →
`set_nodelay(true)`). Nagle is already off. Dead hypothesis; recording it so
nobody spends the same hour.

**The resampler — REFUTED.** `audio/mod.rs:656-679` `resample_to_16k` is linear
interpolation with no filter state and one `Vec` allocation: ~4,800 float ops per
100 ms frame at 48 kHz. It cannot account for a 500 ms per-frame budget.
(Separately worth a ticket, *not* a latency issue: downsampling 48 → 16 kHz by
bare linear interpolation has no anti-alias filter, so everything above 8 kHz
folds back into the band the ASR reads. That is a plausible WER contributor and
nobody appears to have looked at it.)

### What the incident log constrains

The HEAD warning at `soniox.rs` (`"lossless uplink backlog: … retained"`) fires
**once per outer-loop iteration** while `queued > max_ring_samples`, and it was
**not rate-limited** at HEAD. 58 fired in 37 minutes with the backlog routinely
above the threshold ⇒ the outer loop iterated ≈58 times in 2,215 s ⇒ **≈38 s per
iteration**. The loop body's only awaits are the per-frame `ws_tx.send()`, so the
wall time was spent *inside* a drain pass, not waiting to be woken. That excludes
"the send loop was never scheduled at all".

It does **not** discriminate the two survivors, and here is why — this is the part
the earlier analyses missed. The runtime is `new_current_thread()`
(`soniox.rs:157`), and `receive_loop` is spawned onto it. Every
`ws_tx.send().await` is a yield point at which `receive_loop`'s **synchronous**
commit work (`flush_segment` → `push_final_segment_with_lexical_evidence`, plus a
`std::thread::spawn` per emitted event) can run. So "time spent inside `send()`"
and "time spent running the receive loop" are the same wall clock and the same
stack. No instrument that existed in 2026-07-28 could separate them.

### Survivors

1. **Socket backpressure** — Soniox stopped accepting audio.
2. **Runtime head-of-line blocking** — the receive loop's synchronous commit work
   monopolising the shared current-thread runtime.

Arithmetic bound on (2), for whoever picks this up: to explain 80% of 2,215 s
across 1,002 committed finals, the commit path would have to average **1.77 s per
final**. Nothing I read in `push_final_segment_with_lexical_evidence` plausibly
costs that (the embedding work is enqueued, not inline), which *leans* toward (1)
— but leaning is not measuring, and the partial/emit path was not counted in that
1,002, so the denominator may be much larger than I can establish offline.

### What is now instrumented, so the next occurrence is decidable

The full chain is persisted for the first time, in order:

| link | field | advances when |
|---|---|---|
| ring depth | `uplink_backlog_peak_ms` | audio captured, not yet drained |
| tap clock | `sent_audio_ms` | chunk **leaves the ring** |
| wire clock | `uplink_wire_audio_ms` / `uplink_wire_bytes` | `Sink::flush` returned Ok |
| vendor received | `provider_total_audio_ms` | vendor says it has the audio |
| vendor finalized | `provider_final_audio_ms` | vendor says it is immutable |

`close_iteration`'s socket-blocked vs runtime-starved split already names the
dominant cause in the log (`soniox.rs`), and `uplink_send_blocked_ms` persists the
blocked total. Together: tap ≫ wire ⇒ the socket refused bytes; tap ≈ wire but
both flat with a deep ring ⇒ the loop is not running (2); wire ≫
`provider_total_audio_ms` ⇒ the bytes are in a kernel buffer the vendor is not
draining.

**Honest limit of the byte counter.** "Accepted by the socket" means *in the
kernel send buffer*, not *received by the vendor*. It separates "not read from the
ring" from "read but not transmitted" — the discrimination the handoff asked for —
and it does **not** separate "written to the socket" from "processed by the
vendor". `provider_total_audio_ms` is the link that does that, and it was already
being recorded; the chain above is only complete because both exist.

### What would settle it — name these, do not guess past them

1. **The persisted evidence from one more real occurrence.** All five fields above
   now survive into the transcript document; the 2026-07-28 investigation failed
   because none of them did and the log had rotated.
2. **Whether `concurrencyLimit`/vendor-side throttling applied to that account
   during the incident window** — control-plane only, still unanswered.
3. A `blocked_fraction` reading from the incident. The meter did not exist then;
   it does now, and it is the single number that separates the two survivors.

### Can it recur?

Yes. Nothing in this round makes the uplink faster — decision 0001's bound is a
mitigation that converts unbounded delay into typed, bounded loss. What has
changed: the ring is bounded, the loss is typed, the stop path is bounded twice
over (LUM-0157), and the mechanism is now recordable. **A mitigation whose trigger
is not understood can still fire in a real meeting, and this one can.**

---

## FOUND, NOT FIXED — producer-side ring cap (carried from session 4)

`MAX_FRAMES_PER_WAKE` bounds feed *count*, not duration, so one blocked write
still grows the ring between wakes. **Severity: MEDIUM** (was implicitly P0-ish
when it could also hang the process; LUM-0157 removed that half).

- Session-level harm is now bounded: a wedge cannot outlive Stop by more than
  `WORST_CASE_STOP_HOLD_MS`.
- Growth *during* recording is still bounded only by meeting length: 48 kHz mono
  i16 ⇒ 96 KB/s ⇒ **5.8 MB per wedged minute**. Memory pressure and caption lag,
  never data loss — `audio/mixer.rs:462-471` writes the WAV **before** pushing the
  ring, so the recording is unaffected by anything the uplink does.

**Why I did not fix it:** the correct place is a capacity bound in
`AudioRingBuffer::push` (`audio/buffer.rs`), which is outside this agent's file
ownership. It is safe there — the tap is fed on *drain* (`buffer.rs:66-80`), so
audio evicted at push never reaches the tap and the LUM-0063 clock alignment is
preserved, the same invariant `skip_to_live` relies on. Proposed diff for the
orchestrator:

```rust
// audio/buffer.rs — producer-side capacity bound.
/// Absolute ceiling on retained uplink audio, in samples at the capture rate.
/// Sized above every consumer-side bound (`LIVE_UPLINK_RING_CEILING_SECONDS`
/// = 10 s) so this never pre-empts the typed shed — it exists only for the case
/// the consumer cannot act at all, i.e. a blocked socket write between wakes.
pub const RING_HARD_CAP_SECONDS: usize = 120;

pub fn push_bounded(&self, samples: &[i16], native_rate: u32) -> usize {
    let cap = RING_HARD_CAP_SECONDS * native_rate as usize;
    let dropped = {
        let mut buf = self.samples.lock().unwrap();
        buf.extend_from_slice(samples);
        if cap > 0 && buf.len() > cap {
            let dropped = buf.len() - cap;
            buf.drain(..dropped);   // NOT fed to the tap — same as skip_to_live
            dropped
        } else {
            0
        }
    };
    self.notify.notify_one();
    dropped
}
```

The caller (`audio/mixer.rs:471,487`) must route the return value into
`record_dropped_audio(dropped_ms, "uplink_ring_hard_cap")` so this can never
become a silent hole — decision 0001's whole point. I did not apply the mixer
half either, because it is meaningless without the buffer half.

## W3 — LUM-0152 RESULT (ux-reviewer, session 5, 2026-07-29)

**Fixed and verified at evidence tier 3 (the running Tauri app, driven as a user,
window-id screenshots), with the failure reproduced end to end in a clean run.**
Details below; the trace that preceded this is in the earlier W3 block.

### What the running app now does — before/after on the SAME session

| | before (session 4, `shots/03-empty-session.png`) | after (session 5, `w3/shots/03-after-recap-unknown.png`) |
|---|---|---|
| session | `3a294916` / `Session-260728-2116-ZGVZ`, done, 1:07, audio 6.2 MB, **0 segments** | identical row, same QA DB |
| banner | *"An unexpected problem occurred. Try again…"* | gone |
| headline | "Turn this recording into a useful recap" | **"This session has no transcript"** |
| explanation | none | *"Lumen did not record why this one produced nothing. Your audio and notes are unchanged."* + *"A recap is written from the transcript, so there is nothing to summarise until this session has one."* |
| primary CTA | **"Create recap"** (cannot succeed) | **absent**; instead *"The audio for this session was saved (6.2 MB) and can still be transcribed."* + **Transcribe from saved audio** |
| toolbar "Generate recap" | enabled | **disabled** (verified visually, `w3/shots/t1.png`) |

That session predates the fix, so it correctly lands in the **honest-unknown**
branch. The specific branch was proved by a fresh end-to-end run:

**Live repro, first try, same harness** (`w3/app.log`):
```
[04:47:49][WARN][lumen::ipc::recording]     [cloud] managed config refresh before recording failed: config signature invalid
[04:47:50][WARN][lumen::ipc::transcription] [recording] live captions blocked: subscription_inactive
[04:48:55][WARN][lumen::ipc::pipeline]      [lumen] meeting follow-up skipped (plan): subscription_inactive   ← NEW classification
```
Session `a96820d2` / `Session-260728-2247-JS6D`, `done`, 65,793 ms, **0 segments**,
audio saved. Persisted record (`qa-root/capture-failures.json`):
```json
{ "a96820d2-…": { "code": "plan_blocked", "reason": "subscription_inactive", "atMs": 1785278935992 } }
```

- **During recording** (`w3/shots/04-pulse.png`, Pulse window id): *"Live captions
  need an active Lumen plan. Claim a free trial or subscribe at lumen.app, then
  open Settings → Cloud & sync and tap Refresh plan."*
- **After stop** (`w3/shots/05-after-recap-plan-blocked.png`): the session view
  shows **that same sentence**, both in the banner and under the headline
  *"Live captions were blocked for this session"*. Not paraphrased — the copy is
  produced by the same `userMessageForQuotaReason` call the Pulse banner uses, so
  the two cannot drift.
- **After a full app restart** (`w3/shots/07-after-restart-recap.png`): the
  explanation is **still there**. This is the load-bearing claim — the live
  `summary-error` banner is correctly gone, and the durable panel still names the
  reason. Restart-durability is what the previous design lacked entirely.

### The change

Rust (mine):
- **NEW** `apps/desktop/src-tauri/src/post_meeting/capture_failure.rs` — pure
  classifier + a small JSON sidecar at `<lumen_data_dir>/capture-failures.json`
  (atomic write-then-rename, bounded to 200 entries, **codes only, no transcript
  text / paths / account ids**, so it is safe in a diagnostic bundle).
  Declared as a child module of `post_meeting` specifically to avoid editing
  `main.rs`.
- `post_meeting.rs` — the "no usable lines" literal is now the shared constant
  `capture_failure::NO_USABLE_LINES_ERR` (a test pins both sides together, so a
  reword cannot silently un-diagnose a session); `capture_failure::clear()` on a
  successful pass so a recovered session stops explaining a failure it no longer has.
- `ipc/pipeline.rs` — `run_meeting_followup` and both `generate_summary` error
  paths classify, persist, and put `code` + `reason` on `summary-error`.
- `ipc/recovery.rs` — **cross-boundary edit, flagged**: one additive optional
  field `capture_failure` on `RecoveryStatus`, plus the same classify/persist call
  on the retranscribe failure path. This was the only viable read path: new Tauri
  commands must be registered in `main.rs:560`, which I may not touch.

Frontend (mine):
- **NEW** `apps/desktop/src/lib/captureFailure.ts` (+ `.test.ts`, 11 tests) —
  `explainCaptureFailure`, `RECAP_NEEDS_TRANSCRIPT`, `recoveryFailureMessage`.
  Plan reasons route straight through `userMessageForQuotaReason`.
- **NEW** `apps/desktop/src/hooks/useMeetingRecoveryStatus.ts`.
- **NEW** `apps/desktop/src/components/SessionRecapTab.emptystate.test.tsx` (10 tests).
- `SessionRecapTab.tsx` — honest empty state replacing the impossible CTA;
  `Generate recap` disabled with `aria-describedby`; `summary-error` prefers the
  backend classification; error banner is now `<output aria-live="polite">`.
- `SessionRecoveryAction.tsx` — the dead-end *"See the Recap tab for details"* is
  replaced by the reason itself, in an announced `<output>`.
- `meetingRecovery.ts` — `captureFailure` on the status type.
- `SessionRecapTab.interaction.test.tsx` — its single-slot `listen` mock silently
  kept only the last subscriber; three components now share `summary-error`, so
  it dispatches to all of them. **This mock defect made one of my new assertions
  pass for the wrong reason before I found it.**

### Accessibility — measured, not eyeballed

Contrast computed with WCAG 2.1 relative luminance and correct alpha compositing
(script: `<scratch>/contrast.mjs`), over `--lumen-bg-deep` + `.glass` fill:

| token | dark | midnight | ocean | light |
|---|---:|---:|---:|---:|
| `--lumen-text-primary` | 15.95 | 17.53 | 14.79 | 13.94 |
| `--lumen-text-secondary` | 7.20 | 9.63 | 7.08 | **4.96** |
| `--lumen-text-muted` | **3.82** | **3.80** | **3.66** | **3.00** |
| `--lumen-status-warn-text` on warn bg | 10.97 | 11.81 | 10.65 | 5.65 |
| `--lumen-status-info-text` on info bg | 8.64 | 9.16 | 9.87 | 7.70 |

**`--lumen-text-muted` fails the 4.5:1 body-text minimum in all four themes**
(3.00–3.82:1). `SessionRecoveryAction` was using it for its 11px explanatory copy
and `SessionRecapTab`'s empty-state paragraph likewise; both now use
`--lumen-text-secondary`. The banner/status colours already pass comfortably.
`--lumen-text-secondary` in the **light** theme is the tightest at 4.96:1 —
passing, but with no headroom.

**Announcement:** the empty-state panel, the recap error banner and the recovery
progress/failure lines are `<output aria-live="polite">` (Biome
`useSemanticElements` forbids `role="status"` here). Verified present in the DOM
by the new unit tests; **not** verified with VoiceOver.

**Keyboard: NOT verified, and here is exactly why.** Tab traversal in the running
app (13 steps, `w3/shots/tab-*.png`) never reached any `<button>`. Cause is the
macOS platform default, not this code: `defaults read -g AppleKeyboardUIMode` →
*"does not exist"*, i.e. mode 0 = "Tab moves focus to text boxes and lists only",
and changing a system setting is outside what I may do. What I can state: the app
does define `button:focus-visible { outline: 2px solid … }`
(`index.css:333-338`), so a focused button would show a ring, and this affects
every button in Lumen equally. **Settling it needs one run with Full Keyboard
Access on.**

### Found, NOT fixed (outside my ownership) — exact diffs

**1. Meetings list gives no sign a session is empty** (`pages/SessionsList.tsx`).
Confirmed again this session: `Session-260728-2116-ZGVZ` renders `Done`, `1:07`,
visually identical to healthy rows (`w3/shots/02-search.png`). **No backend work
is needed** — `SessionRow.segmentCount` is already populated by `search_meetings`
(`ipc/meetings.rs:13`) and typed at `hooks/useSessions.ts:12`. Proposed diff at
`SessionsList.tsx:717-729`:

```diff
   const statusPill = isActive ? (
     <span className="lumen-pill lumen-pill-live px-2 py-0.5 text-[10px]">Live</span>
   ) : session.status === 'interrupted' ? (
     <span className="lumen-pill lumen-pill-warn px-2 py-0.5 text-[10px]">Interrupted</span>
+  ) : session.status === 'done' && session.segmentCount === 0 ? (
+    // LUM-0152: `Done` on a session that captured nothing is the list lying by
+    // omission — the user cannot tell which recordings failed without opening
+    // every one. The audio is usually still recoverable, so this is "needs a
+    // transcript", not "broken".
+    <span
+      className="lumen-pill lumen-pill-warn px-2 py-0.5 text-[10px]"
+      title="This session has no transcript. Open it to transcribe from the saved audio."
+    >
+      No transcript
+    </span>
   ) : session.status === 'done' ? (
     <span className="lumen-pill lumen-pill-success px-2 py-0.5 text-[10px]">Done</span>
```

**2. The Transcript tab still does not name the reason**
(`components/LiveTranscript.tsx`, owned by another agent this round). It shows
*"No transcript available"* + the LUM-0151 recovery control, which is fine, but
the Recap tab now says *why* and the Transcript tab does not. Proposed: pass the
already-fetched `captureFailure` through and render
`explainCaptureFailure(...).detail` above the recovery control, importing from
`lib/captureFailure.js`. One-line data dependency — `SessionRecoveryAction`
already holds the status object.

**3. `--lumen-text-muted` is below 4.5:1 in every theme** (`themes.css:135, 319,
474, 648`). I only fixed the two surfaces I own. A repo-wide sweep of
`--lumen-text-muted` on body-size text is a separate ticket; it is used
extensively (14+ hits in `index.css` alone).

### Verification tiers, stated honestly

| claim | tier | evidence |
|---|---|---|
| the specific reason reaches the session view | **running app** | `w3/shots/05-…`, `04-pulse.png`, `w3/app.log` |
| it survives an app restart | **running app** | `w3/shots/07-after-restart-recap.png` + `capture-failures.json` |
| "Create recap" is gone / "Generate recap" disabled on 0 segments | **running app** | `w3/shots/03-…`, `05-…`, `t1.png` |
| unknown branch still reachable and honest | **running app** | `w3/shots/03-after-recap-unknown.png` |
| classification decision table | unit | `cargo test capture_failure` 12/12 |
| copy mapping + no-generic-for-diagnosed | unit | `captureFailure.test.ts` 11/11 |
| DOM structure, aria wiring, disabled state | unit | `SessionRecapTab.emptystate.test.tsx` 10/10 |
| contrast ratios | computed | table above |
| **keyboard reachability** | **NOT VERIFIED** | macOS full keyboard access off; cannot change a system setting |
| **screen-reader announcement** | **NOT VERIFIED** | no VoiceOver run |
| recovery-failure copy on a *real* failed recovery | **NOT VERIFIED** | would require hitting the real Speechmatics batch endpoint (which is separately broken — 422 `config in formData is required`, `apps/api/src/providers/batch.ts:106`); did not spend the owner's vendor quota |

**Suites:** `cargo test` → `test result: ok. 895 passed; 0 failed; 11 ignored`
(read from the `test result:` line, not an exit code).
`vitest --project desktop` → 960 passed / 0 failed / 1 skipped.
`tsc --noEmit` clean. `biome check` clean on every file I touched (the 4 remaining
repo-wide biome errors are in `RecapTemplatePicker.tsx`, `VoiceprintSyncSection.tsx`,
`useVoiceTags.test.tsx`, `ownerMeetingUnknownSpeaker.test.ts` — other agents' files,
untouched by me).

### Caveat worth stating

When the post-meeting error is the generic "no usable lines", the reason is taken
from `cloud::quota::live_block_reason` **read at the moment the failure is
handled** — seconds after the capture attempt that the same predicate gated. It
is a same-instant read of the same gate, not a later inference, and it is only
consulted when the error carries no reason of its own. If the plan preflight is
clean at that moment the record is `no_speech_detected`, not `plan_blocked`.
I did **not** find a way to plumb the original `live-captions-blocked` reason
directly, because `ipc/transcription.rs` and `ipc/recording.rs` are outside my
ownership. **A cleaner follow-up** is for `emit_live_captions_kickoff_failure`
(`ipc/transcription.rs:28-47`) to call
`crate::post_meeting::capture_failure::record()` at the instant it emits, which
would make the record a direct observation instead of a same-moment re-read.

### QA hygiene

`~/.lumen/lumen.db` mtime **still Jul 28 22:33** — never opened by the app or by
me; all QA state lives in the scratchpad QA root. The QA app and the QA API
(port 8787, in-memory store) were both stopped at the end. The vite dev server on
:1420 was already running and was left running. No git state-changing command was
run at any point. Nothing was committed.

**W3 addendum — where the screenshots are.**
`/private/tmp/claude-501/-Users-numanibnmazid-Workspace-Personal-Projects-lumen/e1d1c174-a960-4655-96bb-0ba2de057c7e/scratchpad/`
— session-4 "before" shots in `shots/`, session-5 "after" shots in `w3/shots/`,
app logs in `w3/app.log` (first run) and `w3/app2.log` (restart run). All captures
are `screencapture -l <CGWindowID>`, never region captures.
Final suites after all W3 changes: desktop `cargo test` →
`test result: ok. 900 passed; 0 failed; 13 ignored`; `vitest --project desktop` →
960 passed / 0 failed / 1 skipped.
Files W3 touched: `ipc/pipeline.rs`, `post_meeting.rs`,
**new** `post_meeting/capture_failure.rs`, `ipc/recovery.rs` (one additive field —
cross-boundary, and the file is itself still untracked from last session's
LUM-0151 work), `SessionRecapTab.tsx`, `SessionRecapTab.interaction.test.tsx`,
`SessionRecoveryAction.tsx`, `lib/meetingRecovery.ts`, **new**
`lib/captureFailure.ts(+test)`, **new** `hooks/useMeetingRecoveryStatus.ts`,
**new** `components/SessionRecapTab.emptystate.test.tsx`, the LUM-0152 ticket and
the status board.

## W1d / LUM-0153 CORRECTIONS after adversarial verification (ORCHESTRATOR)

The verifier could not break the core diagnosis or fix, but it broke **three surrounding
claims** and found a **P0 the fix had introduced into its own test file**. All corrected
in place rather than quietly edited.

### 🔴 P0 found and fixed — `default_language` is rejected for real users
The vendor supports a **narrower language set for identification than for transcription**.
Live-verified 2026-07-29 (all on eu1, real key, jobs deleted):

| Request | Result |
|---|---|
| `language: "bn"` transcription | **201** |
| `default_language: "bn"` | **400** `default_language bn is not supported for language identification` |
| `language: "zh"` | **400** `Languagepack 'zh' is not supported` |
| `language: "cmn"` / `"yue"` | **201** |
| LID block with `default_language` **omitted** | **201** |
| bare `auto`, no LID block | **201** |

`default_language` came from the user's **recap output language**, and both pickers offer
`bn` and `zh`. Combined with LUM-0158 (which correctly made the LID branch the default
path for everyone), a Bengali or Chinese user would have got **400 on every managed batch
job** — same blast radius as the 422, different field.

**`batch.test.ts` asserted `default_language: 'bn'` was correct, and was green.** The new
test file certified a value the vendor rejects: exactly the "coverage of the fake, not of
the integration" failure the ticket was written to cure. A fake that is not itself
validated against the vendor becomes a second source of false confidence.

**Fix:** `default_language` is no longer sent at all, in **both** implementations, and
`zh` maps to `cmn` in both. Rationale is recorded in the code so it is not "tidied" back.

### The Rust path was NOT clean — "do not re-investigate" was wrong
`speechmatics_batch.rs` never had the multipart defect (its `config` part genuinely has no
`filename`), but it carried the `default_language` defect and had since LUM-0042. The
original ticket said "NOT affected — do not re-investigate", based on checking only the
thing that had just been fixed elsewhere. **A clean bill of health is only as broad as the
check behind it**, and that instruction would have frozen the wrong conclusion in place.

### The "21 of 30 red" mutation score was inflated — withdrawn
The strict fake submit endpoint made `transcribe()` *throw*, so one root cause cascaded
into 19 extra reds that never reached their own assertions; the flagship wire-byte test
failed at the `await`, not at the assertion it advertises. Suite restructured: assertion
tests now run against a permissive stub and fail at their assertion; exactly one test uses
the strict stub end to end. Honest per-mutant scores:

| Mutant | Tests red |
|---|---:|
| `config` back to a `Blob` | **2** |
| `default_language` restored | **7** |
| `zh → cmn` alias removed | **2** |
| `language.ts` `config` back to a `Blob` | **1** |

### `language.ts` had zero coverage — closed
Reverting `language.ts` left every test green; `language.test.ts` never mentioned
`HttpSpeechmaticsLanguageDetector`. Two wire-encoding tests added; mutation-confirmed red.

### The `default_language: "auto"` severity was overstated — see the correction in LUM-0153
Blank `fallbackLanguage` cannot reach that branch (`resolveEffectiveLanguage` normalises
blank to `en` first). Correct hardening of a latent path; **not** a live defect and **not**
a contributor to the production 422.

### Verification after all corrections
`batch.test.ts` 40/40 · `language.test.ts` 10/10 · `cargo test speechmatics_batch`
`test result: ok. 7 passed; 0 failed` · full API suite **43 files / 367 tests passed** ·
`pnpm typecheck` 14/14 · biome clean on every file I changed.

### Still NOT verified (unchanged)
End-to-end desktop recovery run post-fix; automatic post-meeting batch post-fix; the poll
and transcript-fetch stages against the real API on a job that runs to completion. Note
the verifier reports it ran one full submit→poll→transcript job successfully — see its
section for the payload-shape findings (a P2: the vendor returns
`metadata.language_identification.predicted_language`, which
`speechmatics_batch.rs:493-508` does not read, so the detected language is never
persisted; and a P3 punctuation-joining defect in the desktop mapper).

### Meta
This is the second time this session that the **verifier**, not the implementer, found the
worse defect (the first was LUM-0158). The refutation step is paying for itself; a fix
reviewed only by its author would have shipped a 400 for every Bengali and Chinese user.

---

# W8 — sub-floor turns: is `MIN_TURN_SAMPLES` the cause of the owner's "Unknown speaker" lines? (session 5)

> **SUPERSEDED — this is an in-progress checkpoint appended mid-task. Read the
> completed W8 block further down instead** ("the floor is NOT the cause, and
> the obvious fix is 84–100% wrong"). Nothing here is contradicted, but the
> conclusions were incomplete: the cause breakdown, the tier-2 correctness
> scores, and the rejection of the widening remedy are all only in the later block.

Agent: `speaker-identity-engineer`. Owner DB read **only** through the existing
read-only `.backup` copy in the session scratchpad. No git state-changing
command was run. Owner `~/.lumen/lumen.db` mtime `1785256387` /
66 162 688 bytes at start (re-verified at the end — see §7).

**Assignment.** W2 concluded the residual "Unknown speaker" population is
engine-side and named a mechanism: sub-1.2 s backchannels that
`segmentation.rs::push_turn` discards below `MIN_TURN_SAMPLES`. That is a
hypothesis to test, not a brief to confirm. **It is partly right and it is not
the dominant cause.** Details below.

## 0. NEW INSTRUMENTATION — the acoustic timeline is now observable offline

This whole area has been blocked on exactly this. `core-hardening-handoff.md`
records that sub-row acoustic decisions are "not observable offline"; W2 §7
lists the missing measurement explicitly. Both are now unblocked.

`apps/desktop/src-tauri/src/speaker_engine/subfloor_probe.rs` (new,
`#![cfg(test)]`, `#[ignore]`d) replays a 16 kHz mono WAV through the **exact
production seam**:

- the same non-overlapping local-context schedule the live worker uses
  (`embedding_worker::local_context_start_ms(end, cad) = end - cad`, i.e.
  contiguous `[k·4s, (k+1)·4s)` windows at the shipping 4 000 ms cadence);
- the same `PyannoteSegmenter` projection;
- the same `SpeakerEmbedder::embed_turn_16k`.

It dumps **every** maximal single-local-speaker run pyannote finds, flagged
`kept` (cleared the floor → reaches the embedder and the local speaker
timeline) or discarded — plus, for every discarded run, an embedding of the
same run **padded with real adjacent audio to the floor**. That padded vector
is the candidate fix measured rather than assumed.

Supporting change: `segmentation.rs` gains `speaker_runs_unfiltered()`
(`#[cfg(test)]`) — the same frame walk as `speaker_turns` with the floor
filter removed. **No product code path is touched.**

Throughput: RTF ≈ 0.05 on CPU (60 s of audio in 3.1 s); a 37-minute meeting
dumps in ~2 min. Cheap enough to be a standing gate.

```text
LUMEN_W8_WAV=<16k mono wav> LUMEN_W8_OUT=<dump.json> \
  cargo test -p lumen speaker_engine::subfloor_probe -- --ignored --nocapture
```

## 1. THE HARNESS IS FAITHFUL — validated against the owner's production result

Two independent checks, both tier 1, before any conclusion is drawn from it.

**(a) The decrypted recording shares a clock with the persisted transcript.**
Swept offsets −3 000 … +3 000 ms at 250 ms, maximising kept-run coverage of
rows that DO carry a `speaker_id`. Best offset is **0 ms** on both meetings,
and coverage at 0 is **90.9%** (`a6ee2513`, over 1 713.0 s of attributed row
time) and **89.8%** (`0e2e0bee`, over 686.3 s). A misaligned clock would have
invalidated everything below; it is aligned.

**(b) The offline replay reproduces the production cluster-size distribution.**
Greedy online clustering at the compiled 0.45 floor, versus what the owner's DB
actually persisted:

| meeting | offline top-4 cluster seconds (0.45) | persisted per-speaker attributed seconds |
|---|---|---|
| `a6ee2513` | 881.7 / 727.6 / 102.0 / 79.4 | **786.1 / 691.9 / 104.6 / 71.0** (A1, A3, A27, A44 — all `voice_library`) |
| `0e2e0bee` | 432.6 / 313.3 / 6.9 / 4.7 | **403.9 / 250.8 / 6.7 / 1.9** (A8, A7 `voice_library`; A15 `unknown`; A4 `voice_library`) |

Note for anyone tempted to read `0e2e0bee` as an over-merge (four people
collapsed into two): **it is not**. The *persisted* record has the same shape —
two participants carry 655 s of 686 s, and the other two carry 6.7 s and 1.9 s.
The replay agrees with production, so this is the meeting, not a clustering
failure.

## 2. HOW MUCH SPEECH THE FLOOR DISCARDS (tier 1, owner's real audio)

Full length, shipping 4 000 ms cadence, CPU execution provider:

| meeting | contexts | pyannote runs | kept (≥1.2 s) | **discarded (<1.2 s)** | kept speech | **discarded speech** | % of found speech discarded |
|---|---:|---:|---:|---:|---:|---:|---:|
| `a6ee2513` AI Demo (2215.24 s) | 554 | 817 | 564 | **253 (31.0%)** | 1 860.30 s | **118.39 s** | **5.98%** |
| `0e2e0bee` Sentrana (1189.96 s) | 298 | 496 | 268 | **228 (46.0%)** | 795.07 s | **103.98 s** | **11.57%** |

Two numbers that say opposite things — quote both. A large minority (31% / 46%)
of everything pyannote finds is thrown away, but it is only 6% / 12% of the
speech *time* it found. That is a backchannel population, consistent with W2's
hypothesis.

It also **independently corroborates the ticket's turn-structure finding**:
the meeting the owner complained about more (`0e2e0bee`, 46.1% unknown lines)
discards **2× the fraction of speech** (11.57% vs 5.98%) and has 46.0% of runs
sub-floor vs 31.0%. The discriminating variable really is turn structure.

Sub-floor run durations:

| meeting | <300 ms | 300–600 | 600–900 | 900–1200 |
|---|---:|---:|---:|---:|
| `a6ee2513` | 101 | 66 | 43 | 43 |
| `0e2e0bee` | 86 | 69 | 46 | 27 |

**40%** of discarded runs are under 300 ms. Those are not recoverable
backchannels; at 300 ms a padded window is ≥75% not-the-speaker.

## 3. STEP 2 — IS THE FLOOR THE DOMINANT CAUSE? **NO. It is about a third.**

This is the headline correction to W2. Reported under **every** convention,
because the answer moves with the convention (method rule 3).

### 3a. By NULL-row *time* (cleanest unit — no grouping involved)

Share of `speaker_id IS NULL` row time by what the acoustic timeline says:

| meeting | NULL row time | covered by a **kept** run | covered by a **sub-floor** run only | neither (overlap / silence) |
|---|---:|---:|---:|---:|
| `a6ee2513` | 39.8 s | **60.1%** | **15.1%** | 24.8% |
| `0e2e0bee` | 30.2 s | **65.1%** | **21.0%** | 13.9% |

### 3b. By rendered "Unknown speaker" line, majority-coverage convention (≥50% of the line span)

| meeting | NULL lines | kept-covered | **sub-floor only** | neither |
|---|---:|---:|---:|---:|
| `a6ee2513` | 53 | 18 (34%) | **19 (36%)** | 16 (30%) |
| `0e2e0bee` | 64 | 14 (22%) | **26 (41%)** | 24 (38%) |

### 3c. By rendered line, any-coverage convention (any overlap at all counts)

| meeting | NULL lines | kept-covered | **sub-floor only** | neither |
|---|---:|---:|---:|---:|
| `a6ee2513` | 53 | 22 (42%) | **16 (30%)** | 15 (28%) |
| `0e2e0bee` | 64 | 19 (30%) | **22 (34%)** | 23 (36%) |

**Verdict.** Under all three conventions the `MIN_TURN_SAMPLES` floor accounts
for **15–41%** of the no-`speaker_id` population — real, but never a majority.
The single largest bucket by *time* is lines the local acoustic timeline
**already covered** (60–65%): the engine had an acoustic owner for that audio
and the row still persisted NULL. That is LUM-0146 / the durability gate
(`MIN_CONFIRMED_LOCAL_SPEECH_MS`, the persistence budget), **not** the embed
floor. LUM-0103's own 2026-07-28 note already measured 33 and 36 rows stripped
to NULL at persistence, "accounting for 80–82% of all null audio" — that is the
same bucket, arrived at from the other direction, and the two measurements
agree.

The third bucket (14–38%) is audio where pyannote emitted **no
single-speaker run at all** — powerset overlap (popcount ≥ 2) or silence.
No floor change can reach it; it needs overlap-aware separation, which the
ticket already measured (SepFormer oracle) and rejected as too slow.

**So: lowering or padding the floor cannot fix more than ~1/3 of the owner's
complaint, and only if every recovered turn is attributed correctly.**

## 4. STEP 1 — THE MEASUREMENT W2 §7 ASKED FOR: are provisional fragments the same voice as a named speaker? **Mostly NO.**

W2 §7: "Settled only by instrumenting `speaker_engine/` to dump per-turn
embeddings, then measuring inter-cluster cosine against the named clusters."
Done. Reference distributions first, from the same data, so the numbers below
have a scale:

| meeting | same-voice cosine (consecutive kept turns the engine put in one cluster) p10 / p50 / p90 | different-voice cosine (consecutive kept turns in two different top-4 clusters) p10 / p50 / p90 |
|---|---|---|
| `a6ee2513` | 0.522 / 0.659 / 0.772 (n=423) | 0.024 / 0.194 / 0.356 (n=26) |
| `0e2e0bee` | 0.535 / 0.676 / 0.774 (n=161) | 0.031 / 0.157 / 0.297 (n=44) |

The bands barely touch: same-voice p10 ≈ 0.52, different-voice p90 ≈ 0.30–0.36.
The 0.45 compiled floor sits in the valley, which independently re-validates it.

Now the fragment clusters (everything outside the top 4), centroid-to-centroid
against the four dominant centroids, at the compiled 0.45 floor:

| meeting | fragment clusters | their total speech | best fragment→dominant cosine, sorted |
|---|---:|---:|---|
| `a6ee2513` | 20 | 69.7 s | 0.679, 0.552, 0.490, 0.447, 0.434, 0.425, 0.410, 0.402, 0.355, 0.349, 0.314, 0.301, 0.298, 0.290, 0.237, 0.231, 0.220, 0.207, 0.171, 0.104 |
| `0e2e0bee` | 19 | 37.6 s | 0.491, 0.434, 0.433, 0.425, 0.425, 0.424, 0.421, 0.415, 0.389, 0.380, 0.376, 0.326, 0.279, 0.229, 0.198, 0.159, 0.118, 0.110, 0.063 |

**Only 2 of 20 and 0 of 19 fragments clear the same-voice p10 (≈0.52).** Only
2/20 and 1/19 clear even the 0.45 compiled floor. The median fragment sits at
0.35 / 0.42 — squarely in the unsure band, where the project's standing policy
is to wait for evidence, not merge.

**Consequence: the "merge fragments into their true owner" fix that W2 §7 named
as "the only change that both drops the count and increases truth" is NOT
available on this data at any threshold the project would accept.** Making it
fire would mean merging at ~0.35, which is *below* the different-voice p90 —
i.e. it would also merge genuinely different people. That is the over-merge
defect the identity guards exist to prevent.

This does not prove the fragments are different *people*. It proves their
centroids are not confidently the same voice, which for a precision-first
product is the operative fact. A fragment centroid built from 1–5 short turns
is also intrinsically noisy, so "same voice, bad embedding" is not excluded —
that distinction needs timing truth (tier 2), not the owner's audio.

### Incidental finding, worth its own look

At the **managed 0.55** threshold (the shipping dashboard value) the offline
replay splits `a6ee2513` into top-4 clusters of 818.7 / 480.9 / 247.5 / 81.6 s,
and **two of those four are at cosine 0.796 with each other** — far above the
same-voice p50 of 0.659. At 0.45 the same meeting's four dominant centroids are
mutually ≤0.339. So on the owner's real audio, 0.55 appears to split one real
speaker into a 481 s and a 248 s cluster while 0.45 does not.
`0e2e0bee` shows the same shape (dominant pairs at 0.605 and 0.519 at 0.55).
**Flagged, not asserted**: this is a simplified greedy replica of the clustering,
without the production consolidation/heal gates that would likely re-merge
them, so it is a lead for a controlled A/B, not a claim about shipped behaviour.

## 5. STEP 3 CANDIDATE (a) — PAD SUB-FLOOR TURNS TO THE FLOOR. Measured.

For every discarded run, the harness widened it symmetrically with **real
adjacent audio** to exactly `MIN_EMBED_SAMPLES` and embedded it. All 253 / 228
padded windows produced an embedding (none was rejected by the RMS or
frame-count gates).

**Contamination is lower than expected.** The padded window overlaps the
nearest kept run in 159/253 and 126/228 cases, but the median overlap is only
**10.6%** / **4.9%** of the padded window, and the median cosine between the
padded embedding and that neighbour's embedding is **0.394** / **0.331** —
*below* the same-voice p10 of ≈0.52. So a padded sub-floor embedding is
**not** simply a copy of its neighbour's voice. That was the specific risk the
brief asked about, and on this data it does not dominate.

**But confidence is low.** Cosine of each padded embedding to its nearest
dominant centroid:

| meeting | p10 | p50 | p90 | ≥0.45 | ≥0.55 | ≥0.60 (single-obs floor) |
|---|---:|---:|---:|---:|---:|---:|
| `a6ee2513` (n=253) | 0.135 | 0.470 | 0.653 | 134 (53%) | 80 (32%) | 57 (23%) |
| `0e2e0bee` (n=228) | 0.156 | 0.393 | 0.673 | 93 (41%) | 58 (25%) | 47 (21%) |

Only **21–23%** of padded sub-floor turns would clear the 0.60
single-observation gate that a fresh one-observation cluster actually faces.
At the 0.45 two-observation floor it is 41–53%, but a padded turn arrives as a
*new* observation, so 0.60 is the honest gate.

**Upper bound on candidate (a), stated plainly.** ~1/3 of the owner's NULL
lines are sub-floor (§3), and ~1/5 of sub-floor turns would confidently attach
(§5). Compounded, padding recovers on the order of **6–8% of the NULL lines**,
i.e. **3–5 of 53 and 4–6 of 64** — before asking whether the attachment is
*correct*. That is the same order as the neighbour-back-fill payoff W2 already
rejected (3 and 0 lines), and it carries strictly more risk, because a wrong
attachment writes a named person's identity onto someone else's words.

## 6. WHAT IS STILL OPEN AT THIS POINT

- **Correctness.** Everything in §5 is *confidence*, not *correctness*. There
  is no speaker truth for the owner's meetings, so a padded turn clearing 0.60
  against cluster A cannot be checked against who actually spoke. This is the
  gate the brief requires and it must come from tier 2 (AMI). In progress.
- **The "neither" bucket** (14–38% of NULL lines): pyannote emitted no
  single-speaker run. Not yet split into overlap vs silence.

_(Continued below.)_

## W1e / LUM-0148 — the destructive half of the sweep is now OWNER-GATED (ORCHESTRATOR)

The plaintext-audio workstream found and fixed a genuinely large exposure (7.9 GiB of
fully decrypted meeting copies at 0644 in `~/.lumen/tmp`, accruing on *successful* use)
and correctly flagged the reclaim as needing an owner decision. Acting on that flag.

**What shipped unchanged:** the securing half. Every plaintext copy is tightened to 0600,
always, no age gate, no policy. That is the actual privacy fix and it destroys nothing.

**What is now gated:** deletion. `sweep_decrypt_cache` takes a new `Reclaim` policy and
the shipped default is `Reclaim::ReportOnly` — it counts what *could* be freed, secures
it, and deletes nothing. `Reclaim::Delete` requires `LUMEN_RECLAIM_DECRYPT_CACHE=1`.

Rationale: the standing rule gates destructive and irreversible actions to the owner. The
first real run would have removed ~116 files / ~7.5 GiB of his disk on next launch, before
he had been told the feature existed. The deletion logic is careful — only copies >24 h old
whose source ciphertext still exists, and cache filenames carry fresh v4 UUIDs so nothing
can reference them — so this is not distrust of the implementation. It is that **the
privacy harm is fully closed by the 0600 half**, which makes the delete a pure
disk-reclaim convenience, and a 7.5 GiB irreversible convenience is the owner's call.

Startup now logs the number so the decision is informed:
```
[crypto] N decrypted cache copies (X MiB) are provably redundant and could be removed.
They are secured to 0600 and RETAINED — deleting is irreversible, so it is opt-in.
Set LUMEN_RECLAIM_DECRYPT_CACHE=1 to reclaim the space.
```

**Tests.** The existing sweep test now runs **both** policies against the same fixture
tree: `ReportOnly` must secure all four files to 0600, delete none, and still report
`reclaimable = 1 / 4096 bytes`; `Delete` must then reclaim exactly the provable duplicate.
Asserting only the delete path would have let a silent default flip go unnoticed.
`cargo test crypto::` → `test result: ok. 30 passed; 0 failed`.
Full desktop suite → `test result: ok. 900 passed; 0 failed; 13 ignored`.

**Follow-up (not done):** surface the reported number in Settings with a button, so the
owner does not need an env var. Env-gating was chosen because the read happens during
Tauri `setup`, before the settings store is up.

`crypto::decrypt_to_temp_with_progress` computed its output root as
`dirs::home_dir().join(".lumen").join("tmp")` — hard-coded, bypassing
`runtime_paths::lumen_data_dir()` and therefore **ignoring `LUMEN_TEST_DATA_DIR`**.

Consequence: a QA replay running in a deliberately isolated root still wrote **fully
decrypted meeting audio into the owner's real `~/.lumen/tmp`**, and the startup sweep —
correctly pointed at the isolated root — could never see or secure it. *Isolation that
leaks the one thing it exists to contain is worse than no isolation, because it is
trusted.* Every QA session in this project has been running under that assumption.

Two more instances of the same hard-coded root, both fixed:
- `post_meeting.rs:320` — the "recording is unencrypted on disk, recovering from a temp
  copy" path. Also upgraded `create_dir_all` → `create_private_dir_all` so the directory
  is not world-listable.
- `playback_http.rs:280` — a **test** that wrote a real WAV into the owner's live
  `~/.lumen/tmp`. Pollution, and a bad pattern to model in the file that serves audio.

Deliberately NOT changed: `dev.key`, the voiceprint DEK (`voiceprint_key.rs:101`) and the
`models/` paths still resolve against the real home. Sharing the read-only model files is
correct; the key paths are a separate decision with its own trade-off (a QA run currently
uses the owner's real device key) and belongs with the consent workstream, not here.

**Measured:** the owner's `~/.lumen/tmp` gained **no** new files during this session
(`find -newermt '-8 hours'` → empty), so nothing this round added to the 7.9 GiB. His
`lumen.db` mtime is still `Jul 28 22:33:07` at 66,162,688 bytes, `dev.key` still 0600, and
both `.wav.enc` files are byte-for-byte untouched.

Full desktop suite after these changes: `test result: ok. 900 passed; 0 failed; 13 ignored`.
`cargo fmt --check` clean.
# W7 part 3 — realtime-audio-engineer (session 5, 2026-07-29)

## RESULT 5 — item 3: a real latency distribution, from the owner's real meeting (T3)

Input: `a6ee2513-demo-review.wav` — the owner's real 37-minute meeting, decrypted
read-only by a peer agent, **48 kHz mono**, fed file-as-mic at realtime 20 ms
cadence through the real ring, the real resampler, a real loopback socket and the
real commit path (`transcription/latency_replay.rs`, `--ignored`, run explicitly).

**15 minutes, mock vendor consuming at 1.50× realtime (headroom, so the vendor is
never the bottleneck):**

```
source                 a6ee2513-demo-review.wav (48000 Hz, 900.0s fed)
committed lines        900
end-to-end latency     n=900  p50=60ms  p90=60ms  p99=60ms  max=60ms
uplink share           p50=60ms | peak backlog 100ms
tap clock              900,000ms          (audio taken from the ring)
wire clock             900,000ms / 28,800,000 bytes   (audio the socket accepted)
dropped                0.00s   signals []   state complete
persisted percentiles  p50=60 p90=60 p99=60 n=900
```

Read this carefully, because two of these numbers are the point and two are not:

- **n=900 and every percentile at 60 ms.** This is the first actual distribution
  on LUM-0090, and it is only obtainable because the samples are now uncensored.
  **Every one of the 900 samples is below the 2 s log gate**, so the shipped
  `[live-final]` instrumentation would have emitted **zero lines** for this run.
  That is the demonstration, not an inference, that "median 5.0 s from n=6" was a
  property of the gate.
- **Tap clock == wire clock, exactly, at 900,000 ms**, and 28,800,000 bytes =
  900 s × 16 kHz × 2 B to the byte. Over 15 minutes of sustained real audio at
  48 kHz the uplink neither fell behind the ring nor left anything unwritten. Ring
  peak 100 ms — one wire batch.
- **The 60 ms is Lumen's own contribution only.** The vendor is a loopback mock
  running with headroom, so link 3 is a control. Do NOT quote 60 ms as caption
  latency a user would see; the real Soniox finalization term (~4.9 s in the last
  QA sample) sits on top of it.
- **It is one machine, no competing load.** The incident had 4 speakers, real
  network and real vendor. This run does not refute the incident; it establishes
  that the *local* pipeline is flat over the incident's duration.

### The companion run that produced a wrong-looking answer, and why it was wrong

The first attempt used `consume_rate = 1.00`. It showed latency growing linearly:
p50 820 → 1320 → 1900 → 2480 ms and max 1560 → 4740 ms across four minutes — an
alarming-looking curve. It is a **harness artifact and must not be quoted**. The
mock vendor cannot hit exactly 1.00×: it sleeps `frame_ms / rate` per frame and
then also serialises and sends finals, so it runs ≈2% under realtime and
accumulates its own deficit. Because `tap == wire == wall-clock` throughout that
run, the measured latency is *by definition* how far the mock's emitted final
trailed the audio it had been given — i.e. the mock's deficit, nothing of Lumen's.
Same class as the retracted "20 clusters for 4 speakers": a harness constant read
as a measurement. Raw log retained at
`<scratchpad>/latency-1.0x-4min.log`; the good run at
`<scratchpad>/latency-15min-1.5x.log`.

**Note this is also a real finding about the metric**: end-to-end commit latency
is dominated by, and cannot be separated from, the vendor's own pacing deficit.
Any future latency claim has to state the vendor's consumption rate or it is
unfalsifiable.

---

## Verification gate

- `cargo check --all-targets` → **exit 0, 0 errors.**
- `cargo test --bin lumen` → **`test result: ok. 900 passed; 0 failed; 13 ignored`**
  (was 864/0/11 at end of session 4). Read from the `test result:` line, not an
  exit code.
- All four new tests pass **in the full parallel suite**, not only in isolation:
  `stop_wedge_injector::{stop_flush_wedge_is_bounded_by_the_stop_flush_budget,
  a_socket_wedged_before_stop_still_releases_the_streamer_slot,
  a_held_streamer_makes_the_next_kickoff_wait_and_then_start,
  the_kickoff_retry_budget_outlasts_the_measured_stop_hold}` — plus the
  pre-existing `uplink_replay` and `reconnect_injector` still green.
- **No new dead-code warnings.** `live_common.rs audio_ms_sent is never used` is
  gone because the instrument is now wired into production, not because it was
  deleted. The four remaining `never used` warnings are all outside this agent's
  files (`db/mod.rs`, `session_chat_ai.rs`) and pre-date this work. One unused
  import (`soniox.rs` test module, introduced by session 4) removed in passing.
- Owner's `~/.lumen/lumen.db` mtime **still Jul 28 22:33** — never opened.
- No git state-changing command was run. Nothing committed.
- No routing policy was changed this session, so none needed restoring.
- No vendor credential was printed, logged, or written anywhere.

## Files changed (all inside this agent's ownership)

| file | change |
|---|---|
| `transcription/soniox.rs` | LUM-0157 hard stop bound in `stream_once`; wire-clock accounting in the send loop; stall log names both clocks; two `#[cfg(test)]` seams; `run` generic over `R` |
| `transcription/live_common.rs` | `record_send` → `record_feed` + `record_flush`; wire clock + byte counter + pending accessor |
| `transcription/relay.rs` | same feed/flush accounting |
| `transcription/mod.rs` | `start_soniox` generic over `R`; registers two new test modules |
| `transcription/stop_wedge_injector.rs` | **new** — 4 tests |
| `transcription/latency_replay.rs` | **new** — 1 ignored realtime replay |
| `live_transcript_buffer.rs` | uncensored latency reservoir + percentiles; 7 new persisted evidence fields; `record_uplink_wire` |
| `ipc/transcription.rs` | `wait_for_streamer_slot` extracted from `run_kickoff_with_retry`; `emit_kickoff_state` generic over `R`; 2 test seams |

## What I could NOT verify

1. **The root cause of the ~1/5-realtime tap.** Not established. Two candidates
   survive (socket backpressure vs runtime head-of-line blocking on the shared
   current-thread runtime); Nagle and the resampler are refuted. Named in part 2
   with exactly what would settle it.
2. **Anything against the real Soniox vendor.** Every replay here uses a loopback
   mock. Link 3 is never measured.
3. **A real vendor-side zero-window stall in the running app.** The loopback peer
   is a faithful reproduction of the mechanism but it is not the vendor.
4. **`failed` and `abandoned` kick-off banners.** `failed` is now unreachable by
   construction (LUM-0157 releases the slot at 25.25 s, inside the 31.45 s
   budget); `abandoned` is reachable but not built.
5. **The persisted evidence surviving into the transcript document.** I added the
   fields to `TranscriptStreamEvidence` and they serialize, but I did not open a
   written document and read them back — `db/transcript_document.rs` is outside
   my ownership. Worth one check by whoever owns it.
6. **Speechmatics.** It keeps its own pre-`live_common` send loop, so it has
   neither the wire clock nor the LUM-0157 bound. The bound gap matters: the
   same wedge reasoning applies to any streamer whose stop path depends on a
   socket write completing.

---

# W8 — sub-floor turns (LUM-0103): the floor is NOT the cause, and the obvious fix is 84–100% wrong (session 5)

Agent: `speaker-identity-engineer`. Owner DB read **only** through the existing
read-only `.backup` copy in the session scratchpad; mtime/size re-verified
unchanged (§9). No git state-changing command was run. No product code path was
modified — every change is `#[cfg(test)]`.

**Assignment.** W2 concluded the residual "Unknown speaker" population is
engine-side and named a mechanism: sub-1.2 s backchannels that
`segmentation.rs::push_turn` discards below `MIN_TURN_SAMPLES`. That was a
hypothesis to test.

## HEADLINE — four results, in order of how much they change the plan

1. **The acoustic timeline is now observable offline.** New instrumentation
   (§1) makes the measurement the handoff called impossible. This is the
   durable deliverable.
2. **The `MIN_TURN_SAMPLES` floor is NOT the dominant cause.** It accounts for
   **15–27%** of the owner's no-`speaker_id` lines, not the majority (§3).
3. **The dominant cause is degenerate vendor timestamps.** **70/97 and 74/94**
   of the owner's NULL rows are **≤250 ms** finals whose audio at the persisted
   timestamp is **silent at ≈−65 dBFS** — below the embedder's own RMS gate
   (§4). No acoustic change can attribute them.
4. **The fix that "works" is 84–100% wrong.** Widening the acoustic query
   around those degenerate finals removes **19 and 34** "Unknown speaker" lines
   (26% / 39%) — and AMI truth says it names the **wrong person 84–100% of the
   time** (§6). It would have shipped on a line count and silently corrupted a
   third of the transcript. **Categorically rejected.**

Net: **nothing is shipped to the product path, deliberately.** §7 states what
is worth building and what is not, each with the number that decided it.

## 1. NEW INSTRUMENTATION — the measurement the handoff called impossible

`core-hardening-handoff.md` records that sub-row acoustic decisions are "not
observable offline"; W2 §7 lists the missing measurement explicitly. Both are
now unblocked.

`apps/desktop/src-tauri/src/speaker_engine/subfloor_probe.rs` (new,
`#![cfg(test)]`, `#[ignore]`d) replays a 16 kHz mono WAV through the **exact
production seam**:

- the same non-overlapping local-context schedule the live worker uses
  (`embedding_worker::local_context_start_ms(end, cad) = end - cad`, i.e.
  contiguous `[k·4s, (k+1)·4s)` windows at the shipping 4 000 ms cadence);
- the same `PyannoteSegmenter` projection;
- the same `SpeakerEmbedder::embed_turn_16k`.

It dumps **every** run pyannote produces — single-speaker (kept vs
floor-discarded), overlap (`popcount ≥ 2`) and silence (`mask == 0`) — plus,
for every discarded run, an embedding of that run **padded with real adjacent
audio to the floor**. Supporting change: `segmentation.rs` gains
`mask_runs_unfiltered()` (`#[cfg(test)]`), the same frame walk as
`speaker_turns` with the single-speaker and floor filters removed. Verified
behaviour-preserving: single-speaker run counts are byte-identical before and
after the refactor (817/564/253 and 496/268/228 on both dumps).

RTF ≈ 0.05 on CPU — a 37-minute meeting dumps in ~2 min. Cheap enough to be a
standing gate.

```text
LUMEN_W8_WAV=<16k mono wav> LUMEN_W8_OUT=<dump.json> \
  cargo test -p lumen speaker_engine::subfloor_probe -- --ignored --nocapture
```

## 2. THE HARNESS IS FAITHFUL — validated twice before anything is concluded

**(a) The decrypted recording shares a clock with the persisted transcript.**
Offsets swept −3 000 … +3 000 ms at 250 ms, maximising kept-run coverage of
rows that DO carry a `speaker_id`. Best offset **0 ms** on both meetings;
coverage at 0 is **90.9%** (`a6ee2513`, over 1 713.0 s of attributed row time)
and **89.8%** (`0e2e0bee`, over 686.3 s). A clock offset would have invalidated
everything below. It is aligned.

**(b) The offline replay reproduces the production cluster-size distribution.**
Greedy online clustering at the compiled 0.45 floor vs what the owner's DB
actually holds:

| meeting | offline top-4 cluster seconds (0.45) | persisted per-speaker attributed seconds |
|---|---|---|
| `a6ee2513` | 881.7 / 727.6 / 102.0 / 79.4 | **786.1 / 691.9 / 104.6 / 71.0** (A1, A3, A27, A44 — all `voice_library`) |
| `0e2e0bee` | 432.6 / 313.3 / 6.9 / 4.7 | **403.9 / 250.8 / 6.7 / 1.9** (A8, A7 `voice_library`; A15 `unknown`; A4 `voice_library`) |

Do **not** read `0e2e0bee` as an over-merge (four people collapsed into two):
the *persisted* record has the same shape — two participants hold 655 s of
686 s and the other two hold 6.7 s and 1.9 s. Replay agrees with production, so
this is the meeting, not a clustering failure.

**(c) Control on the tier-2 scorer.** Applying the same cluster→truth mapping
to AMI turns ≥2 s over their own span scores **87.5 – 93.8%** correct. The
scorer works; where it reports 0% below, that is the rule failing, not the
harness.

## 3. HOW MUCH THE FLOOR DISCARDS, AND WHAT IT COSTS

Full length, shipping 4 000 ms cadence, CPU execution provider, tier 1:

| meeting | contexts | pyannote single-speaker runs | kept (≥1.2 s) | **discarded (<1.2 s)** | kept speech | **discarded speech** | % of found speech discarded |
|---|---:|---:|---:|---:|---:|---:|---:|
| `a6ee2513` AI Demo (2215.24 s) | 554 | 817 | 564 | **253 (31.0%)** | 1 860.30 s | **118.39 s** | **5.98%** |
| `0e2e0bee` Sentrana (1189.96 s) | 298 | 496 | 268 | **228 (46.0%)** | 795.07 s | **103.98 s** | **11.57%** |

Quote both numbers — they say opposite things. A large minority of runs is
thrown away, but only 6% / 12% of the speech *time*. That is a backchannel
population, consistent with W2's hypothesis, and it **independently corroborates
the ticket's turn-structure finding**: the meeting the owner complained about
more (`0e2e0bee`, 46.1% unknown lines) discards 2× the fraction of speech.

Sub-floor durations — **40% are under 300 ms**, where any padded window is
≥75% not-the-speaker:

| meeting | <300 ms | 300–600 | 600–900 | 900–1200 |
|---|---:|---:|---:|---:|
| `a6ee2513` | 101 | 66 | 43 | 43 |
| `0e2e0bee` | 86 | 69 | 46 | 27 |

AMI, same harness, for cross-corpus context: ES2002a 263 sub-floor / 128.4 s
(15.38% of found speech), ES2004a 183 / 87.7 s (12.76%), TS3004a 246 / 116.2 s
(14.34%). The owner's meetings are not unusual.

## 4. STEP 2 — WHAT ACTUALLY CAUSES EACH UNATTRIBUTED LINE

Every `[start,end]` in both recordings now has a cause. The four causes
partition the audio exactly (e.g. `a6ee2513`: 1860.3 + 118.4 + 69.1 + 167.1 =
2214.9 s of 2215.24 s).

**Cause of each no-`speaker_id` rendered line, by plurality of covered time:**

| cause | `a6ee2513` (53 NULL lines) | `0e2e0bee` (64 NULL lines) |
|---|---:|---:|
| a **kept** run existed — the engine had an acoustic owner and the row still persisted NULL | **21 (40%)** | 16 (25%) |
| **sub-floor** discard (W2's hypothesis) | 8 (15%) | 17 (27%) |
| **overlap** (pyannote popcount ≥ 2) | 9 (17%) | 4 (6%) |
| **silence** (pyannote mask 0) | 15 (28%) | **27 (42%)** |

Same picture by *time share* of NULL-line span: kept 46.0% / 51.4%, sub-floor
19.5% / 24.4%, overlap 18.0% / 6.2%, silence 16.5% / 17.9%. And by NULL-row
time: kept-covered **60.1% / 65.1%**, sub-floor-only **15.1% / 21.0%**, neither
24.8% / 13.9%. **All three conventions agree that the floor is a minority
cause.**

### 4a. The "silence" bucket is degenerate vendor timestamps — measured, not inferred

Read the actual PCM under those line spans:

| meeting | cause bucket | n | RMS p10 / p50 / p90 | **below the embedder's 0.0018 RMS gate** | line ms p10 / p50 / p90 |
|---|---|---:|---|---:|---|
| `a6ee2513` | kept | 21 | 0.0436 / 0.1041 / 0.1414 | 0 | 60 / 1740 / 3480 |
| `a6ee2513` | sub-floor | 8 | 0.0016 / 0.0907 / 0.1134 | 1 | 60 / 540 / 2700 |
| `a6ee2513` | overlap | 9 | 0.0214 / 0.0866 / 0.1152 | 0 | 60 / 900 / 1980 |
| `a6ee2513` | **silence** | 15 | **0.0005 / 0.0006 / 0.0609** | **11 / 15** | 60 / **60** / 1140 |
| `0e2e0bee` | **silence** | 27 | **0.0004 / 0.0005 / 0.0654** | **22 / 27** | 60 / **60** / 900 |

Median span **60 ms**, median RMS **≈0.0005 (−66 dBFS)**, text 3–13 characters.
**At the timestamp these rows carry, the recording is silent.** The words are
real; the timestamps are degenerate. This confirms and quantifies the
"degenerate ≤60 ms Soniox stamp" observation W2 recorded in passing.

Sized across all NULL rows, not just the silence bucket:

| meeting | NULL rows | **≤250 ms ("degenerate")** | share |
|---|---:|---:|---:|
| `a6ee2513` | 97 | **70** | **72%** |
| `0e2e0bee` | 94 | **74** | **79%** |

and of the rendered "Unknown speaker" lines, **37 / 73** and **57 / 88** are
made **entirely** of ≤250 ms rows.

**This is the dominant population and it is not a speaker-engine defect.**

## 5. STEP 1 — THE MEASUREMENT W2 §7 ASKED FOR: are provisional fragments the same voice as a named speaker? **Mostly NO.**

Reference distributions first, from the same data, so the numbers have scale:

| meeting | same-voice cosine (consecutive kept turns the engine put in one cluster) p10/p50/p90 | different-voice cosine (consecutive kept turns in two different top-4 clusters) p10/p50/p90 |
|---|---|---|
| `a6ee2513` | 0.522 / 0.659 / 0.772 (n=423) | 0.024 / 0.194 / 0.356 (n=26) |
| `0e2e0bee` | 0.535 / 0.676 / 0.774 (n=161) | 0.031 / 0.157 / 0.297 (n=44) |

The modes barely touch (same-voice p10 ≈ 0.52, different-voice p90 ≈ 0.30–0.36)
and **the 0.45 compiled floor sits in the valley** — an independent
re-validation of the shipped threshold.

Fragment clusters (everything outside the top 4), centroid-to-centroid against
the four dominant centroids, at 0.45:

| meeting | fragments | their speech | best fragment→dominant cosine, sorted |
|---|---:|---:|---|
| `a6ee2513` | 20 | 69.7 s | 0.679, 0.552, 0.490, 0.447, 0.434, 0.425, 0.410, 0.402, 0.355, 0.349, 0.314, 0.301, 0.298, 0.290, 0.237, 0.231, 0.220, 0.207, 0.171, 0.104 |
| `0e2e0bee` | 19 | 37.6 s | 0.491, 0.434, 0.433, 0.425, 0.425, 0.424, 0.421, 0.415, 0.389, 0.380, 0.376, 0.326, 0.279, 0.229, 0.198, 0.159, 0.118, 0.110, 0.063 |

**Only 2/20 and 0/19 clear the same-voice p10 (≈0.52); only 2/20 and 1/19 clear
even the 0.45 floor.** Median fragment 0.35 / 0.42 — the unsure band.

**Consequence: the "merge fragments into their true owner" fix W2 §7 named as
"the only change that both drops the count and increases truth" is NOT
available on this data at any threshold the project would accept.** Making it
fire needs ~0.35, *below* the different-voice p90 — it would merge different
people. This does not prove fragments are different *people*; it proves their
centroids are not confidently the same voice, which for a precision-first
product is the operative fact.

### Incidental lead, flagged not asserted

At the **managed 0.55** threshold the offline replay splits `a6ee2513` into
top-4 clusters of 818.7 / 480.9 / 247.5 / 81.6 s with **two of the four at
cosine 0.796** — far above the same-voice p50 of 0.659. At 0.45 the four
dominant centroids are mutually ≤0.339. `0e2e0bee` shows the same shape (0.605,
0.519 at 0.55). So 0.55 may be splitting a real speaker on the owner's audio
where 0.45 does not. **This is a simplified greedy replica without the
production consolidation/heal gates that would likely re-merge them**, so it is
a lead for a controlled A/B, not a claim about shipped behaviour.

## 6. STEP 3 — THREE CANDIDATE FIXES, ALL MEASURED. Tier 2 = AMI truth.

Tier-2 method: cluster kept-run embeddings at 0.45, map each cluster to the
truth speaker it shares most time with, then ask whether each candidate names
the true speaker. **Baseline sanity: attribution of kept runs themselves is
99.5% / 100% / 98.7% correct** on ES2002a / ES2004a / TS3004a — the acoustic
engine's own turn attribution is near-perfect, which is why the ticket's 69–85%
*row*-level figure is a row-granularity problem, not a clustering problem.

Both truth conventions reported side by side (method rule 3):
**maxOverlap** = the truth speaker holding most time in the span (what a user
sees; penalises correctly picking the quieter of two simultaneous talkers);
**exclusive** = a single truth speaker holding ≥50% with no other speaker
present at all (strict, overlap-free only).

### (a) Pad the sub-floor run to the floor with real adjacent audio, embed, attach

| fixture | gate | attached | abstained | correct (maxOverlap) | correct (exclusive) |
|---|---:|---:|---:|---:|---:|
| ES2002a | 0.45 | 151 | 48 | 86.8% (131/20) | 88.5% (85/11) |
| ES2002a | 0.55 | 108 | 98 | 88.9% (96/12) | 92.5% (62/5) |
| ES2002a | **0.60** | 77 | 131 | **94.8% (73/4)** | **98.1% (52/1)** |
| ES2004a | **0.60** | 65 | 106 | **89.2% (58/7)** | **97.2% (35/1)** |
| TS3004a | **0.60** | 38 | 77 | **86.8% (33/5)** | **95.5% (21/1)** |

0.60 is the honest gate: a padded turn arrives as a *new* observation and faces
`MIN_ACOUSTIC_COSINE_FOR_SINGLE_OBS_MATCH`. **This candidate is sound —
87–95% correct, better than the product's current 69–85% row attribution.**

Contamination — the specific risk the brief asked about — is **not** dominant.
On the owner's audio the padded window overlaps its nearest kept run in
159/253 and 126/228 cases, but median overlap is only **10.6% / 4.9%** of the
window and median cosine to that neighbour is **0.394 / 0.331**, *below* the
same-voice p10 of ≈0.52. A padded sub-floor embedding is not a copy of the
neighbour's voice. (On the harder AMI audio the RMS/frame gates rejected
49/263, 11/183 and **131/246** padded windows outright — the existing gates
already refuse the worst pads.)

**But the tier-1 payoff is tiny.** Simulated end to end through the real render
path on the owner's meetings — recovered spans attach only to non-provisional
identities, both coverage conventions:

| meeting | before | 0.45/majority | 0.45/any | 0.55/any | **0.60/any** | 0.65/any |
|---|---:|---:|---:|---:|---:|---:|
| `a6ee2513` | 73 | 70 (−3) | 66 (−7) | 69 (−4) | **72 (−1)** | 72 (−1) |
| `0e2e0bee` | 88 | 81 (−7) | 79 (−9) | 85 (−3) | **86 (−2)** | 87 (−1) |

At the honest 0.60 gate this removes **1 and 2 lines of 73 and 88** — the same
order as the neighbour back-fill W2 already rejected (3 and 0). Even at the
loosest setting it is −7 / −9.

**Second-order risk that argues against shipping it anyway:** a padded turn
that does *not* clear the gate goes to `assign_turn_acoustically`, which
**creates a new cluster**. Feeding 253 + 228 extra sub-floor turns in would
manufacture up to a few hundred new provisional hypotheses per meeting — which
is LUM-0103's own over-detection defect, and TS3004a already proved provisional
churn leaks to the user as `Voice A`…`Voice BC`. Any implementation **must**
be attribution-only: evidence that may join an existing identity and may never
originate one. That is a new engine capability, not a threshold tweak.

### (b) Attribute without embedding — same cluster owns the kept run before AND after

| fixture | max gap | attached | abstained | correct (maxOverlap) | correct (exclusive) |
|---|---:|---:|---:|---:|---:|
| ES2002a | 750 ms | 21 | 242 | **100% (21/0)** | 100% (9/0) |
| ES2002a | 1500 ms | 31 | 232 | 100% (31/0) | 100% (14/0) |
| ES2002a | unbounded | 96 | 146 | 84.4% (81/15) | 85.7% (54/9) |
| ES2004a | 750 ms | 19 | 164 | **100% (19/0)** | 100% (12/0) |
| ES2004a | unbounded | 97 | 84 | 88.7% (86/11) | 86.9% (53/8) |
| TS3004a | 750 ms | 11 | 233 | **63.6% (7/4)** | 60.0% (3/2) |
| TS3004a | unbounded | 110 | 122 | **57.3% (63/47)** | 62.3% (43/26) |

Tight bracketing is accurate on two fixtures and only 63.6% on the third;
unbounded bracketing collapses to 57–89%. On the owner's meetings the strict
predicate fires on **2 and 1 rows**. Not worth building, and the unbounded
variant is unsafe — as W2 predicted.

### (c) Widen the acoustic query around a degenerate final — **CATEGORICALLY REJECTED**

This is the one that looks like a win. On the owner's meetings, giving every
≤250 ms unattributed final the dominant acoustic owner of a ±W window:

| meeting | before | ±500 ms | ±1000 ms | ±1500 ms | ±2500 ms |
|---|---:|---:|---:|---:|---:|
| `a6ee2513` | 73 | 60 (−13) | **54 (−19)** | 51 (−22) | 49 (−24) |
| `0e2e0bee` | 88 | 64 (−24) | **54 (−34)** | 50 (−38) | 42 (−46) |

**A 26% / 39% reduction — by far the biggest lever found.** Now the same rule
against AMI truth, applied to short truth turns (the population a degenerate
stamp represents):

| fixture | turns ≤250 ms, ±1000 ms | turns ≤600 ms, ±1000 ms | turns ≤1200 ms, ±1000 ms | **control: turns ≥2 s, own span** |
|---|---:|---:|---:|---:|
| ES2002a | **0% (0/13)** | 7.1% (4/52) | 8.1% (6/68) | 93.8% (76/5) |
| ES2004a | **0% (0/9)** | 7.8% (6/71) | 5.5% (6/104) | 92.0% (80/7) |
| TS3004a | **0% (0/9)** | 7.8% (4/47) | 12.3% (10/71) | 87.5% (77/11) |

Every window (500 / 1000 / 1500 / 2500 ms) and every duration cut-off gives
**0 – 16% correct**. The control proves the scorer is sound. The mechanism is
the one W2 argued from first principles and did not measure: **a short
utterance is a backchannel, and a backchannel is produced by a listener, not by
the person holding the floor** — so "the speaker dominating the surrounding
window" is exactly the wrong answer, near-deterministically.

**This would have removed 19 and 34 "Unknown speaker" lines and put the wrong
person's name on ~9 of every 10 of them**, propagating into the recap and the
assistant. It is the single most important negative result in this document.
Any future proposal of the form "infer the speaker of a short row from its
neighbours" is refuted by this table.

## 7. VERDICT

**The owner's complaint is not, in the main, a `MIN_TURN_SAMPLES` problem.**
Composition of his 53 and 64 no-`speaker_id` lines, with the owner of each:

| cause | share | who owns it | status |
|---|---|---|---|
| degenerate ≤250 ms vendor stamps in silent audio | **72% / 79% of NULL rows**; 37/73 and 57/88 unknown lines are entirely such rows | vendor parsing / persistence (`transcription/**`, `live_transcript_buffer.rs`) — **not this agent's files** | **new; see §8** |
| engine had a kept acoustic owner, row still NULL | 40% / 25% of NULL lines; 60% / 65% of NULL row time | **LUM-0146** (already split out; the ticket's own 33/36-row measurement agrees) | in flight elsewhere |
| sub-floor discard (this task) | 15% / 27% of NULL lines | LUM-0103 / `speaker_engine` | **measured; fix not worth its risk (§6a)** |
| overlap (popcount ≥ 2) | 17% / 6% | LUM-0068 | SepFormer oracle already measured and rejected (too slow) |

**Nothing shipped to the product path, deliberately.** The best available
sub-floor fix is sound at tier 2 (87–95%) and worth **1–2 lines of 73 and 88**
at tier 1 while requiring a new attribution-only embedding capability to avoid
re-opening the over-detection defect. That trade is not worth taking now; it
would be worth revisiting only if the degenerate-timestamp population is fixed
first, because that is what makes the residual visible.

**"Unknown speaker" is the CORRECT rendering for the largest bucket.** For a
60 ms stamp over silence there is no honest way to name the speaker; §6c proves
every heuristic that tries is ~90% wrong. The right product move for that
population is presentational — which is exactly what W2 shipped (the voice-tag
marker) — plus fixing the timestamps upstream.

## 8. PROPOSED CHANGE OUTSIDE MY FILE OWNERSHIP (not made — flagged as required)

The degenerate-stamp population is the largest and is owned by other agents.
The *safe* remedy is timestamp repair, **not** attribution:

- **Where:** the vendor final path — `transcription/soniox.rs` (and peers) where
  a final's `[start_ms, end_ms]` is derived, and/or
  `live_transcript_buffer.rs::push_final_segment_with_lexical_evidence`.
- **What:** a final whose span is ≤ ~250 ms while carrying ≥1 word is not a
  physically plausible utterance. LUM-0130 already persists per-word timings;
  use them to widen the row's span to its own words' extent instead of
  accepting the degenerate stamp, and only then run acoustic attribution.
- **What NOT to do:** do not infer the speaker from neighbouring rows or from a
  widened *acoustic* query. §6c measures that at 0–16% correct.
- **Gate:** re-run `subfloor_probe` + the analysis in this document; the
  degenerate-row counts (70/97, 74/94) and the silence-bucket RMS (median
  ≈0.0005) are the before-numbers.

## 9. GATES AND EVIDENCE (read from `test result:` lines, never exit codes)

- `cargo check --all-targets` (apps/desktop/src-tauri) — clean. **No new
  dead-code warnings**; the four that exist are in `soniox.rs`, `db/mod.rs` and
  `session_chat_ai.rs`, all other agents' in-flight files, and all present
  before this task.
- `cargo test -p lumen speaker_engine` → **`test result: ok. 144 passed; 0 failed; 10 ignored; 0 measured; 759 filtered out`**
- `cargo test -p lumen` (whole crate) → **`test result: ok. 900 passed; 0 failed; 13 ignored; 0 measured; 0 filtered out`**
- `cargo fmt --check` on the three touched files — clean.
- **WER: unchanged by construction, and this is provable rather than measured.**
  The complete diff is: a new `#![cfg(test)]` module, one `#[cfg(test)]` method
  on `PyannoteSegmenter`, and one `#[cfg(test)] mod subfloor_probe;` line. No
  product code path is reachable from any of it, so no native replay can differ.
  `git diff --stat` on `speaker_engine/`: `mod.rs +3`, `segmentation.rs +51`,
  plus the untracked probe file. (`der_eval.rs` also shows modified — that is a
  pre-existing change from before this task, not mine.)
- Owner DB never opened read-write; `~/.lumen/lumen.db` mtime **1785256387**,
  size **66 162 688** — identical before and after (see the run log at the end
  of this section).
- Owner audio: used from the session scratchpad only, never copied into the
  repo, never committed.

### Artifacts (scratchpad, not committed)

`w8/{a6ee2513,0e2e0bee}-dump2.json` (per-run acoustic timeline + embeddings),
`w8/ami-{ES2002a,ES2004a,TS3004a}-dump.json`, `w8/report.json`, `w8/sim.json`,
`w8/ami-score-T0.45.json`, `w8/widen-score.json`, and the harness scripts
`analyze.mjs`, `align.mjs`, `sim.mjs`, `score-ami.mjs`, `score-widen.mjs`.

## 10. WHAT I COULD **NOT** MEASURE — stated plainly

- **Correctness of any candidate on the owner's own audio.** His meetings have
  no speaker truth. Every correctness number here is tier 2 (AMI); every
  owner-audio number is *confidence* or *line count*, never correctness. The
  two are combined only by explicitly compounding them (§6a), never conflated.
- **Whether the fragment clusters in §5 are different people or the same person
  embedded badly.** Their centroids are not confidently the same voice; that is
  all the cosine can say. Settling it needs per-speaker truth on the owner's
  meetings, which does not exist.
- **Whether the padded-turn fix behaves as simulated in a live run.** §6a is a
  static replay of a static timeline; it cannot model cascade heals (a recovered
  turn promoting a 1-obs cluster to authority-grade) in either direction. Since
  the conclusion is "do not build it", this is not on the critical path — but it
  would have to be a native replay if anyone revisits it.
- **The exact split of the "silence" bucket between a wrong timestamp and a
  vendor hallucination.** The audio is silent at the persisted timestamp; that
  is measured. Whether the word was spoken elsewhere or never spoken needs
  word-level alignment against the recording, which I did not do.
- **Whether the 0.55-splits-a-speaker lead in §5 survives the production
  consolidation gates.** Needs a controlled native A/B, not this replica.

## W1f — small correction to a recorded number (ORCHESTRATOR)

Read from the owner's real `~/.lumen/config.json` (read-only):

- `maxSpeakers = 10`, **not 20**. The session-4 findings recorded
  "`voiceTagBudget = maxSpeakers = 20` against ~53 persisted speakers". The budget
  arithmetic is even tighter than recorded on the owner's actual machine. This does not
  change the conclusion (the tag budget was exhausted post-meeting either way) and
  LUM-0154 removed the post-meeting budget entirely, so it is moot for the fix — but the
  number should not be re-quoted as 20.
- `speakerMatchThreshold = 0.82`. **This is a different knob from the acoustic cosine
  floors** (0.45 two-observation / 0.60 single-observation / the 0.55 managed value W8
  swept). Do not conflate them: 0.82 gates matching a cluster to an *enrolled voiceprint*
  in the library; 0.45/0.60 gate whether two acoustic turns are the same anonymous voice.
  Several past notes have used "the threshold" without saying which.
- No `speakerMatchThreshold` override is present in `cloud_platform_cache.json`, so the
  owner is on the local default.

---

# SESSION 6 (2026-07-29) — orchestrator #4

## W10-CORRECTION (ORCHESTRATOR, re-derived) — the lost correction to W8's characterisation

Session 5's W10 agent died mid-sentence at *"This corrects W8's characterisation in an
important way."* The correction was lost. **Re-derived here from the same instrument
the dying agent had just written** (`<scratch>/w10/rms2.mjs`, re-run 2026-07-29 by the
orchestrator against the owner's real decrypted audio + the persisted segment rows).

### The standing claim, quoted

`core-hardening-handoff.md:568` records the largest bucket as *"degenerate ≤250 ms
vendor finals over silent audio (median RMS ≈0.0005, below the embedder's own gate)"*
covering *"70/97 and 74/94 NULL rows"*, and `:573` concludes **"'Unknown speaker' is
the CORRECT rendering for the largest bucket."**

### Measurement — RMS of each row's OWN span, against the embedder's 0.0018 gate

```
===== a6ee2513 (AI Assistant Demo Review) =====
degenerate <=250ms, NULL spk: n=  70  RMS p10/p50/p90 0.0005/0.0352/0.1357  below gate: 21 (30.0%)
degenerate <=250ms, HAS spk : n= 143  RMS p10/p50/p90 0.0012/0.0574/0.1582  below gate: 18 (12.6%)
normal >1000ms, HAS spk     : n= 740  RMS p10/p50/p90 0.0726/0.0908/0.1132  below gate:  0 ( 0.0%)
normal >1000ms, NULL spk    : n=  14  RMS p10/p50/p90 0.0584/0.0940/0.1276  below gate:  0 ( 0.0%)
degenerate rows whose OWN span is below the gate: 39/213 (18.3%)
  of those, RMS 1.5 s BEFORE p50 0.0601   1.5 s AFTER p50 0.0822   NULL-speaker: 21
degenerate rows ABOVE the gate: 174; of those NULL-speaker 49

===== 0e2e0bee (Sentrana - 07/28) =====
degenerate <=250ms, NULL spk: n=  74  RMS p10/p50/p90 0.0004/0.0009/0.1052  below gate: 40 (54.1%)
degenerate <=250ms, HAS spk : n= 114  RMS p10/p50/p90 0.0004/0.0251/0.1300  below gate: 32 (28.1%)
normal >1000ms, HAS spk     : n= 224  RMS p10/p50/p90 0.0828/0.0934/0.1105  below gate:  0 ( 0.0%)
normal >1000ms, NULL spk    : n=  15  RMS p10/p50/p90 0.0696/0.0924/0.1426  below gate:  0 ( 0.0%)
degenerate rows whose OWN span is below the gate: 72/188 (38.3%)
  of those, RMS 1.5 s BEFORE p50 0.0583   1.5 s AFTER p50 0.0850   NULL-speaker: 40
degenerate rows ABOVE the gate: 116; of those NULL-speaker 34
```

### THE CORRECTION

**The majority of the degenerate NULL population is NOT over silence.**

| | a6ee2513 | 0e2e0bee | both |
|---|---:|---:|---:|
| degenerate ≤250 ms NULL rows | 70 | 74 | **144** |
| …genuinely below the 0.0018 embedder gate (silent) | **21 (30%)** | **40 (54%)** | **61 (42%)** |
| …**over audible audio at their own timestamp** | **49 (70%)** | **34 (46%)** | **83 (58%)** |

Their median RMS (0.0352 / 0.0009) and p90 (0.1357 / 0.1052) sit in the same range as
ordinary attributed speech rows (p50 0.0908 / 0.0934). For 58% of this population the
recording is **not** silent where the row says it is.

### Where the wrong characterisation came from — a scope error, not a bad measurement

W8 §4a measured RMS on the **15 and 27 lines it had already classified into the
"silence" bucket** by pyannote mask, and correctly found them silent (p50 ≈0.0005). The
handoff summary then attached that RMS to the **70 and 74** row-level degenerate NULL
population, which is 4.7x and 2.7x larger and is a different set. W8 itself never
claimed all 70 were silent; the generalisation happened in the summary. W8 §10 even
lists the unresolved split as something it *could not* measure.

### Why this changes the plan

1. **"Unknown speaker is the correct rendering" holds for 42% of the population, not
   for the largest bucket.** For the other 58% the audio is there and audible; the
   engine simply produced no owner for it. Copy and product decisions premised on
   "there is no honest way to name these" are premised on a minority.
2. A ≤250 ms row is **always** below `MIN_TURN_SAMPLES` (19 200 samples = 1.2 s), so
   the acoustic engine never embeds the row's own span. Yet **143 and 114 degenerate
   rows DO carry a speaker_id** — attribution for this class comes from interval lookup
   against a *kept* run covering that instant, not from embedding the row. So the open
   question for the 83 audible-NULL rows is narrow and answerable: **was there a kept
   acoustic run covering that timestamp?** If yes → LUM-0146 durability, a lookup bug.
   If no → sub-floor/overlap.
3. **This is NOT the refuted fix.** W8 §6c refuted *widening the acoustic query* and
   *inferring the owner from neighbouring rows* (0–16% correct vs an 87.5–93.8%
   control) because short utterances are backchannels from listeners. Asking whether
   the engine **already had** an owner at that instant is a lookup, not an inference,
   and is a different candidate. It still must be scored against AMI timing truth
   before it ships — the standing rule (rows repaired, rows attributed, fraction
   CORRECT, in that order) is unchanged.

### Also carried forward from W10 (unchanged, it had finished this part)

- Row span already **equals** its own words' extent on **1002/1002** and **459/459**
  rows. W8 §8's specified remedy ("widen the row's span to its own words' extent")
  gains **0 ms on every row** and would recover **zero** Unknown lines. Do not build it.
- The bad stamp is the **vendor's**: Soniox stamps on a 60 ms decoder-frame grid and a
  degenerate row is a decoder *burst* — first token gets a real 60 ms frame, every later
  token is zero-length pinned to that boundary. Zero-length token rate 735/11 295 (6.5%)
  and 641/4 918 (13.0%). `"Visitor management."` (19 chars) is stamped 60 ms = 317 cps.
- Therefore `TranscriptLexicalEvidenceJson.start_ms/end_ms` (`db/transcript_document.rs:223-226`,
  documented as retained "for local calibration and claim-span verification") are
  **decoder emission frames, not acoustic word alignment**, and 6.5–13% are zero-width.
  Any consumer treating them as word alignment is reading something else.

**Evidence tier 1** (the owner's own meeting audio + his own persisted rows). Owner DB
never opened; audio read from the session scratchpad only.

## W15 — meetings list no longer shows a green `Done` on an empty session (ORCHESTRATOR, LUM-0152 leftover)

The last unapplied item from session 5's W3 ("diff written, unapplied"). Applied,
proven, and left uncommitted like everything else.

**Verified the premise before applying** rather than inheriting it: `MeetingRow`
(`db/mod.rs:986-996`) is `#[serde(rename_all = "camelCase")]` with a non-optional
`segment_count: i64` derived from `COUNT(ts.id)` on `transcript_segment`
(`db/mod.rs:5039`, `:5095`, `:5174`, `:5257`), so `SessionRow.segmentCount`
(`hooks/useSessions.ts:13`) is always populated and **no backend work was needed** —
W3's claim holds. `SessionsList.tsx:806` already reads the same field.

**Change** (`apps/desktop/src/pages/SessionsList.tsx:717-729`): a `done` session with
`segmentCount === 0` now renders a warn-styled **"No transcript"** pill with the title
*"This session has no transcript. Open it to transcribe from the saved audio."*
instead of the green `Done`. Warn, not error, because the audio is usually still
recoverable — this is "needs a transcript", not "broken". Because the count is
`COUNT(transcript_segment.id)`, a successful LUM-0151 recovery moves the row back to
`Done` by itself with no extra wiring.

`SessionCard` was given an `export` (additive, no behaviour change) so the branch could
be tested without mounting the whole page and its Tauri IPC surface.

**Evidence — the test is proven to catch the regression, not merely green:**
- `apps/desktop/src/pages/SessionsList.statusPill.test.tsx` (new, 5 tests) →
  `Test Files  1 passed (1)` / `Tests  5 passed (5)`.
- Reverting only the new branch (`session.status === 'done' && session.segmentCount === 0`
  → `false`) gives `Test Files  1 failed (1)` / `Tests  2 failed | 3 passed (5)`, failing
  on exactly the two assertions that describe the fix. Source restored immediately and
  re-verified 5/5 green.
- Three of the five tests pin the branches this must **not** disturb (`Interrupted` at
  zero segments, `Live` at zero segments, `Done` once a transcript exists) — they stay
  green in both arms, which is what makes the two-arm result meaningful.
- `npx tsc --noEmit` in `apps/desktop` → clean. `biome check` on both files → clean.

**Evidence tier: unit only.** NOT yet photographed in the running app. What would settle
it: one screenshot of the meetings list containing a zero-segment session. A live QA
workstream was driving the app concurrently; if it did not capture this, it remains open.

## W16 — the dead-code signal this project depends on has a blind spot (ORCHESTRATOR)

This project treats a Rust dead-code warning as **the** load-bearing signal that a fix was
written but never wired up — it is how three half-wired "fixes" were caught (`crypto/mod.rs`
orphan sweep, `db/mod.rs:826 IdentifierPushDecision::is_allowed`, `live_common.rs:269
audio_ms_sent`). Session 5 closed with *"Dead-code warnings: 3, and all three pre-date HEAD"*.

**Measured now:** `cargo check --all-targets` reports **4** unique warnings, not 3.

| # | warning | location | in the recorded set of 3? |
|---|---|---|---|
| 1 | method `flush_live_transcript_buffer` is never used | `db/mod.rs:5898` | yes |
| 2 | function `build_system_prompt` is never used | `session_chat_ai.rs:250` | yes |
| 3 | **variant `Session` is never constructed** | `session_chat_ai.rs:551` | **NO** |
| 4 | function `complete_chat_raw` is never used | `session_chat_ai.rs:556` | yes |

**Why #3 was missed, and it is not a new defect.** Two separate things:

1. **It is a cascade, not an independent finding.** `ChatMeteringOp::Session` is constructed
   in exactly one place (`session_chat_ai.rs:569`), inside `complete_chat_raw` — which is
   itself dead (#4). One root cause, two warnings. `ChatMeteringOp::CrossMeeting` stays live
   via `cross_meeting_chat.rs:218`. This is the same "one root cause cascades into many reds"
   trap already recorded as method rule 7 for mutation scores, appearing again here.
2. **The counting method has a literal blind spot.** The grep in use matches
   `never used|never read`. The rustc message for an unconstructed enum variant is
   **`is never constructed`**, which that pattern does not match. Reproduced directly:
   `cargo check --all-targets 2>&1 | grep -cE "^warning: .* is never (used|read)"` → **3**,
   while the true unique count is 4. There is **no committed script** performing this check
   (`grep -rn "never used|dead_code" scripts/ .github/workflows/ package.json` → no hits), so
   it is re-typed by hand every session and the pattern drifts.

**Consequence.** The signal the project relies on to catch half-wired fixes is under-counting
a whole warning class. A future fix that adds an enum variant, struct field or type that is
never constructed — a very plausible shape for a consent flag, a degradation signal or a
failure-reason code, all of which this project has recently added — would be **invisible** to
the check that is supposed to catch it.

**Recommendation (not implemented — no ticket filed, to avoid colliding with running agents
holding LUM-0159):** make this a committed script rather than a remembered grep, matching at
minimum `never used|never read|never constructed`, and assert against a pinned baseline the
way `scripts/check-ticket-status.mjs` already pins its 102 pre-existing violations.

**Status of the 4 warnings themselves: none is a half-wired fix from this session.** All four
sit in `session_chat_ai.rs` / `db/mod.rs` regions that pre-date HEAD `28e5da4`; `ChatMeteringOp`
and its `Session` variant exist at HEAD (`git show HEAD:…session_chat_ai.rs` lines 365-407).
The correct baseline for session 6 is therefore **4, not 3** — anything above 4 at the end of
this session is new and must be explained.

## W10-CORRECTION — AMENDED BY W12's NULL MODEL (ORCHESTRATOR)

My correction above ("58% of degenerate NULL rows sit over audible audio, so 'Unknown
speaker is correct' is wrong") was handed to the W12 specialist **with instructions to
break it first**. It survived in direction and was **overstated in force**. Both halves
must be quoted together from here on; quoting mine alone repeats the same class of error
it was correcting.

**What survived.** Confirmed on independent instruments (not a re-run of `rms2.mjs`),
with the clock re-derived from acoustic energy alone (+20 ms / −40 ms, i.e. 0 within one
60 ms decoder frame), the 48 kHz source cross-checked against the 16 kHz conversion
(identical to 4 dp), and the answer stable across five span conventions, a −60→−30 dBFS
threshold sweep, peak-amplitude instead of RMS, and ±120 ms of clock offset:
**"the largest bucket is over silence" is FALSE as stated** — 51–58% of it is audible at
the embedder's own gate, depending on convention. W8's summary generalised a 15/27-line
pyannote-silence bucket to a 70/74-row population and that does not hold.

**What I got wrong by omission — the null model I never built.** Most of a meeting is
audible, so "58% audible" needs a chance baseline. Sampling 20 000 random windows of the
same duration mix from the same recordings:

| meeting | random window audible | inside a normal attributed row | **degenerate NULL rows** |
|---|---:|---:|---:|
| `a6ee2513` | 86.6% (p50 RMS 0.0589) | 90.9% (0.0673) | **62.9% (0.0218)** |
| `0e2e0bee` | 74.3% (p50 RMS 0.0470) | 94.8% (0.0794) | **39.2% (0.0007)** |

Relative to chance these rows are **23 and 35 points enriched for silence**, with median
energy **3× and 70× below** a random window. So **"these rows sit over ordinary speech"
is as false as "they sit over silence."** Any fix or copy premised on "the audio is
simply there" is premised on about half the population, and on a half that is far quieter
than normal speech.

**And the two meetings disagree — never average them silently:** `a6ee2513` is **63%
audible**, `0e2e0bee` **39% audible**.

**Correct form of the claim going forward:** *the degenerate ≤250 ms NULL population is
strongly enriched for silence but is not majority-silent; roughly half sits over audible
but unusually quiet audio, and the split differs by meeting.* Neither "Unknown is
correct" nor "these are recoverable" may be asserted of the population as a whole.

## W17 — `concurrencyLimit == 1` is CONFIRMED for the owner's account tier (ORCHESTRATOR)

Closes a standing item recorded under **STILL UNVERIFIED** since session 3: *"Whether
`concurrencyLimit == 1` for this account — control-plane only; all the TTL arithmetic
depends on it."*

**It is 1, and no control-plane query was needed.** The plan catalogue is compiled, not
configured — `packages/billing-core/src/catalog.ts`:

| revision | `concurrencyLimit` |
|---|---:|
| `rev_trial_1` | **1** |
| `rev_starter_1` | **1** |
| `rev_pro_1` | 2 |
| `rev_team_1` | 5 |

and `apps/api/src/services/entitlements.ts:156` is
`concurrencyLimit: args.revision?.concurrencyLimit ?? 1` — so an account with **no**
revision also gets 1. The enforcement is `packages/billing-core/src/quota.ts:52-53`:
`if (activeSessions >= snapshot.concurrencyLimit) return { allow: false, level: 'blocked',
reason: 'concurrency_limit' }`.

The owner's tier is observable without touching billing: session 5's live QA run
photographed his own trial state on screen — *"Free trial · trialing — 60 minutes and 200
AI credits remaining"* (`session5/W9-live-e2e.md` §2, `shots/02-step2-claimed.png`). Trial
is `rev_trial_1`. **Every path to the owner's account gives 1.**

**Why this matters — it raises LUM-0144's severity from "leaks a slot" to "one leak bricks
recording."** At a limit of 1, a single leaked or stale session slot is not a degradation,
it is a total outage of the product's primary function until the TTL expires or the process
restarts. All the previously-recorded TTL arithmetic rested on this assumption and it now
holds: refused at 20:04:16 and 20:04:43, allowed at 20:08:35 = 267 s after the last
heartbeat, past the 120 s TTL. It also means LUM-0157 (a wedged socket leaking the streamer
slot **forever**) is, on this account tier, unrecoverable without killing the app — which is
exactly the owner's reported signature of retrying six times.

**Tier: code + observed plan state, not the control plane.** What would make it airtight: a
read of the owner's actual `plan_revision` row in the control-plane postgres. That is
owner-gated (billing) and was not performed. The residual risk is only that the owner is on
`rev_pro_1`/`rev_team_1`, which his own trial banner contradicts.

## W18 — the world-readable transcript exposure is 121.7 MiB across 10 files, not "lumen.db is 0644" (ORCHESTRATOR, corroborating W14 Item A)

W14 (staff-engineer) found a **fifth location nobody had named**: `~/.lumen/backups/<stamp>/`
holds a full plaintext `lumen.db` copy and its WAL at 0644, unreachable by the existing
permission sweep for **two independent reasons** — the scan is a non-recursive `read_dir` on
the data root, and the files inside keep their **original names** so a `name.contains(".bak")`
filter rejects all of them. Nothing in the tree writes `backups/` any more (the staged-backup
writer was removed in `265403f`), so those bytes would have stayed 0644 forever.

**Independently verified by the orchestrator, read-only, on the owner's real machine:**

```
10 world-readable lumen.db* files, 127,624,344 bytes = 121.7 MiB
  ~/.lumen/lumen.db                                                   66,162,688
  ~/.lumen/lumen.db-wal                                                1,149,512
  ~/.lumen/lumen.db-shm                                                   32,768
  ~/.lumen/lumen.db.bak-20260518-010059
  ~/.lumen/lumen.db.bak-20260518-010400-before-transcript-doc-wipe
  ~/.lumen/lumen.db.legacy-1779310709.sqlite.bak                          765,952
  ~/.lumen/lumen.db.legacy-1779483568.sqlite.bak                        8,032,256
  ~/.lumen/backups/local-20260520T180145Z/lumen.db                    19,161,088
  ~/.lumen/backups/local-20260520T180145Z/lumen.db-wal                  8,182,352
  ~/.lumen/backups/local-20260520T180145Z/lumen.db-shm                     32,768
```

`dev.key` is **0600** and correct — the audio encryption key is not exposed. The exposed
asset is transcripts, consistent with the standing finding.

**Why the framing matters.** The record has carried this as *"`~/.lumen/lumen.db` is still
0644 (66 MB)"* since session 3. The true figure is **121.7 MiB across 10 files in 3
directories**, and one of those files is a *complete historical snapshot of the database*
including a WAL that is 8 MB larger than the live one. Anyone quoting "66 MB" is understating
the exposure by 84%, and — more importantly — a fix that only chmods `lumen.db` would have
looked complete while leaving 55 MiB readable. That is the same failure mode as the
`transcript_document` finding: the front door was measured, the side door was not.

Note the file named `lumen.db.bak-20260518-010400-**before-transcript-doc-wipe**` — a
pre-wipe snapshot, i.e. it very likely contains transcript documents that were deliberately
deleted from the live DB. Deleted data surviving world-readable in a backup is an Art. 17
concern in its own right, and it is the same shape as W13's F5 finding (erasure not reaching
a frozen snapshot). **Not investigated further here** — flagging it, not asserting its
contents.

**Owner-gated:** the one-time `chmod 600` on existing files. W14 published the exact command;
neither of us ran it. The code fix repairs everything at the next launch of a rebuilt binary.



---

# W12 (SESSION 6) — degenerate-row attribution path + the audible-NULL partition

(full copy of `docs/project/handoffs/session6/W12-degenerate-attribution.md`)

Agent: `speaker-identity-engineer`. **COMPLETE.**
Owner DB never opened (not even read-only). Owner audio read from the session
scratchpad only, never copied into the repo. No git state-changing command run.

## Assignment

1. Refute or confirm the orchestrator's W10-CORRECTION: 83/144 (58%) of the
   degenerate ≤250 ms NULL rows sit over **audible** audio at their own
   timestamp, not silence.
2. Answer the question the session-5 W10 agent died asking: **the attribution
   path for degenerate rows** — how does a ≤250 ms row (always below
   `MIN_TURN_SAMPLES`) ever get a `speaker_id`?
3. Partition the audible-NULL rows by cause; score any candidate against AMI
   word-level truth (rows repaired / rows attributed / **fraction CORRECT**).

## HEADLINE

1. The correction is **CONFIRMED** — but it needs a chance baseline it did not
   carry, and the two meetings must never be averaged (§1d).
2. A degenerate row gets its speaker by **interval lookup against a kept
   acoustic run (`overlap > 0`)** — never by embedding. Proved in the code and
   in the owner's persisted `speaker_update_reason` (§2a/§2b).
3. Of 73 audible degenerate NULL rows: **19 are LUM-0146 write-loss (already
   fixed in tree)**, 5 are replay noise, **49 have no acoustic owner at all**
   (§2d/§2g). **No fix is justified.** The permitted "lookup" candidate is
   already shipped.
4. **NEW, AND WORSE THAN THE BRIEF ANTICIPATED: that shipped lookup IS the rule
   W8 §6c categorically rejected.** It attributes 234 degenerate rows — 69–78%
   canonical backchannels, **161 of them to a NAMED identity** — by a rule AMI
   word truth scores at **0% (≤250 ms) / 18.6% (≤600 ms) / 20.7% (≤1200 ms)**
   against a **91.1% control** (§3b/§3c). This needs a ticket.

## 1. STEP 1 — the correction is **CONFIRMED IN DIRECTION, OVERSTATED IN FORCE**

Re-measured independently (own instruments in `<scratch>/w12/`, not a re-run of
`rms2.mjs`), from the owner's decrypted audio + his persisted rows. Tier 1.

### 1a. Clock alignment — confirmed by a different criterion

W8 established best offset 0 ms by maximising *kept-run coverage of attributed
rows*. I re-derived it from **acoustic energy alone**: build a 10 ms frame
log-energy track, build an occupancy mask from the >1000 ms rows only
(degenerate rows excluded so they cannot bias it), and maximise the
inside-vs-outside energy separation in sd units over −3000…+3000 ms.

| meeting | best offset | separation at peak | within 2% of peak | separation at ±500 ms |
|---|---:|---:|---|---:|
| `a6ee2513` | **+20 ms** | 0.590 sd | −40 … +80 ms | 0.378 / 0.405 |
| `0e2e0bee` | **−40 ms** | 1.081 sd | −120 … +160 ms | 0.900 / 0.888 |

Sharply peaked, and the peak is at 0 ms within one 60 ms decoder frame. **The
clock is aligned; W8 §2a stands.** Independent corroboration: metadata
`sent_audio_ms` = 2 215 220 / 1 189 920 vs WAV 2 215 240 / 1 189 960 ms — 20 and
40 ms.

### 1b. The 16 kHz conversion introduces **no** bias

Every statistic below was computed twice, once on `w8/*-16k.wav` and once on the
**48 kHz source**. Identical to 4 decimal places on every convention. The
conversion is not a confound.

### 1c. RMS by convention — the number moves, the direction does not

Degenerate = row span ≤250 ms. Gate = the embedder's own `rms < 0.0018`
(`speaker_engine/embedder.rs:167-170`). **Audible = at or above the gate.**

| convention | `a6ee2513` silent/70 | `0e2e0bee` silent/74 | **both audible /144** |
|---|---:|---:|---:|
| own span exactly `[s,e]` (strictest) | 26 (37%) | 45 (61%) | **73 (51%)** |
| `[s, e+60]` — the orchestrator's / `rms2.mjs` | 21 (30%) | 40 (54%) | **83 (58%)** |
| `[s−60, e+60]` | 19 (27%) | 38 (51%) | 87 (60%) |
| centred 200 ms | 18 (26%) | 39 (53%) | 87 (60%) |
| centred 1200 ms (= the embed floor) | 2 (3%) | 2 (3%) | 140 (97%) |

Threshold sweep, own-span convention: silent count is **flat**, 23–37 / 70 and
43–53 / 74 from −60 dBFS to −30 dBFS. Peak-amplitude instead of RMS: 22–31 / 70
and 41–48 / 74. Clock-offset robustness ±120 ms: 23–26 / 70 and 37–46 / 74.
**No convention, threshold, window or offset makes the population majority-silent
on `a6ee2513`, and none makes it majority-audible on `0e2e0bee`.**

### 1d. THE CAVEAT THE CORRECTION DOES NOT CARRY — a null model

"58% are over audible audio" is true and also **less impressive than it sounds**,
because most of a meeting is audible. Sampling 20 000 windows of the same
duration mix uniformly at random from the same recording:

| meeting | random window audible | random window **inside a normal attributed row** | **degenerate NULL rows** | degenerate HAS-speaker rows |
|---|---:|---:|---:|---:|
| `a6ee2513` | 86.6% (p50 RMS 0.0589) | 90.9% (0.0673) | **62.9% (0.0218)** | 82.5% (0.0382) |
| `0e2e0bee` | 74.3% (p50 RMS 0.0470) | 94.8% (0.0794) | **39.2% (0.0007)** | 65.8% (0.0098) |

So relative to chance the degenerate NULL rows are **23 and 35 points enriched
for silence**, and their median energy is 3× and 70× below a random window.
Both statements must be quoted together:

- **"The largest bucket is over silence" is FALSE as stated** — 51–58% of it is
  audible at the embedder's own gate. W8's summary generalised a 15/27-line
  pyannote-silence bucket to a 70/74-row population; that generalisation does
  not hold. **The correction is confirmed.**
- **"These rows sit over ordinary speech" would be equally false.** They are
  strongly enriched for silence and far quieter than both random windows and
  attributed rows. Any product copy or fix premised on "the audio is simply
  there" is premised on about half the population, and on a half whose median
  energy is well below normal speech.
- The two meetings disagree and should never be averaged silently:
  `a6ee2513` **63% audible**, `0e2e0bee` **39% audible**.

Instruments: `<scratch>/w12/{lib.py,s1a_align.py,s1b_rms.py,s1c_null.py}`.

## 2. STEP 2 — THE ATTRIBUTION PATH FOR A DEGENERATE ROW (the question W10 died asking)

### 2a. The path, from the code

A ≤250 ms row is always below `MIN_EMBED_SAMPLES`/`MIN_TURN_SAMPLES` (19 200 =
1.2 s), so **its own span is never embedded**. Everything that can put a speaker
on it is in `live_transcript_buffer.rs`:

1. `push_final_segment_with_lexical_evidence:1020-1036` creates the row with
   `speaker_id: None`.
2. Local-first (`:1052`) calls `local_speaker_at(start_ms, end_ms)` — a **pure
   interval lookup** over `local_timeline`, a `VecDeque<LocalSpeakerSegment>`
   (cap `LOCAL_TIMELINE_CAP = 8_192`, never reached here: 817/496 runs) that the
   embedding worker fills via `record_local_speaker_segment:739` **once per
   embedded — i.e. kept, ≥1.2 s — sub-turn**.
3. `local_speaker_evidence:797-814` takes the overlapping timeline entry with
   the greatest overlap, ties to the newest, and the predicate is only
   **`overlap > 0`**. A 60 ms row needs 1 ms of intersection with a kept run.
   → `speaker_update_reason = "local_first_window"`.
4. `attribute_segments_to_local_speakers_in_range:1198` re-runs the same lookup
   over a completed context window. A NULL row is assigned unconditionally; the
   two-observation hysteresis at `:1266` only guards *re*-assignment.
5. At stop, `finalize_adjacent_unattributed_fragments:1440` retries with the
   **stricter** `unambiguous_local_speaker_at:820` (all overlapping observations
   must agree **and** cover ≥50% of the row) → `"finalize_local_timeline"`, then
   a textual two-sided adjacency inheritance for runs ≤1 200 ms whose both
   neighbours agree → `"finalize_adjacent"`.

### 2b. …and confirmed from the owner's own persisted rows

`speaker_update_reason` is persisted (`db/transcript_document.rs:230`), so the
mechanism that attributed each row is directly observable. Degenerate rows that
DO carry a speaker:

| meeting | `local_first_window` | `finalize_adjacent` | `acoustic_relabel_heal` | from embedding the row itself |
|---|---:|---:|---:|---:|
| `a6ee2513` | 129 | 11 | 3 | **0 — impossible** |
| `0e2e0bee` | 105 | 9 | 0 | **0 — impossible** |

**Answer: a degenerate row gets its speaker exclusively by interval lookup
against a kept acoustic run (`overlap > 0`), or by two-sided textual adjacency
at stop.** Never by embedding. Confirmed in code and in the owner's data.

### 2c. THE SMOKING GUN — rows the engine attributed and the write dropped

| meeting | rows with `speaker_update_reason` set but `speaker_id` **NULL** | of which degenerate | speech lost |
|---|---:|---:|---:|
| `a6ee2513` | **33 / 1002** | 14 | 32.0 s |
| `0e2e0bee` | **36 / 459** | 19 | 24.9 s |

All 69 carry `local_first_window`. The engine had an owner; the persistence
layer wrote NULL. This is **LUM-0146**, and the fix is already in the working
tree — `db/transcript_document.rs:464-484` documents the same 33/1002 and 36/459
numbers and stops the speaker *display budget* from nulling `speaker_id`. **These
meetings were captured by the pre-fix code, so they still show the defect.**

### 2d. THE PARTITION of the degenerate ≤250 ms NULL rows

Cause = what the native replay (`subfloor_probe`, W8's `*-dump2.json`) shows at
the row's own instant, crossed with the persisted `speaker_update_reason`.
Audible = own-span RMS ≥ 0.0018 (the strictest of §1c's conventions).

| cause | `a6ee2513` aud / sil / n | `0e2e0bee` aud / sil / n | audible, both |
|---|---|---|---:|
| **A1** kept run covered **and** engine attributed, id lost at write — **LUM-0146** | 7 / 0 / 7 | 4 / 4 / 8 | **11** |
| **A2** kept run covered, engine never attributed | 4 / 0 / 4 | 1 / 0 / 1 | **5** |
| **A3** engine attributed, but replay shows no kept run (see §2e) | 1 / 6 / 7 | 7 / 4 / 11 | **8** |
| **B1** sub-floor run only (<1.2 s, discarded by `push_turn`) | 14 / 2 / 16 | 12 / 5 / 17 | 26 |
| **B2** overlap run (pyannote popcount ≥ 2) | 16 / 0 / 16 | 4 / 0 / 4 | 20 |
| **B3** pyannote silence | 2 / 17 / 19 | 1 / 32 / 33 | 3 |
| **B4** outside every replay run | 0 / 1 / 1 | — | 0 |
| **total** | **44 / 26 / 70** | **29 / 45 / 74** | **73** |

**Of the audible degenerate NULL rows (73 by the strict convention, 83 by the
orchestrator's `[s,e+60]`):**

- **24 / 73 (33%)** — the engine **already had** an acoustic owner at that
  instant (A1+A2+A3). Of these, **19 are provably a write-loss** (they carry the
  reason), i.e. LUM-0146, *not* an inference problem and *not* a lookup problem.
  Only **5 (A2)** are a genuine lookup/ordering miss.
- **49 / 73 (67%)** — engine-side, no kept run existed: **26 sub-floor**,
  **20 overlap**, 3 silence/none.

The single largest audible cause on `a6ee2513` is **overlap** (16 of 44), which
no lookup can fix; on `0e2e0bee` it is **sub-floor** (12 of 29).

### 2e. What "A3" is, and why it is not a contradiction

18 rows (7 + 11) carry `local_first_window` yet the replay shows no **kept** run
touching them. The production timeline is not the pyannote run list: the
embedding worker records the span it actually embedded, and the shipping
schedule embeds a contiguous local **context** (`end − cadence`, 4 000 ms), so a
recorded timeline entry can be wider than the single-speaker run inside it. 13
of the 18 are in a `B3`-style silence or an overlap pocket **inside** such a
context. So A3 = "production timeline entry wider than the replay's run", not a
replay failure. It matters for one thing only: **A3 rows are also LUM-0146
write-losses** (they carry the reason), so they belong with A1 in the repair
column and are counted there.

### 2f. Share of the on-screen "Unknown speaker" lines

Rendered through the production grouping (`transcript.ts` rules, reproduced
exactly): **73/190 (38.4%)** and **88/191 (46.1%)** — both denominators match the
brief, so the instrument is validated.

| bucket | `a6ee2513` lines touched | `0e2e0bee` lines touched |
|---|---:|---:|
| line contains **no** degenerate NULL row at all | 32 (43.8%) | 35 (39.8%) |
| B3 pyannote silence | 17 (23.3%) | 31 (35.2%) |
| B1 sub-floor | 11 (15.1%) | 14 (15.9%) |
| B2 overlap | 11 (15.1%) | 3 (3.4%) |
| **A1 + A3 (LUM-0146 write-loss)** | **11 (15.1%)** | **16 (18.2%)** |
| A2 (lookup miss) | 3 (4.1%) | 1 (1.1%) |

(Buckets overlap — one line can contain rows of several causes.) Lines made
**entirely** of degenerate NULL rows: 30/73 and 46/88.

**So the whole "engine already had an owner" family can touch at most ~19% of
the Unknown lines in either meeting, and 3/4 of that is a persistence bug
already fixed in tree.**

Instruments: `<scratch>/w12/{s2a_reason.py,s2b_partition.py,s2e_a3.py,s2f_a2.py}`,
`<scratch>/w12/*-partition.json`.

### 2g. Correction to my own §2e (measured, replacing an earlier guess)

I first wrote that A3 was "a wider recorded context". **Wrong** —
`embedding_worker.rs:687-691` records `acoustic_start_ms + a/16 .. + b/16`, i.e.
exactly the pyannote sub-turn, so a timeline entry equals a kept run. Measured
instead:

- **A3** rows sit a median **1 160 ms / 1 890 ms** from the nearest replay kept
  run (max 2.9 s / 3.3 s) and land in replay silence (6+5), sub-floor (0+6) or
  overlap (1+0). So production had a run the replay does not reproduce.
  **Cause, from the code:** the replay assumes the contiguous 4 s audio-clock
  grid, but `live_transcript_buffer.rs:1086` *also* enqueues a job for every
  vendor final ≥1.2 s, and `embedding_worker.rs:585-586` turns that into the
  window `[final.end − 4000, final.end]` — **off-grid and overlapping**.
  Production's segmentation windows are a **superset** of the replay's.
- **A2** (5 rows) is the mirror image: the replay's kept run overlaps the row by
  only **16 / 16 / 19 / 60 / 60 ms**, always at a run boundary. Knife-edge
  window noise, **not** a lookup bug.

**Consequence — this is the important one:** `speaker_update_reason` is a
*direct read-out of the production timeline* and is strictly better evidence
than the replay. Re-stating the partition on that basis:

| | `a6ee2513` | `0e2e0bee` | both | audible |
|---|---:|---:|---:|---:|
| **P1** production HAD an owner, `speaker_id` lost at write (**LUM-0146**, fixed in tree) | 14 | 19 | **33** | **19** |
| **P2** production had **no** owner at any repair opportunity | 56 | 55 | **111** | **54** |

**There is no third bucket. There is no "the engine had a kept run and failed to
look it up" defect** — the shipped lookup is already maximally permissive
(`overlap > 0`). The replay's sub-floor / overlap / silence split of P2 stands as
the *approximate* reason production found nothing, with the caveat that
production's windows are a superset of the replay's, so B1/B2/B3 are upper
bounds.

## 3. STEP 3 — I FOUND NO FIX WORTH SHIPPING. I FOUND SOMETHING WORSE.

### 3a. The allowed candidate ("lookup, not inference") is **already shipped**

The brief's permitted candidate was: *ask whether the engine already had a kept
acoustic owner at that instant.* §2b shows the product **already does exactly
that**, with the loosest possible predicate — `overlap > 0`,
`local_speaker_evidence:797-814`. Every one of the 234 attributed degenerate
rows in the owner's two meetings came through it. **There is no lookup left to
add.** After LUM-0146 the residual is 5 rows of knife-edge replay noise.

### 3b. So I scored the rule that is already there. **0% correct.**

Nobody had ever measured the shipped rule on this class. Exact port of
`local_speaker_evidence` (max overlap, `overlap > 0`, ties→newest) applied to the
production local timeline (= kept runs, clustered at 0.45, mapped to truth by max
shared time — W8's method), queried at **`[onset, onset+60]`**, the faithful
degenerate stamp (W10: the first token gets a real 60 ms frame at the utterance
onset). Truth = **AMI word-level** truth, regenerated from
`scripts/transcription-qa/build-ami-speaker-truth.mjs`. Pooled over ES2002a +
ES2004a + TS3004a:

| population | n | attributed | abstained | **CORRECT** |
|---|---:|---:|---:|---:|
| short turns **≤250 ms** (the degenerate class) | 50 | 9 | 41 | **0.0% (0/9)** |
| short turns ≤600 ms | 277 | 59 | 218 | **18.6% (11/48)** |
| short turns ≤1200 ms | 426 | 82 | 344 | **20.7% (17/65)** |
| — of ≤1200 ms, **interjections** (preceded within 1.5 s by a *different* speaker) | 272 | 56 | 216 | **10.7% (6/50)** |
| — of ≤1200 ms, **isolated** (no neighbour within 1.5 s) | 148 | 25 | 123 | 44.0% (11/14) |
| **CONTROL** turns ≥2000 ms, own span | 324 | 258 | 66 | **91.1% (235/23)** |

Stable across all three word-truth turn-gap conventions (250 / 500 / 1000 ms) —
the numbers above move by ≤0.4 points. Per-fixture at ≤250 ms: 0/5, 0/3, 0/1.

**This is the same 0–16% signature W8 §6c used to categorically reject the
"widen the acoustic query" fix — and it is the live attribution path.** The
mechanism is identical and is confirmed by the interjection/isolated split: a
kept pyannote run is single-speaker by construction, so if a listener
backchannels inside it, pyannote did not separate them and the run's owner is
**the floor holder — the one person who did not say it.**

### 3c. Tier-1 exposure on the owner's meetings

| | `a6ee2513` | `0e2e0bee` |
|---|---:|---:|
| degenerate rows attributed by this lookup | **129** | **105** |
| …whose text is a canonical backchannel (`yeah`/`mm-hmm`/`okay`/`yep`/…) | **101 (78%)** | **72 (69%)** |
| …that are complete short utterances (sentence-final punctuation) | 128/129 | 105/105 |
| …assigned the **same** speaker as the preceding ≥1.2 s row (floor-holder copy) | 69 (53.5%) | 36 (34.3%) |
| …with no ≥1.2 s row within 1.5 s | 38 (29.5%) | 58 (55.2%) |
| **…pointing at a NAMED `voice_library` identity** | **95** | **66** |

Top texts: `yeah`×45, `mm-hmm`×20, `okay`×19 / `yep`×26, `okay`×22, `yeah`×11.
**161 rows across two meetings put a real, named person on a backchannel via a
rule AMI word truth scores at 0–19%.** This is tier-1 composition compounded
with tier-2 correctness — stated as compounded, never as a measured owner-side
error rate (his meetings have no speaker truth).

### 3d. The only honest candidate is to attribute LESS — and I am NOT recommending it

Reported in the mandatory order:

| | `a6ee2513` | `0e2e0bee` |
|---|---:|---:|
| **(a) rows repaired** | **0** | **0** |
| **(b) rows attributed** | **−129** (attributions withdrawn; 95 named) | **−105** (66 named) |
| **(c) fraction CORRECT of what is withdrawn** | **0% at ≤250 ms (0/9 AMI), 7.5–18.6% at wider cut-offs** | same |
| on-screen "Unknown speaker" lines | 73 → **140 (+67)**, 38.4% → 49.6% | 88 → **144 (+56)**, 46.1% → 52.9% |
| grouped lines | 190 → 282 | 191 → 272 |

Abstaining on degenerate rows removes ~90% wrong names and costs **+67 / +56**
Unknown lines — it makes the owner's original complaint visibly worse while
making the transcript more truthful. That is a **product decision on the
"is a wrong name worse than Unknown" axis**, not an engineering call, and it
touches a shipped path adjacent to the one that regressed WER 0.0253 → 0.0823.
**I am not recommending it be shipped on this evidence.** What I am
recommending is that it be *decided*, with these numbers, and that any decision
be validated by a native replay rather than by this static simulation.

Instruments: `<scratch>/w12/{s3_score_lookup.mjs,s3b_score2.mjs,s3c_owner_exposure.py,s3d_text.py,s3e_abstain_sim.py}`,
`<scratch>/w12/lookup-score.json`, AMI word truth regenerated to
`<scratch>/w12/ami/` (repo fixtures untouched).

## 4. VERDICT

1. **The W10-CORRECTION is CONFIRMED**, with a caveat it did not carry: 51–58%
   of the degenerate NULL rows are audible at the embedder's own gate (so
   "the largest bucket is over silence" is false), **but** they are 23 and 35
   points *enriched for silence* against a random-window baseline and the two
   meetings disagree sharply (63% vs 39% audible). §1.
2. **The attribution path is settled** (§2): interval lookup against a kept
   acoustic run, `overlap > 0`; never embedding the row.
3. **The audible-NULL partition** (§2d/§2g): of 73 audible degenerate NULL rows,
   **19 are LUM-0146 write-loss (already fixed in tree)**, **5 are replay noise,
   not a real lookup miss**, and **49 are engine-side with no acoustic owner at
   all** (26 sub-floor, 20 overlap, 3 silence). The whole "engine already had an
   owner" family touches ≤19% of the on-screen Unknown lines.
4. **No fix is justified by the evidence.** The permitted candidate is already
   shipped; the remaining 49 rows need capabilities already measured and
   rejected (sub-floor padding: 1–2 lines, W8 §6a; overlap separation: LUM-0068,
   too slow); and neighbour inference is refuted.
5. **New, and more serious than anything in the brief: the shipped lookup is
   the refuted rule.** It attributes 234 degenerate rows (69–78% canonical
   backchannels, 161 to *named* identities) by a rule AMI word truth scores at
   **0% (≤250 ms) / 18.6% (≤600 ms) / 20.7% (≤1200 ms)** against a **91.1%**
   control. This should become a ticket.

## 5. WHAT I COULD **NOT** MEASURE — stated plainly

- **Correctness on the owner's own audio.** No speaker truth exists for his
  meetings. Every correctness figure here is AMI; every owner figure is a count
  or a composition. §3c is explicitly a compound of the two.
- **Whether each individual degenerate row is a listener's backchannel or the
  floor holder's own decoder burst.** 69–78% match a backchannel lexicon and
  128/129 + 105/105 are complete short utterances, which is strong but not
  per-row proof. Settling it needs word-level forced alignment of the owner's
  audio, which I did not do.
- **The true sub-cause split of P2.** Production's segmentation windows are a
  superset of the replay's (§2g), so the sub-floor / overlap / silence counts are
  upper bounds on "the engine had nothing".
- **AMI sample size at ≤250 ms is small**: 9 attributed of 50. The ≤600 ms
  (59 attributed) and ≤1200 ms (82) buckets carry the statistical weight; they
  agree, and the ≥2000 ms control (258 attributed, 91.1%) proves the scorer.
- **AMI abstains 82–89% where the owner's engine attributes 58% of degenerate
  rows.** The AMI attributed sample is the "covered by a kept run" case, which is
  the right one, but its base rate is not the owner's.
- **The managed 0.55 vs compiled 0.45 A/B** (W8 §5's lead). Not attempted:
  settling it requires the production consolidation/heal gates in the loop, which
  is a native-replay build, not a script. Approximating them is exactly what made
  it a lead rather than a finding. Left open.
- **Whether abstention (§3d) behaves as simulated in a live run.** §3d is a
  static re-grouping of persisted rows; it cannot model cascade effects on
  cluster promotion or enrolled-voice recognition.

## 6. GATES

No product code path was modified. No file in `apps/` was written. No git
state-changing command was run. The owner's `~/.lumen/lumen.db` was never
opened; all row data came from the pre-existing scratchpad dumps. Owner audio
was read read-only from the scratchpad and never copied into the repo. AMI word
truth was regenerated into the scratchpad; `.qa-fixtures/generated/` was not
touched.



---

# W11 — live e2e: recovery button, zero-transcript recovery, `auto` language (session 6)

(full write-up: `docs/project/handoffs/session6/W11-live-e2e.md`)

# W11 — live end-to-end recovery + `auto` language proof (qa-live-tester, session 6, 2026-07-29)

Continues session 5's W9 (`docs/project/handoffs/session5/W9-live-e2e.md`), which died
mid-run right after stopping its QA API to manufacture a zero-transcript session.

Three criteria to close, all in the **running Tauri app against the real Speechmatics API**:

1. **LUM-0153** — managed batch submit sent `config` as a *file part* instead of a form
   field → vendor 422/602 on every managed batch submit. Fix in
   `apps/api/src/providers/batch.ts`. Prove a real job is **accepted by Speechmatics**.
2. **LUM-0151** — a zero-transcript session recovers real text via the
   "Transcribe from saved audio" affordance.
3. **LUM-0158** — `auto` language detection reaches the vendor instead of being collapsed
   into the recap output language. Fix in `apps/api/src/app.ts`. Prove from the
   **captured outbound request** what language value the vendor actually received.

Evidence tier required: running app, driven as a user, window-id screenshots, real vendor.
Unit tests do not close any of these.

---

## 0. Baseline — taken 2026-07-29 08:09:13

| check | value at start |
|---|---|
| `~/.lumen/lumen.db` mtime / size | `Jul 28 22:33` / `66162688` (matches the mandated baseline) |
| `find ~/.lumen/tmp -type f \| wc -l` | **126** |
| listeners on 8787 / 8799 | **none** |
| listener on 8788 | `node` PID 40611 — **not mine, left alone** |
| my QA API port | **8801** (fresh) |

Binary `apps/desktop/src-tauri/target/debug/lumen`: mtime **Jul 29 05:08**, 112,137,480 bytes.
`find apps/desktop/src-tauri/src apps/desktop/src -newermt '2026-07-29 05:08:00'` → **0 files**.
No Rust source has changed since W9's build, so **no rebuild** — which also means the
QA-only `LUMEN_ENTITLEMENT_PUBLIC_KEY` baked into that debug binary by W9 is **unchanged**
(neither re-introduced nor removed by me). The owner-facing note from W9 still stands.

`apps/api/src/{app.ts,providers/batch.ts}` are TypeScript run by `tsx` at launch, so the
QA API picks up today's fixes with no build step.

## 1. Harness

Reusing W9's, port changed 8799 → 8801. Scripts live in `<scratch>/w11/`.

(appended as the run proceeds — see below)
- **QA API** `<scratch>/w11/start-api.sh` — port **8801**, `store=memory` (no `DATABASE_URL`,
  so the owner's control plane is untouched), real `LUMEN_SPEECHMATICS_API_KEY` read
  programmatically from the repo `.env` and **never printed** — only
  `speechmatics key present: yes (len 32)`. Health:
  `{"store":"ok","signing":"configured","speechmatics":"configured","assemblyai":"configured"}`.
  My PID: **93137** (validated via `lsof -nP -iTCP:8801 -sTCP:LISTEN`).
- **QA app** `<scratch>/w11/run-app.sh` — `LUMEN_TEST_DATA_DIR=<scratch>/w11/qa-root` (fresh),
  `LUMEN_TEST_AUDIO_FILE=<scratch>/w9/mic-12s.wav` (12.0 s, 16 kHz mono — batch is billed).
- **Outbound-request interceptor** `<scratch>/w11/intercept.mjs`, preloaded with
  `NODE_OPTIONS=--import`. It wraps `globalThis.fetch`, and for any
  `*.asr.api.speechmatics.com` call records the URL, each multipart part's name and whether
  it is a `FIELD` or a `FILE` part, the `config` value, the first 4 KB of the real multipart
  wire bytes, and the vendor's response status/body. It never records the Authorization
  header. Log: `<scratch>/w11/vendor-requests.jsonl`. This is what makes criterion 3
  provable from the wire rather than from a unit test.
- The Vite dev server on **1420** (PID 75613) is pre-existing and serves the debug binary's
  webview. Left running, not mine. The node on **8788** (PID 40611) was left alone.

### The LUM-0158 discriminator I chose
`post_meeting.rs:634-650` sends `language = settings.transcription_language` and
`fallbackLanguage = settings.summary_output_language`. So I seeded the QA root's
`config.json` with:

| setting | value | why |
|---|---|---|
| `transcriptionLanguage` | `auto` | the user's STT setting under test |
| `summaryOutputLanguage` | `bn` (Bengali) | becomes `fallbackLanguage` — the value LUM-0158 was wrongly substituting |
| `postMeetingBatchEnabled` | `false` | so no automatic batch pass masks the manual recovery button |

This makes the two outcomes **user-visibly different on English audio**, not just different
on the wire:
- **bug present** → vendor receives `bn`, English audio comes back as Bengali nonsense
  (and `default_language: bn` is a hard 400 for language identification).
- **fix present** → vendor receives `auto`, runs its own identification, returns correct English.

## 2. Manufacturing the zero-transcript session — DONE

W9's lever (`LUMEN_RELAY_WSS_URL` at a dead port) **does not work** and that is worth
recording: the desktop does not reach the vendor through the relay for this path. It calls
`POST /session/token` on the API and then connects to Speechmatics **directly**, so W9's
"dead relay" session still produced 26 live segments. Correct lever: **stop the QA API**,
which makes `/session/token` fail so live captions never start, while the local recorder
keeps writing audio to disk.

Sequence actually performed:
1. Validated the PID on 8801 read-only (`lsof -t` → `93137`, matched my recorded PID), then
   `kill -9 93137`. `/health` unreachable afterwards. Only ever that one exact PID.
2. Pressed **Record** in the running app. Sidebar showed `Recording · 00:06` and
   **`Vendor: Unknown`** — the live vendor never resolved. `shots/04-recording.png`.
3. The Pulse window (`shots/07-pulse.png`) showed the honest capture-progress line:
   *"Listening… Sound is coming through. Captions are still on the way."* — audio captured,
   captions never arriving. That is the LUM-0152 wording behaving correctly under a real fault.
4. Stopped from the Pulse window's stop button.

Result in the isolated DB:

| field | value |
|---|---|
| meeting | `190f9ff6-012a-4897-bbea-9b3890339abf`, title `Session-260729-0216-CERY` |
| status | `done` |
| `declared_language` | **`auto`** |
| `detected_language` | *(empty)* |
| `select count(*) from transcript_segment` | **0** |
| recording | `.../w11/qa-root/recordings/190f9ff6-…/1785291404.wav.enc`, 8,791,752 bytes |

### ⚠ Harness trap, repeat of W9's, cost me ~75 s of billed audio
The sidebar `Recording · mm:ss` pill is **not** a stop control — clicking it is a silent
no-op, exactly the failure W9 hit. The stop button lives in a **separate window**,
`name="Lumen Recording"` (id 4433, 380×168 at x=566,y=223), as the red square at PNG
(719,205) of a window-id capture. `winlist`/`winbounds` show both windows; capture and click
the Pulse window by its own name. Because of this the clip is **91.6 s**, not the ~15 s I
intended. Cost is still trivial (~1.5 min of batch), but the next agent should find the
Pulse window *before* pressing Record.

## 3. RESULT — all three criteria PASSED

One real Speechmatics batch job, submitted by the running app when a user pressed
**"Transcribe from saved audio"**. Job id `xsffs87a97`, region `eu1`, `duration: 91` s.

### Criterion 1 — LUM-0153, `config` as a form field: **PASSED**
Captured outbound submit (`<scratch>/w11/vendor-requests.jsonl`):

```
POST https://eu1.asr.api.speechmatics.com/v2/jobs
  FIELD config     = {"type":"transcription","transcription_config":{...},"language_identification_config":{...}}
  FILE  data_file    filename=session.wav mime=audio/wav bytes=8791724
```

Multipart framing actually emitted:

```
Content-Disposition: form-data; name="config"          <- NO filename= : a plain field
...
Content-Disposition: form-data; name="data_file"; filename="session.wav"
Content-Type: audio/wav
```

**Vendor response: `201 {"id":"xsffs87a97"}`** — a real job accepted by the real
Speechmatics API, not the old `422 {"code":602,"message":"config in formData is required"}`.
Screenshot `shots/18-transcript-tab.png`.

### Criterion 2 — LUM-0151, a zero-transcript session recovers text: **PASSED**
The session had **0** segments before the press. After it:
`select count(*) from transcript_segment` = **1**, containing real text:

> "And um , uh , the anti abuse stage , which only currently has one group which is called
> anti abuse . Uh , I think at some point there are plans to split anti abuse into two groups ."

Visible in the running app on the Transcript tab, attributed to `Speaker 1`, header now
showing `SPEAKERS 1` and `1 line` — `shots/18-transcript-tab.png`.
The recap then generated from it on its own (`shots/17-recovered-recap.png`).

### Criterion 3 — LUM-0158, `auto` reaches the vendor: **PASSED**
User's setting was `auto`; the recap output language (which becomes `fallbackLanguage`) was
`bn`. What the vendor actually received, from the captured outbound request:

```json
{"type":"transcription",
 "transcription_config":{"language":"auto","operating_point":"standard","diarization":"speaker"},
 "language_identification_config":{"low_confidence_action":"allow"}}
```

`language` is **`auto`**, not `bn`. No `default_language` field (which is what 400s for
Bengali). Three independent confirmations:

1. The outbound wire bytes above.
2. **Speechmatics echoed the config back** on `GET /v2/jobs/xsffs87a97`:
   `"transcription_config":{"diarization":"speaker","language":"auto","operating_point":"standard"}`
   — the vendor's own record of what it was asked for.
3. The vendor then ran its **own** identification and reported the result in the transcript
   metadata: `"language_pack_info":{"language_description":"English"}`,
   `"transcription_config":{"language":"en"}`, and per-word `"language":"en"`.

**The user-visible proof** (`shots/18-transcript-tab.png`) is the strongest single artifact of
this run: the **transcript is correct English** while the **session title and recap render in
Bengali** (`অ্যান্টি-অ্যাবিউজ স্টেজ বিভাজনের পরিকল্পনা`). Transcription language and recap
output language are now properly decoupled. Under the LUM-0158 bug the vendor would have been
handed `bn` and this English audio would have come back as Bengali.

### One-line note for the orchestrator (LUM-0152 list pill)
**Correct.** The list row rendered the amber **"No transcript"** pill, not green `Done`
(`shots/10-list-pill-crop3.png`). Launched via `<scratch>/w11/run-app.sh` against the
pre-existing Vite dev server on 1420, and I pressed **Cmd+R** to reload the webview *after*
your 08:15 edit, so this was the current bundle, not a stale one.

## 4. Isolation + owner-data verification

| check | baseline 08:09 | after the full run |
|---|---|---|
| `~/.lumen/lumen.db` mtime / size | `Jul 28 22:33` / `66162688` | **`Jul 28 22:33` / `66162688` — untouched** |
| `find ~/.lumen/tmp -type f \| wc -l` | 126 | **126** |
| newest file in `~/.lumen/tmp` | — | `04:50:27` (predates my run) |
| newest entry in `~/.lumen/recordings` | — | `Jul 28 20:45` (predates my run) |

**The decrypted plaintext went where it should.** The recovery decrypted 8,791,724 bytes to
`<scratch>/w11/qa-root/tmp/190f9ff6-…_c8f17d9c-….wav` — inside the isolated QA root, not
`~/.lumen/tmp`. The `crypto/mod.rs:731` fix holds **at runtime**, confirmed empirically, not
from the diff. My app run touched nothing of the owner's.

### ⚠ NEW FINDING — `cargo test` runs against the owner's REAL `~/.lumen`
`find ~/.lumen -newermt '08:09'` returned two entries: the **directories**
`~/.lumen/tmp` and `~/.lumen/recordings`. A directory's mtime only moves when an entry is
added or removed, so something was creating and deleting inside the owner's real data root.
It was **not my app**. Evidence:

- Both directories carried mtime `08:26:31`, then `08:27:27`, while no file inside either was
  newer than `04:50:27`. Counts stayed at 126, so whatever it is cleans up after itself.
- A Rust **test binary** `target/debug/deps/lumen-acbfdc78767fee3e` (PID 52204, another
  agent's concurrent `cargo test`) started at **08:27:26** — one second before the
  `08:27:27` stamp. A controlled re-measure (`stat`, sleep 8, `stat`, no `find` traversal)
  held steady at `08:27:27`, so the churn tracks test-binary starts, not my polling.

Mechanism, from `runtime_paths.rs:44-56`: `lumen_data_dir()` redirects **only** when the full
replay quartet is set — `LUMEN_TEST_REPLAY`, `LUMEN_TEST_DATA_DIR`, `LUMEN_TEST_API_TOKEN`,
`LUMEN_TEST_API_USER_ID`. A bare `cargo test` sets none of them, so it falls through to
`normal_lumen_data_dir()` = the owner's real `~/.lumen`. Any test exercising code that touches
`tmp/` or `recordings/` operates on the owner's real directories. Nothing was lost this time,
but this is the same hazard class as the original `decrypt_to_temp` bug, one layer over.
Worth its own ticket: make `lumen_data_dir()` fail closed under `cfg(test)`.

## 5. Product defects observed (not blocking the three criteria)

1. **A live-vendor connection failure is misreported as `no_speech_detected`.** The app knew
   the truth — `app.log`:
   `[recording] Speechmatics kick-off failed: session token request failed: error sending request for url (…/session/token)`
   — but `capture-failures.json` recorded `{"code":"no_speech_detected"}` and the Recap tab
   told the user *"Lumen processed the audio and found nothing it could transcribe. If you
   expected words here, check that the right microphone and system audio were captured."*
   Both halves are false: Lumen never processed the audio, and the microphone was fine — the
   Pulse window had been showing *"Sound is coming through"* the entire recording. It sends
   the user to debug the wrong thing. The correct wording already exists in the product and
   appeared later on the same screen (*"The transcription service could not be reached"*), so
   this is a **classifier** bug in the live path, not missing copy. `shots/09-meetings-list.png`.
2. **The capture-failure banner is not cleared after a successful recovery.** After the
   transcript existed and the recap was generating, the amber banner still read *"…this
   recording was never turned into text."* `shots/17-recovered-recap.png`. Data correct, UI
   stale — invisible to any DB check.
3. Cosmetic: Settings says *"Stored at ~/.lumen/config.json"* even when the app is running on
   a different data root. Only reachable in QA/replay mode.

## 6. Cleanup / state left behind
- QA API on 8801 and the QA app instance were mine and are stopped (exact validated PIDs only).
- 8788 (PID 40611) and Vite 1420 (PID 75613) were pre-existing and left untouched.
- No git state-changing command was run at any point.
- I did **not** rebuild the desktop binary (no Rust source changed since W9's 05:08 build), so
  W9's note stands unchanged: `target/debug/lumen` still carries the QA-only
  `LUMEN_ENTITLEMENT_PUBLIC_KEY`. I neither re-introduced nor removed it.
- **Billed vendor usage: one Speechmatics batch job, 91 s of audio** (job `xsffs87a97`). Over
  my ~15 s target because of the Pulse-window stop-button trap described above.

## W15 — UPGRADED to tier 1 by W11's live run (ORCHESTRATOR)

The "No transcript" list pill I applied earlier was recorded as **unit tier only, not
photographed in the running app**. W11 (live QA) had to create a zero-transcript session for
its own criterion 2, so I asked it to grab the meetings list on the way past.

**Confirmed in the running app:** amber **"No transcript"** at 0 segments, reverting to green
**"Done"** after a successful recovery — both observed. W11 reloaded the webview (Cmd+R at
08:22) *after* my 08:15 edit, so this was the current bundle and not a stale one; it stated
that explicitly because a stale-bundle "Done" would have been indistinguishable from a failed
fix. **Evidence tier for W15 is now 1 (running app), not 4 (unit).**

Both halves of the behaviour are now observed, which is the part that matters: the pill is
derived from `COUNT(transcript_segment.id)`, so recovery clearing it is not extra wiring — it
is the same expression re-evaluating.

## ORCHESTRATOR — owner-data integrity re-verified mid-session, after a live hazard report

W11 reported that **a bare `cargo test` runs against the owner's REAL `~/.lumen`**:
`runtime_paths.rs:44-56` `lumen_data_dir()` redirects to `LUMEN_TEST_DATA_DIR` **only** when
the full replay quartet (`LUMEN_TEST_REPLAY=1` + data dir + token + user id) is set, and falls
through to `normal_lumen_data_dir()` otherwise. `cargo test` sets none of them. This is the
same hazard class as the `crypto::decrypt_to_temp` bug that previously wrote plaintext meeting
audio into the owner's real `~/.lumen/tmp`.

Three specialists were running `cargo test` at the moment this landed, so I checked
immediately rather than at the end:

```
~/.lumen/lumen.db      mode=-rw-r--r--  size=66162688  mtime=Jul 28 22:33:07   (baseline, unchanged)
~/.lumen/lumen.db-wal  mode=-rw-r--r--  size=1149512   mtime=Jul 28 22:33:27   (baseline, unchanged)
~/.lumen/dev.key       mode=-rw-------  size=32        mtime=May  5 17:48:50   (baseline, unchanged)
~/.lumen/tmp           126 files, 8,275,416 KB                                 (baseline, unchanged)
find ~/.lumen -newermt '2026-07-29 08:00:00' -type f   →  ZERO FILES
```

**Nothing under `~/.lumen` was modified.** W11's own observation was that only the
*directories* `~/.lumen/tmp` and `~/.lumen/recordings` had their mtimes touched by a
concurrent test binary (PID 52204), with no file created, lost or altered — consistent with
what I measure.

Worth noting as the counter-example that proves the design point: W14's new permission tests
**do not** have this exposure, because it deliberately split `DbHandle::open()` into
`open()` / `open_at(path)` so the real startup sequence could be replayed against a seeded
scratch directory **without** touching `HOME` or `LUMEN_TEST_DATA_DIR` — which are
process-global and would race a parallel test suite. That is the pattern the rest of the suite
needs.

**The hazard is real, has not fired, and is now ticketed.** It is luck rather than design that
no test in the current suite writes a file through `lumen_data_dir()`; the next one added
would, silently, into the owner's real meeting store.

---

## W13-REFUTE — adversarial verification of the W13 `transcript_document` egress audit (session 6)

Full working notes: `docs/project/handoffs/session6/W13-REFUTE.md`. Read-only throughout; live
`~/.lumen/lumen.db` never opened (mtime `Jul 28 22:33:07` / size `66162688` re-verified unchanged
at end); all queries against `<scratch>/lumen-copy.db` with `file:…?mode=ro`; no remote Turso
query; principals recorded only as sha256 prefixes.

### Verdicts

| target | verdict |
|---|---|
| **F6** "sync is armed and has run; documents have left" | **SURVIVES the conclusion, 4 of its 5 evidence pillars REFUTED.** I found the actual receipt, which W13 did not use. |
| **F3** "Speechmatics identifier is an Art. 9 biometric template" | **SURVIVES the conclusion, its technical evidence REFUTED.** Correct for a different, vendor-documented reason. |
| **F5** "6 of 7 templates survive only in the frozen snapshot" | **SURVIVES**, independently reproduced, and stronger than stated. |
| **F1/F2** plaintext gzip + PII enumeration | **SURVIVES**, every figure reproduced; no seal-before-bind exists. |
| **F4** "`transcript_document` push has no consent check" | **SURVIVES**; no upstream gate at enqueue, claim, or reader. |

### WORSE DEFECT — the LUM-0159 fix resurrects erased biometric templates

`db/mod.rs:3871-3944` `scrub_vendor_speaker_prints_from_documents` (run on **every DB open**,
wired at `db/mod.rs:2038-2046`) correctly strips the vendor speaker prints out of the stored
`transcript_document` blobs and re-enqueues them so the polluted remote copy is overwritten —
but at `:3912-3918` it also writes each print **back into the live `speaker` table** for rows
whose column is `NULL`/`''`/`'[]'`.

`'[]'` is not "never had one". The column is `TEXT NOT NULL DEFAULT '[]'` (`db/mod.rs:270`), so
`'[]'` is simultaneously the default *and* the post-removal state written by
`take_pending_speechmatics_identifiers_for_speaker` (`:7352-7357`), by speaker-merge (`:8440`),
and by the **voice-library wipe** at `:8711-8715` — whose own comment says it clears that column
precisely so the prints cannot "re-seed the library", next to `:8692-8694` "…backfill paths
cannot resurrect a profile".

Measured: 7 doc-borne prints on 7 speaker ids; **6 sit on live rows at `'[]'` and will be
written back**; 1 is already populated and is skipped. All 7 rows are currently
`name IS NULL`, `voice_profile_id IS NULL`, `match_source='unknown'`; `voice_profile_identifier`
has 0 rows. Result on next launch: six GDPR Art. 9 templates that local storage had discarded
reappear in the live table, announced only by a `log::warn!`. This turns F5's Art. 17 finding
into a worse one — erasure actively undone, on a schedule, by the privacy fix. `speaker` is
off the sync plane (`turso.rs:304-310`), so this is a retention defect, not egress. **Nothing was
changed; this is an observation.**

### The receipt F6 needed (and missed)

`sync_pull_cursor` holds **three** principals. W13 quoted the stale one (2026-06-27 /
2026-07-06). The current principal's `transcript_document` cursor reads
`pulled_through = 1785250063666` = **2026-07-28T14:47:43.666Z**, `last_synced_at` =
14:47:48.751Z. `pull_tick.rs:783-785` advances that cursor **only when the remote returned
rows**, and the watermark **is the remote row's `updated_at`** (`turso.rs:2319-2321`,
fetch at `:2362-2381`). The newest **local** document has `updated_at` = the identical
millisecond, 1,056,305 bytes, 1,002 segments, for a meeting recorded on this machine
(local `recording.encrypted_path`, 14:08:35 → 14:45:46, 2,215,046 ms). A ~1.0 MB gzip transcript
document of the owner's meeting was on the Turso remote. *(Residual assumption: that the remote
row was authored by this device rather than a sibling device on the same account — either way
the content reached the remote, and the audio is on this machine.)*

### Refuted sub-claims to stop repeating

- `cloud_sync_last_success_unix_ms` is **not** a push receipt. `push_tick.rs:197-198` says
  "ping + push tick **(any rows or none)**"; the only writer is `:766` behind
  `push_ok && pull_ok && !hit_round_cap && pending_after == 0` — an **empty queue satisfies all
  four**.
- `row_version` is **not** a push counter. `transcript_document.rs:892-903` does
  `row_version = row_version + 1` on every **local** re-serialisation; nothing in the push path
  bumps it. Histogram `2×47, 3×101` = local rewrites.
- `user_id` non-NULL is **not** evidence of transmission — stamped at local write
  (`transcript_document.rs:880, 899, 927`).
- Empty `sync_state` does **not** entail "everything was pushed": the pull-adopt path
  (`transcript_document.rs:735`), `heal_transcript_push_stale_local` (`db/mod.rs:3299`) and the
  empty-relational branch (`transcript_document.rs:1029-1036`) all delete queue rows without a push.
- Non-empty `LUMEN_CLOUD_SYNC_URL` is **not** "the entire opt-in": `turso.rs:40-65` also requires
  a bearer **and** `cloud_sync_remote_actor_ready()` (`turso.rs:12-24`), and `push_tick.rs:607-609`
  honours a `cloud_sync_paused` setting. (The `.env` **does** reach the desktop process —
  `main.rs:151-189, 234`; that attack failed.)
- "1,100 bytes ≈ 275×f32 / 550×f16 / 1100×int8, i.e. an embedding" is **numerology**. Measured
  entropy 7.79–7.85 bits/byte, χ² 222–305 (df 255) — uniform. As f32 only 12.7% of values land
  in `[1e-6,1e3]`; as int8 std = 72.6 across the full range. It is ciphertext. The 98.91%
  pairwise difference is what *any* random payload gives and proves nothing.
  **The Art. 9 conclusion still holds**, on vendor text W13 did not cite:
  `<scratch>/sm_deployments_container_speaker-identification.md:5,18` — secrets "generate and
  validate speaker identifiers", and the transcriber "accept[s] identifiers **encrypted with
  older secrets**", mounted into a self-contained container (`:20-33`). A container that
  validates locally cannot be dereferencing a server-side handle ⇒ the identifier carries the
  recognition material, encrypted. Severity stays HIGH but rests on co-location with the 183
  names, not on "readable voiceprints".

### Citation defect

**Every `db/mod.rs` line reference in W13 is stale** (offsets +68 to +449; the auditor's own
edits landed after the citations were taken). Notably W13 points at `db/mod.rs:3461-3479` /
`:3483-3494` for the queue-drain functions, which actually live at **3803-3821** / **3825-3837**;
`db/mod.rs:3482-3504` is transcript *conflict-resolution* code. Full mapping table in
`session6/W13-REFUTE.md`. `push_tick.rs`, `turso.rs`, `transcript_document.rs` and
`voiceprint_sync.rs` citations resolve correctly, and F8's two consent-copy quotes are
verbatim-accurate (`db/mod.rs:10132-10154`).

---

## W12-REFUTE — adversarial verification of `session6/W12-degenerate-attribution.md` (2026-07-29)

Agent: adversarial verifier. Full log + instruments:
`docs/project/handoffs/session6/W12-REFUTE.md`; scripts in `<scratch>/w12r/`.
Gates: no git state-changing command; owner DB never opened; nothing under
`apps/` modified; owner audio read read-only from the scratchpad.

**The headline survives, in a materially weaker form.** Corrected statement:

> `local_speaker_evidence` (`live_transcript_buffer.rs:797-814`) attributes 234
> degenerate ≤250 ms rows across the owner's two meetings, 161 to a **named**
> identity, 69–78% canonical backchannels. On the AMI duration band those rows
> actually occupy (250–1200 ms true extent) and at the offset production uses,
> it is **13–23% correct** vs **86–91%** for turns ≥2 s. Excluding the ~26% that
> are the floor holder's own mid-turn filler leaves **~174 rows / ~101 named**.

**Dropped:** "0%" (Wilson CI on 0/9 is [0.0, 29.9]); "≤250 ms" as the matched
population; "91.1%" (91.0% own-span, 85.6% at the honest 60 ms window); and
"the shipped lookup **IS** the rule W8 §6c rejected" (same mechanism, different
rule — §6c used a ±1000 ms *window-dominant* selector, the shipped rule uses
max-overlap on the row's own 60 ms).

**Verdicts:** T1a WEAKENED, T1b WEAKENED, **T1c REFUTED** (population transfer
invalid), T2 SURVIVED (stamp *leads* by 80–115 ms, not trails — the emulation is
too generous, not too harsh), T3 SURVIVED (W12's own unreported 60 ms control =
85.6%; window width is not the driver, duration is, with a step at
`MIN_EMBED_SAMPLES` = 1.2 s), T4 counts SURVIVED **exactly**, T4 base-rate attack
FAILED (lexicon is ~100% specific: 0/749 and 0/230 among long rows), T4 leap
WEAKENED, T5 SURVIVED (line numbers wrong: `:1151-1171` not `:1086`),
T6 SURVIVED (independent re-implementation reproduces +67 / +56 exactly).

**WORSE, found while verifying T5 — new, unticketed.** With `local_first` and the
audio-clock scheduler running, `live_transcript_buffer.rs:1151` takes the
`else if` branch for **every vendor final ≥1.2 s**, and
`embedding_worker.rs:585-586` rewrites it to `[final.end − 4000, final.end]` —
an **off-grid, overlapping** context. Measured: **+749 extra windows on 554 grid
windows (`a6ee2513`, +135%)** and **+230 on 298 (`0e2e0bee`, +77%)**. Two in-tree
comments assert the opposite — `embedding_worker.rs:442-444` ("the audio clock
**exclusively** owns local contexts") and `live_transcript_buffer.rs:1313-1315`
("audio-clock contexts … are **deliberately non-overlapping**"). Consequences:
~2× the designed embedding work; a ~2× denser self-overlapping timeline so
**more** short rows clear `overlap > 0`; and frequent ties that
`overlap >= *amount` resolves to whatever was recorded last.

**Weakest load-bearing sub-claim (of the corrected finding):** that AMI's sparse
replay kept-run list stands in for production's local timeline. It does not —
see above. Every correctness number in W12 *and* in this refutation is computed
on the sparse timeline. Settling the magnitude needs a native replay.

**Recommendation: P1** for the attribution finding (real, verified, but not 0%,
exposure ~174/~101, no owner-side truth possible, and the only remedy costs
+38…+67 Unknown lines — needs a *decided* trade-off, not a drop-everything fix),
plus a **separate P2** for the off-grid context duplication, which is also the
confound that makes the P1 number un-measurable today.

**Self-correction appended to W12-REFUTE (my own overreach):** the "floor-holder
sandwich" test is partly circular — whenever the stamp falls inside a floor
holder's run the lookup *must* return that speaker, so "assigned == both
neighbours" is not independent evidence the rule is right. A follow-up
discriminator (is there a real ≥150 ms acoustic pause in the bracket?) splits the
60 sandwiched rows 29 / 31 and **both halves stay ambiguous**. Correct reading:
W12's premise "backchannel ⇒ listener, not the floor holder" is **not
established by W12 and not established by me**; exposure is a **range,
~174–234 rows / ~101–161 named**, not a subtraction. Weakest load-bearing
sub-claim is therefore a tie between the sparse-timeline stand-in and this
premise — and a native production-faithful replay with forced alignment on the
owner's audio would settle both at once.

---

## W19 — LUM-0161 candidate 3 (backchannel rendering), ux-reviewer

Full log: `docs/project/handoffs/session6/W19-backchannel-rendering.md`.
Instruments: `<scratch>/w19/` — a vitest project that **imports the production
`groupIntoSentences` / `buildSpeakerNameMap` / `stableSpeakerOrder` /
`speakerCaptionName`** rather than replicating them.

**Instrument validated first:** reproduced the published denominators exactly —
`a6ee2513` 190 lines / 73 Unknown (38.4%), `0e2e0bee` 191 / 88 (46.1%).

**Finding 1 — the ticket's candidate 3 is aimed at a population that barely
exists.** Of the degenerate ≤250 ms attributed rows, **122/129 (94.6%) and
95/105 (90.5%) are merged INTO a multi-segment line**, not standalone. Only 7
and 10 have their own row. The wrong name is not *on* a backchannel row; it is
*inside a named person's paragraph*. **60/190 and 46/191 lines that print a real
person's name contain ≥1 mis-attributed degenerate row** (55.6% / 45.5% of all
named lines).
→ **"Merge the backchannel into the adjacent line" is already the shipped
behaviour and IS the falsehood mechanism.** It must be rejected, not chosen.

**Finding 2 — a semantic backchannel classifier is neither achievable nor
needed.** `yeah.` and a one-word real noun are structurally identical
(1 word, ≤10 letters, terminal punctuation, 60 ms). A per-meeting recurrence
gate does separate them but is unusable: it is meeting-global state (**not
derivable in the Pulse webview, a separate JS realm**), it demotes retroactively
as counts cross K (motion failure on the live surface), and it costs the whole
benefit (Unknown lands at 87 / 76, worse than today's 73 on `a6ee2513`).
Adopted instead: an **unattributable-micro-utterance** predicate — pure function
of one grouped line, `label === Unknown ∧ isComplete ∧ ≤3 words ∧ ≤12 alnum
chars ∧ ≤1200 ms ∧ not a question`. FP **0/94 and 0/86** on long correctly-
attributed lines, **0/212 and 0/134** on the ≥2000 ms control-class segments;
disagreement with an English backchannel lexicon **15.9% / 25.3%**, and its
severity is bounded because the predicate only fires on lines that are *already*
`Unknown speaker`, so it can never remove an attribution — only prominence.

**Finding 3 — the numbers, in the mandatory order, for abstention + aside
rendering (W3):**
**(a) rows repaired 0. (b) rows attributed −129 / −105 (95 / 66 named).
(c) fraction CORRECT of what is withdrawn: 0% at ≤250 ms (0/9, AMI word truth),
7.5–18.6% at wider cut-offs.** Presentation, reported separately and never as
correctness: **Unknown labelled lines 73→58 and 88→49** — i.e. **−15 / −39 vs
today and −82 / −95 vs the ruled abstention baseline (140 / 144)**. Named lines
contaminated by a degenerate row: **60→0 and 46→0** (abstention's doing).
Robust across abstention cut-offs 250–600 ms and across four detector settings.

**Finding 4 — a11y, measured over the real backdrop stack (bg-deep → app-canvas
→ glass), worst of plain/aura:** `--lumen-text-secondary` **5.00–8.54:1 passes
in all four themes** and is the proposed de-emphasis colour; `--lumen-text-muted`
**3.02–3.74:1 fails 4/4**; `--lumen-text-tertiary` **3.40–5.05:1 fails 3/4**; a
`--lumen-hover-surface` chip fill is **1.14–1.27:1** against the glass (3:1 needs
ink alpha 0.33–0.46, outside every surface token). De-emphasis is therefore
**structural + size, never a contrast reduction**.
Adjacent defects found, worth their own ticket: `.lumen-transcript-time`
(`index.css:822`) uses `--lumen-text-muted` → **fails 4.5:1 in all four themes**
while labelling the seek control; `--lumen-transcript-partial-text`
(`themes.css:275,427,596,760`) fails in **3 of 4** themes and is the in-flight
caption, the most-read text on the live surface; and the live transcript has
**no `aria-live` region at all**.

**Finding 5 — candidate 1 has an unpriced cost the ticket does not list.**
`export.rs:100` (`format_transcript_txt`) starts a new labelled block whenever
the label changes, so every abstained backchannel **splits a speaker's block in
the exported .txt/.md**; the same fragmentation reaches the recap prompt via
`post_meeting.rs:73-96` → `coalesce_db_transcript`. The *rendering* change is
inert on all of these (export/recap/assistant read segments, not React state).

**Verdict:** candidate 3 does **not** replace abstention — it **pays for it**.
Demotion alone removes **0** wrongly-named lines. Ship them together or the
ticket trades one complaint for another. Still bound by the ruling's condition
(1): validate by **native replay**; my instrument proves the rendering
arithmetic, not the pipeline.

**Weakest load-bearing sub-claim:** that `speakerCaptionName(...) === "Unknown
speaker"` is the right demotion gate. It couples rendering to the attribution
outcome, so if a later change makes provisional clusters nameable, the aside
population shifts under it. It is also the reason the FP severity argument holds,
so it cannot simply be dropped — it would need re-measuring, not removing.

Gates: `Tests  965 passed | 1 skipped (966)` (unchanged); `tsc --noEmit` clean;
no repo source file written; no git state-changing command; `~/.lumen/` untouched.
# W14 — mandate sweep (staff-engineer, session 6)

Started 2026-07-29. Append-only. Items: A (db perms), B (uplink tap instrument), C (ring producer cap), D (finish_reason).

## Baseline captured (owner's ~/.lumen, DO NOT MUTATE)
```
/Users/numanibnmazid/.lumen/lumen.db      mtime=Jul 28 22:33:07 size=66162688 mode=644
/Users/numanibnmazid/.lumen/lumen.db-wal  mtime=Jul 28 22:33:27 size=1149512  mode=644
/Users/numanibnmazid/.lumen/lumen.db-shm  mtime=Jul 29 04:44:52 size=32768    mode=644
lumen.db.bak-20260518-010059                                    mode=644
lumen.db.bak-20260518-010400-before-transcript-doc-wipe         mode=644
lumen.db.legacy-1779310709.sqlite.bak                           mode=644
lumen.db.legacy-1779483568.sqlite.bak                           mode=644
dev.key                                                         mode=600 (already correct)
```

## Status log
- [ ] Item A
- [ ] Item B
- [ ] Item C
- [ ] Item D

---

## ITEM A — `~/.lumen/lumen.db` still 0644 (P1) — **FIXED + VERIFIED (native replay)**

### The four questions, answered from the code

Both functions are **entirely uncommitted session-5 work** — `git show HEAD:apps/desktop/src-tauri/src/db/mod.rs | grep restrict_` returns nothing. So "pending a rebuilt-binary launch" is literally true: the binary the owner is running does not contain this code at all.

1. **Does it chmod an already-existing 0644 file, or only govern new writes?**
   It repairs existing files. `restrict_file_permissions` (`db/mod.rs:735`) calls
   `std::fs::set_permissions(path, 0o600)` on any path that exists and is not already
   0600. Not create-time-only. **Question 1: already correct.**
2. **Every startup, or only first run?**
   Every startup. `main.rs:278` `DbHandle::open()` is the sole production DB open;
   `restrict_local_db_permissions(&path)` sits unconditionally in its body, after
   `Connection::open` + `RUNTIME_PRAGMAS` and before any query. No first-run guard.
   **Question 2: already correct.**
3. **Sidecars + the four `.bak` files?**
   `-wal`/`-shm`/`-journal` and the four siblings: yes, covered.
   **But the coverage was incomplete, and this is the real defect.**
4. **Loud or silent on failure?**
   Was silent on success and half-silent on failure. **Fixed** — see below.

### The defect found (question 3) — a fifth location nobody had named

`~/.lumen/backups/local-20260520T180145Z/` holds a **19,161,088-byte full `lumen.db`
copy and an 8,182,352-byte `lumen.db-wal`, both 0644**. The old scan could not reach
them for two independent reasons:

- it is `read_dir(dir)` on the data root only — **it does not recurse**;
- the files inside keep the **original names** (`lumen.db`, `lumen.db-wal`,
  `lumen.db-shm`), so the `name.contains(".bak")` filter rejects all three.

The doc comment claimed it covered "every sibling backup this code has ever produced".
It did not: `git log -S'backups'` shows the staged-backup writer was removed in
`265403f` ("forward-only schema, Turso bootstrap, conflict comparator"). Nothing in the
tree writes `backups/` any more — but ~27 MB of plaintext transcript DB + WAL is still
sitting there world-readable, and would have stayed 0644 forever.

### Fix (`apps/desktop/src-tauri/src/db/mod.rs`)

- New `is_local_db_artifact(name, base)` predicate — exact name, `-` sidecars, `.bak`
  copies — replacing the inline filter, so the rule is one testable thing.
- New `restrict_db_artifacts_in_dir(dir, base, skip)` — non-recursive per directory,
  applied to the data root **and** to each `backups/<stamp>/` one level down.
- `restrict_file_permissions` now returns whether it narrowed the mode (existing
  callers ignore it; no `#[must_use]`, no warning).
- **Loudness (question 4):** success used to be completely invisible, which is exactly
  why "is this wired?" was unanswerable from a log. Now: `log::info!` with the count
  when >0; `log::warn!` on an unreadable directory (previously a silent `return`);
  `log::error!` if the **main DB** is still not 0600 after the sweep. Kept non-fatal —
  refusing to open the DB over a chmod failure would be worse, and that trade-off is
  now stated in the doc comment rather than implied.
- `DbHandle::open()` split into `open()` -> `open_at(path)`. `open()` is the only
  production caller and passes `db_path()`. This exists so the **real** startup
  sequence can be replayed against a seeded directory without mutating `HOME` /
  `LUMEN_TEST_DATA_DIR`, which are process-global and would race the parallel suite.

### Evidence — native replay, not a diff read

`real_startup_open_repairs_an_existing_0644_install` drives `DbHandle::open_at` — the
actual startup sequence — against a scratch install: mint a real current-schema DB,
force the whole file set to 0644 (reproducing the owner's measured layout, including a
staged `backups/<stamp>/lumen.db`), relaunch, assert 0600. It also writes a row after
the sweep and re-checks the sidecars, which proves the once-per-start sweep is
sufficient: SQLite derives WAL/journal mode from the database file, so sidecars minted
after the sweep come up 0600 on their own.

```
running 5 tests
test db::local_db_permission_tests::artifact_predicate_matches_every_plaintext_family_and_nothing_else ... ok
test db::local_db_permission_tests::absent_and_malformed_neighbours_are_survivable ... ok
test db::local_db_permission_tests::tightens_preexisting_0644_files_across_the_whole_family ... ok
test db::local_db_permission_tests::second_pass_is_a_no_op_and_does_not_rewrite_modes ... ok
test db::local_db_permission_tests::real_startup_open_repairs_an_existing_0644_install ... ok

test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 913 filtered out; finished in 0.03s
```

Note: before this change `restrict_local_db_permissions` and `restrict_file_permissions`
had **zero tests of any kind** — a security control with no coverage.

### OWNER-GATED one-time action (I did not run this)

The code fix repairs everything at the next launch of a rebuilt binary. If the owner
wants it sealed before then, this is the exact command — read-only on content, chmod
only, no deletes:

```sh
chmod 600 ~/.lumen/lumen.db ~/.lumen/lumen.db-wal ~/.lumen/lumen.db-shm \
          ~/.lumen/lumen.db.bak-* ~/.lumen/lumen.db.legacy-*.sqlite.bak \
          ~/.lumen/backups/*/lumen.db ~/.lumen/backups/*/lumen.db-*
```

**Behaviour change the owner will see:** the next launch of a rebuilt binary will also
tighten `~/.lumen/backups/**`, which previous builds left alone. Same action already
shipped unconditionally for the four `.bak` siblings; it only removes group/other read
and cannot lose data.

---

## ITEM D — `finish_reason` last hop (P1) — **FIXED + VERIFIED (native replay)**

### Verification of the two recorded claims

- **"`finish_reason` still does not reach `guard_assistant_reply_with_stop` on the
  managed path — last hop is `cloud/api_client.rs`."** — **TRUE, confirmed.** Two
  breaks, not one:
  1. `api_client.rs:500` `proxy_llm` was typed `Result<String, String>` and parsed the
     body as an untyped `serde_json::Value`, reading only `.get("content")` at `:529-533`.
     The word `finish` did not appear anywhere in the file. The server's `finishReason`
     arrived on the wire and was discarded there.
  2. Even with (1) fixed, `session_chat_ai.rs:425` and `:443` called
     `guard_assistant_reply`, whose entire body was
     `guard_assistant_reply_with_stop(reply, source_max_s, None)` (`:1100`). The managed
     branch never constructed `RawCompletion` at all, so the field was absent from that
     path by type, not merely unset.
- **"`CHAT_MAX_TOKENS` is still 1_024 server-side (`app.ts:182`)."** — **STALE. Already
  fixed in the working tree.** `apps/api/src/app.ts:192` is `2_048`, matching
  `session_chat_ai.rs:29`. `git show HEAD:apps/api/src/app.ts` shows `1_024` at line 182,
  so this was fixed uncommitted in an earlier session and the record was never updated.
  **No action taken; nothing to do here.**

### Consequence that was live before this fix

`truncated` at `session_chat_ai.rs:1119` was unconditionally `false` for managed users —
the default configuration. A reply cut off at the 2048-token ceiling ends mid-sentence
with the final unit uncited, `filter_units_to_evidence` drops that unit, and the user
was told "I couldn't verify that answer against this meeting's transcript" — a grounding
failure, for what was a length problem. The operational log printed
`finish_reason=unknown` on every managed answer, so the metric could not tell them apart
either. That is exactly the outcome the LUM-0143 comments at `llm.ts:25-32` and
`app.ts:2815-2819` were written to prevent: the server half landed, the desktop half did not.

### Fix

`apps/desktop/src-tauri/src/cloud/api_client.rs`
- New `ProxyCompletion { content, finish_reason }`. `proxy_llm`, `proxy_chat`,
  `proxy_chat_cross` now return it; `proxy_recap` keeps its `String` shape via `.content`.
- `proxy_llm_at(base, token, ...)` split out so the wire hop is replayable against a
  loopback server without setting the process-global `LUMEN_API_URL`.
- `parse_proxy_completion` reads `finishReason` **exactly** — deliberately not also
  accepting `finish_reason`. A tolerant alias would have kept silently yielding `None`
  if the server renamed the field, which is the precise failure being fixed. Blank and
  whitespace values normalise to `None` (unknown), never to a confident `"stop"`.

`apps/desktop/src-tauri/src/session_chat_ai.rs`
- Managed branch carries `completion.finish_reason` into
  `guard_assistant_reply_with_stop` on both the first reply and the evidence-repair
  round trip.
- `guard_decision_reply` gained a `finish_reason` parameter — it was stop-blind on
  **both** managed and BYO, a second smaller break on the same path. `finish_decision_audit`
  now carries `(String, Option<String>)`; the BYO audit switched from
  `request_local_chat` to `request_local_chat_detailed` so it has a reason to pass.
- **`guard_assistant_reply` is now `#[cfg(test)]`.** Every production caller passes a
  real stop reason, so the stop-blind wrapper has no production callers left; gating it
  makes it *impossible* to reintroduce the bug by picking the wrong overload. This also
  kept the dead-code set at the sanctioned four — the orphaned wrapper showed up as a
  fifth warning the moment the last production caller was rewired, which is exactly the
  signal this project relies on.
- **Loud-failure gap closed.** When the answer is truncated *and* nothing survives the
  evidence filter, the reply is now
  `UNVERIFIED_ASSISTANT_REPLY + "\n\n" + TRUNCATED_ANSWER_NOTICE` instead of a bare
  grounding failure. Appended, not prepended, so `classify_assistant_reply` still reads
  the leading sentinel and the stable IPC classification (`verification_failed`) does
  not move.

### Evidence — native replay of the broken hop

`a_length_cutoff_survives_the_managed_wire_hop` runs a real reqwest round trip over a
real loopback TCP socket against the byte-exact body `apps/api` emits
(`{"content":…,"usage":{…},"finishReason":"length"}` — flat, camelCase, `app.ts:2812-2820`).
Reading the diff could not have caught a key-name mismatch; this does.

```
test cloud::api_client::proxy_completion_tests::a_missing_content_is_still_an_error ... ok
test cloud::api_client::proxy_completion_tests::an_absent_or_blank_finish_reason_is_none_not_a_false_stop ... ok
test cloud::api_client::proxy_completion_tests::a_normal_finish_survives_too ... ok
test cloud::api_client::proxy_completion_tests::a_length_cutoff_survives_the_managed_wire_hop ... ok
test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 921 filtered out
```

`dropping_the_stop_reason_changes_the_users_answer` is the regression guard: it asserts
the reply is **different** with and without the stop reason, for both the partially-cited
and the wholly-uncited case. A future change that re-drops the field fails it.

```
test session_chat_ai::tests::a_truncated_and_wholly_uncited_answer_says_why_it_was_withheld ... ok
test session_chat_ai::tests::a_truncated_completion_is_reported_as_length_not_as_a_grounding_failure ... ok
test session_chat_ai::tests::dropping_the_stop_reason_changes_the_users_answer ... ok
```

### KNOWN GAP left in place, flagged not fixed (P2)

`complete_chat_raw_with_op` (`session_chat_ai.rs:589`) feeds the **cross-meeting** ask,
whose guard is `cross_meeting_chat::guard_cross_meeting_reply` and takes no stop reason.
A truncated library-wide answer is still presented as complete. The drop is now an
explicit `.map(|completion| completion.content)` with a comment naming the gap, rather
than being hidden inside a `String` return type. Fixing it means threading the reason
into a second, differently-shaped guard — a separate change.

---

## ITEM C — producer-side ring cap (P2) — **ASSESSED, DELIBERATELY NOT IMPLEMENTED**

`apps/desktop/src-tauri/src/audio/buffer.rs` (153 lines).

### Confirmed

`AudioRingBuffer::push` (`buffer.rs:49-54`) is `self.samples.lock().unwrap().extend_from_slice(samples)` — **unbounded**. Every bound in the system is consumer-side (`should_shed_uplink`, `skip_to_live`, the mid-drain `ceiling_samples` break at `soniox.rs:650`), so all of them require the send loop to be *running*. A wedged or starved loop grows the ring at the producer's rate with nothing to stop it.

The 5.8 MB/min figure is exact, re-derived independently: the mixer pushes mono `i16` at `MIXED_RATE = 48_000` (`audio/mixer.rs:54`, pushes at `:471` and `:487`) = 96 KB/s = **5.76 MB per wedged minute**. Resampling to 16 kHz happens at *drain* (`pcm16le_bytes(&samples, native_rate)`), not at push, so the ring holds 48 kHz throughout. `Vec` growth doubling means resident allocation can be up to ~2x the live figure.

### Why I did not implement it

A naive cap in `push` is small, and that is exactly the trap. It would introduce **silent** audio loss into a codebase whose standing rule is that dropping audio is a product decision and must be typed and observable — `report_shed` (`soniox.rs:759`) exists solely to make consumer-side shedding produce `dropped_audio_ms` plus a `soniox_uplink_ring_overflow` degradation signal. `push` has no access to the `LiveTranscriptBuffer`, so a cap written there cannot type its loss. A silent producer-side drop would be **worse than the unbounded growth it fixes**: growth is visible in RSS and bounded by meeting length, whereas silent loss is a hole in the transcript that no field records.

The correct shape is ~40 lines, not ~15, and spans three files:
1. an `overflow_dropped_samples: AtomicUsize` on the ring, incremented when `push` trims;
2. `soniox.rs` / `relay.rs` draining that counter each iteration and feeding it through the existing `report_shed`, so the loss lands in `dropped_audio_ms` and carries a typed signal;
3. a cap value, which is a **product decision** — it trades a memory ceiling against transcript completeness on exactly the pathological sessions users care most about.

It also lands in the shared primitive used by all four backends. That is not "small and low-risk", and the mandate said to write it up if it is not.

### Severity is now lower than the record implies

The hang half is fixed (LUM-0157, proven by native replay). Steady-state ring peak is 0.10 s, converging to one frame. And the Item-B replay run this session shows the loop keeps iterating under head-of-line starvation rather than stopping — so unbounded growth needs a *wedge*, which LUM-0157 now bounds. **P2 is right; it is not a P1.**

### A positive feedback loop worth a ticket — INDEPENDENTLY CONFIRMED, now LUM-0165

**Update:** while I was writing this up, a parallel workstream filed **LUM-0165** ("The audio ring drain is O(ring length) and amplifies the starvation it suffers from") for the same defect, reached independently. Two derivations, same conclusion. It also bit me empirically: a 300 s ring preload made the Item-B socket replay unrunnable in a debug build, which is what sent me looking.

`try_drain_chunk` (`buffer.rs:66-78`) is `buf.drain(..chunk_samples).collect()` on a `Vec`. `Vec::drain` **memmoves the entire remaining tail on drop**, so each drain is O(ring length), not O(chunk).

At the owner's measured 149.92 s peak backlog that is 7.2 M samples = 14.4 MB memmoved *per 100 ms frame*, and the send loop drains up to `MAX_FRAMES_PER_WAKE` = 10 frames per wake — ~144 MB of memmove per wake, on the **single thread** the uplink shares with the receive loop. A deep ring therefore makes draining dramatically more expensive, which starves the runtime further, which deepens the ring. That is a plausible amplifier for the ~1/5-realtime signature and it is cheap to remove (`VecDeque`, or a head cursor with periodic compaction) with no product decision attached.

**This is a lead, not a claim** — it is arithmetic on the data structure, not a measurement of the owner's session. Unlike the cap it involves no loss policy, so it is the better first move on this file.

---

## ITEM B — the ~1/5-realtime uplink tap (P0) — **INSTRUMENTED + ONE CAUSE REPRODUCED BY NATIVE REPLAY**

### B1. Do the five chain fields persist today? — checked, not inherited. YES.

All in `TranscriptStreamEvidence` (`live_transcript_buffer.rs:42-111`), serialized into
`transcript_document.content` (gzip JSON, `db/transcript_document.rs:259`, written at `:614`,
read back at `:994-1025`). All production-reachable:

| field | decl | written | production call site |
|---|---|---|---|
| `sent_audio_ms` (**tap** clock) | `:44` | `:655` in `stream_evidence_snapshot` | tap attached `audio/mod.rs:296` |
| `uplink_backlog_peak_ms` | `:56-62` | `:416-418` | `soniox.rs:634`, `:686`, `relay.rs:469` |
| `uplink_send_blocked_ms` | `:68-72` | `:431-433` | `soniox.rs:681`, `relay.rs:522` |
| `uplink_wire_audio_ms` (**wire** clock) | `:73-84` | `:448-450` | `soniox.rs:682-685` **only** |
| `uplink_wire_bytes` | `:85-87` | `:451-453` | `soniox.rs:682-685` **only** |

**But two holes the record did not name:**
- `relay.rs` never called `record_uplink_wire`, so the wire clock was **blank for every
  managed session** — the path most users are on. **Fixed** (`relay.rs`, +`record_uplink_backlog_ms`).
- `drain_then_finalize` (`soniox.rs:~898-919`) does no metering, so the stop-time flush is
  invisible to the wire clock. **Flagged, not fixed** — it understates delivered audio by
  the stop-flush volume, which does not affect the discrimination below.

### B2. Is `audio_ms_sent` a dead counter? — **NO. The record is STALE; do not repeat it.**

The record says *"`live_common.rs:269` `audio_ms_sent` is an abandoned socket-write byte
counter with zero callers"*. It has production callers: `soniox.rs:683` (persist) and
`soniox.rs:712` (stall log). `bytes_written()` has one: `soniox.rs:684`. The counter sits
at the correct accounting point — `record_flush` (`live_common.rs:236`) is called only
after `Sink::flush` returned Ok, six lines after the real socket write at `soniox.rs:673`.
**The instrument the mandate asked me to build already existed and was wired.**

So the tap-vs-wire pair already separates "not read from the ring" from "read but not
transmitted". **That is not the surviving question.** Both surviving candidates — socket
backpressure and runtime head-of-line blocking — produce *identical* tap/wire evidence:
audio read from the ring, wire clock flat. The pair cannot separate them, and neither can
anything else that was persisted.

### B3. What was actually missing — and is now persisted

The one thing that discriminates them already existed at `soniox.rs:698-714`: the
`SOCKET (…)` / `RUNTIME (…head-of-line blocking from the shared current-thread runtime,
not backpressure)` verdict from `IterationGap::blocked` vs `starved()`. It was **log-only**,
gated at a 2 s per-iteration threshold behind a 5 s rate limiter, into a 7-file rotating
log. It could never settle anything after the fact — and a gated sample is exactly how
this project's retracted "median 5.0 s, n=6" was produced.

**Now persisted** as four new fields on `TranscriptStreamEvidence`:
`uplink_stall_blocked_ms`, `uplink_stall_starved_ms`, `uplink_stall_peak_ms`,
`uplink_stall_iterations`, written by `LiveTranscriptBuffer::record_uplink_iteration` from
`soniox.rs` on **every** iteration that had a full frame waiting — ungated, so the ratio is
not threshold-biased. Excluded only when the ring was empty, because an idle wait is
neither blocked nor starved and would otherwise bury the signal under the session's idle time.
`n` is published beside the ratio for the same reason `final_arrival_samples` is.

**The next bad meeting is now self-diagnosing from the DB alone**, with no log file:
`stall_blocked_ms` >> `stall_starved_ms` ⇒ SOCKET; `stall_starved_ms` >> `stall_blocked_ms` ⇒ RUNTIME.

### B4. Native replay — the discriminator proven on BOTH causes

`the_persisted_split_tells_runtime_starvation_from_socket_backpressure`
(`soniox.rs`, `mod uplink_replay`). Real `send_audio_loop`, real loopback TCP vendor on its
own thread and runtime, real `stream_with_reconnect`, and — the essential difference —
`#[tokio::test(flavor = "current_thread")]`. **Every pre-existing uplink harness in this
file uses `multi_thread`, which is precisely why none of them could ever reproduce
head-of-line blocking: with a spare worker the send loop always gets a thread.**
Production has one (`soniox.rs:158-164`; `receive_loop` spawned onto the same runtime at
`:416`; `flush_segment` at `:1299` is a **non-async fn**, so it holds the only thread for
the whole of `push_final_segment_with_lexical_evidence`).

```
[hol] RUNTIME arm: blocked     0ms starved 8177ms wire  6.60s wall 12.63s drain 0.52x
[hol] SOCKET  arm: blocked 33395ms starved  452ms wire 27.00s wall 48.88s drain 0.55x
test transcription::soniox::uplink_replay::the_persisted_split_tells_runtime_starvation_from_socket_backpressure ... ok
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 928 filtered out; finished in 65.40s
```

RUNTIME arm: vendor reads as fast as it can, so the socket is ruled out **by construction**;
a synchronous hog shares the thread. Attributed 8177 ms starved / **0 ms blocked**.
SOCKET arm: no hog, 0.5x peer, preloaded ring. Attributed 33395 ms blocked / 452 ms starved.
**74x separation one way, infinite the other.** No overlap.

### What this establishes, and what it does NOT

**Established:** (a) runtime head-of-line blocking on the shared current-thread runtime is
**sufficient** to produce a sub-realtime tap (0.52x) with the socket entirely willing —
this is no longer a hypothesis, it is a reproduced failure mode on the real code path;
(b) the persisted pair separates the two causes unambiguously on real code.

**NOT established:** which cause occurred in the owner's 2026-07-28 meeting. Nothing short
of a recurrence with these fields present can settle that, and the fields did not exist
then. **Do not record this as "root cause found."** The honest statement is:
*one candidate is now a reproduced sufficient cause, and the next occurrence is
self-diagnosing.*

### New quantitative finding, measured this session

**Head-of-line blocking only produces a sub-realtime tap when the blocking hold exceeds
`MAX_FRAMES_PER_WAKE × frame_ms` = 1 s.** The first run used an 800 ms hog at 80% duty: it
recorded `starved 6011ms` — correctly attributed — but the tap stayed at **0.90x realtime**,
because the send loop drains up to a full second of audio per wake and absorbed it. At a
4 s hold the tap collapsed to 0.52x. So `MAX_FRAMES_PER_WAKE` is doing real protective work
against short synchronous commits, and the failure needs a **multi-second** synchronous
hold to appear. A speaker-embedding commit on a slow machine is exactly that shape.
This is a testable prediction the old evidence could not make.

---

## GATES — quoted verbatim

```
cargo test (apps/desktop/src-tauri):
test result: ok. 916 passed; 0 failed; 13 ignored; 0 measured; 0 filtered out; finished in 66.47s
```
Baseline was `900 passed; 0 failed; 13 ignored`. **Beaten by 16 passed; ignored held at 13** —
every harness I added runs in the default suite, none is `#[ignore]`d. (Some of the +16 are
the concurrent W12/W13 workstreams' tests; mine are 5 db-permission, 4 api-client, 2
truncation and 1 two-arm uplink replay = 12.)

```
pnpm test:
 Test Files  209 passed | 1 skipped (210)
      Tests  1721 passed | 1 skipped (1722)
```
Baseline 1716 passed / 1 skipped / 0 failed across 208 files. I added no JS/TS tests; the
delta is the concurrent workstreams'. The `Assistant request failed Error: connection
refused` line in that output is a negative-path test's own expected output, not a failure.

```
pnpm typecheck:
 Tasks:    14 successful, 14 total
```

```
cargo fmt --check → clean (no `Diff in` lines).
biome check → 2 warnings + 1 format error, ALL in files I did not touch
  (RecapTemplatePicker.tsx suppressions, __fixtures__/ownerMeetingSpeakerShape.json).
  I changed zero JS/TS files, so biome is clean on my changes.
```

```
node scripts/check-ticket-status.mjs:
101 known violations baselined — run with --report to list.
OK — 164 tickets checked, no new unbacked status claims.
```

### Dead-code warnings — the corrected FOUR, not five

Checked with the corrected pattern `grep -E "is never (used|read|constructed)"`, because the
older `never used|never read` pattern silently drops rustc's `is never constructed` wording
for an unconstructed enum variant:

```
warning: function `build_system_prompt` is never used
warning: function `complete_chat_raw` is never used
warning: method `flush_live_transcript_buffer` is never used
warning: variant `Session` is never constructed
```

Exactly the four sanctioned pre-existing ones. **A fifth did appear mid-work and was real:**
rewiring the managed path to `guard_assistant_reply_with_stop` orphaned
`guard_assistant_reply`, and rustc said so immediately. Resolved by gating it `#[cfg(test)]`
rather than by suppressing it — which also makes the fix structural. That is the warning
class doing exactly the job this project relies on it for.

(A `test_write_unscrubbed_transcript_document` warning appeared transiently from the
concurrent W13 workstream's in-flight edit to `db/transcript_document.rs:1179`; it was gone
by the end and was never mine.)

## Owner's data — verified untouched

```
/Users/numanibnmazid/.lumen/lumen.db      mtime=Jul 28 22:33:07 size=66162688 mode=644   (identical to baseline)
/Users/numanibnmazid/.lumen/lumen.db-wal  mtime=Jul 28 22:33:27 size=1149512  mode=644   (identical)
/Users/numanibnmazid/.lumen/lumen.db-shm  mtime=Jul 29 04:44:52 size=32768    mode=644   (identical)
/Users/numanibnmazid/.lumen/dev.key                                           mode=600   (unchanged)
~/.lumen/backups/local-20260520T180145Z/  lumen.db 19161088 / lumen.db-wal 8182352, both still 0644
                                          — deliberately NOT chmod'ed; owner-gated.
```

`find ~/.lumen -type f -newermt '2026-07-29 08:00'` → **zero files**. No file under
`~/.lumen` was created, modified, deleted or chmod'ed during this workstream.

**One honest caveat.** Two *directory* mtimes did move — `~/.lumen/recordings` and
`~/.lumen/tmp` — meaning something created and removed an entry in each while I was
running `cargo test`. No file inside either is newer than 04:50. This is **LUM-0162**
("cargo test runs against the owner's real lumen data root"), which another workstream
filed this session; it is not caused by any code I wrote, but my test runs triggered it and
the next person should know it is reproducible.

Git: HEAD still `28e5da4`, 3 stashes intact, nothing staged, nothing committed. No git
state-changing command was run. No vendor credential was printed, logged or written.

## Files changed by this workstream

```
apps/desktop/src-tauri/src/db/mod.rs
apps/desktop/src-tauri/src/cloud/api_client.rs
apps/desktop/src-tauri/src/session_chat_ai.rs
apps/desktop/src-tauri/src/live_transcript_buffer.rs     (uplink telemetry only — NOT attribution)
apps/desktop/src-tauri/src/transcription/soniox.rs
apps/desktop/src-tauri/src/transcription/relay.rs
docs/project/tickets/desktop-quality/LUM-0166-*.md       (new)
docs/project/status-board.md                             (one row inserted)
docs/project/handoffs/session6/W14-mandate-sweep.md      (this file)
```

Ticket id: **LUM-0166**. LUM-0159–0165 were all taken by parallel workstreams while I
worked; I renumbered twice (0159 → 0165 → 0166) and the code comments were renumbered with
it. **Next free at the time of writing: LUM-0167.**

## Corrections to the record — do not re-inherit these

1. **"`audio_ms_sent` is an abandoned socket-write byte counter with zero callers."**
   FALSE. It has production callers at `soniox.rs:683` and `:712`; `bytes_written()` at
   `:684`. The wire clock was already wired and persisted for Soniox-direct. What was
   missing was the blocked/starved split, and the relay path's wire clock entirely.
2. **"`CHAT_MAX_TOKENS` is still 1_024 server-side (`app.ts:182`)."** STALE. It is 2_048 at
   `app.ts:192` in the working tree, matching the desktop constant. HEAD still has 1_024,
   so this was fixed uncommitted in an earlier session and the record was never updated.
3. **"Item 7's `restrict_local_db_permissions` is wired but `lumen.db` is still 0644 pending
   a rebuilt-binary launch."** True, and more so than stated: neither that function nor
   `restrict_file_permissions` exists at HEAD at all. It also did not cover
   `~/.lumen/backups/**`, and had zero tests.

---

## W13 — `transcript_document` egress audit + LUM-0159 (security-privacy-auditor, session 6)

Full detail: `docs/project/handoffs/session6/W13-transcript-document-egress.md`.
Adversarial review: `docs/project/handoffs/session6/W13-REFUTE.md`. Ticket: **LUM-0159**
(In Progress — nothing committed this session).

**VERIFIED on the owner's DB (read-only copy; live `~/.lumen/lumen.db` never opened; baseline
`Jul 28 22:33:07 2026` / `66162688` re-checked at end, unchanged):**
- `transcript_document.content` is **plaintext gzip** — 239 rows, all `1F8B08`, all decompress
  with no key material. Audio on the same machine is AES-256-GCM. The asymmetry is real.
- Contents: **1,435,435 chars** of verbatim transcript over 95,187 segments; **183 speaker
  `name` entries → 23 distinct third-party natural persons**; **7 Speechmatics speaker
  identifiers**; `embedding_b64` **0 times** (Lumen's own embedding is hard-wired `None` —
  NEGATIVE result, not a hole).
- The 7 identifiers are **biometric templates (GDPR Art. 4(14)/Art. 9)**, not opaque handles —
  established from Speechmatics' **on-prem container** docs (mounted secrets "generate and
  validate speaker identifiers"; a self-contained container cannot dereference a central row).
  The project already classifies the byte-identical value in `voice_profile_identifier` the
  same way at `db/mod.rs:4038-4042` and **fails closed on it** — while the same bytes left
  through the document.
- **No consent check of any kind** in the `transcript_document` push block
  (`sync/push_tick.rs:1656-1745`); `sync/turso.rs:1206+` binds the blob verbatim.
- **Erasure never reached the snapshot:** 6 of 7 templates exist ONLY in the frozen gzip, having
  already been cleared from the live `speaker` column (Art. 17).
- **Transmit receipt (this is NOT the voiceprint retraction):** `sync_pull_cursor.pulled_through`
  advances only when the remote returns rows and is set to the **remote** row's `updated_at`.
  For the principal owning 204 of 239 documents it equals the exact millisecond of a **local**
  1,056,305-byte document for a meeting recorded on this machine. **A ~1.0 MB unencrypted
  transcript document was on Turso on 2026-07-28.**

**WITHDRAWN by me after adversarial review — do not reuse these arguments:**
`cloud_sync_last_success_unix_ms` (stamped for "any rows or none"); `row_version` in the teens
(bumped by a purely local path); `user_id` non-NULL (stamped at local write); `sync_state` = 0 ⇒
"everything was pushed" (four paths delete those rows with no push); "non-empty URL is the
entire opt-in" (needs a bearer + `cloud_sync_remote_actor_ready`); and the "1,100 bytes differ
98.91% ⇒ embedding vector" numerology (entropy 7.79–7.85 b/B — it is ciphertext; proves nothing).
Conclusions all survived on better evidence; the reasoning did not.

**MY OWN P0 DEFECT, caught by the verifier and fixed:** the first version of the remediation
wrote prints from the blob back into the live `speaker` row when its column was `'[]'`. But
`'[]'` is `DEFAULT` *and* the post-erasure state of `take_…`, speaker-merge, and the
voice-library wipe. It would have **resurrected 6 of 7 Art. 9 templates on every app launch**.
Removed; the scrub now only destroys. Regression test proven **red before green**.

**Fix (LUM-0159):** strip at the single serialisation choke point
(`transcript_document::upsert_transcript_document_row`); preserve the local never-synced column
across the relational rebuild; destroy-only scrub at every DB open that bumps `row_version` and
re-enqueues so the **server copy is overwritten**.
`cargo test --bin lumen` → **916 passed; 0 failed; 13 ignored** (baseline 900).
`pnpm typecheck` → 14/14. Zero TS files touched. Dead-code warning set **exactly** the four
pre-existing (use `grep -E "is never (used|read|constructed)"` — the old grep misses
`is never constructed`).

**STILL FALSE AND SHIPPED — needs its own ticket, NOT fixed by LUM-0159:**
- `docs/legal/sub-processors.md:22-24` — "Meeting transcripts and audio stay on the user's
  device by default … we do not persist audio or transcripts in the cloud control plane."
- `docs/legal/sub-processors.md:16` — Turso holds "…**not** transcripts or audio."
- `docs/legal/data-retention-and-dsar.md:7-11` — same claim.
- **Third-party names + 1.43 M chars of transcript still sync unencrypted** for 23 identifiable
  non-users. This is the cross-device feature working as designed and needs a product decision
  plus a lawful-basis story.
- Honest counter-example worth copying: `CloudSyncSettingsPanel.tsx:216-218` states it correctly.

**Owner-gated, reported only:** remote Turso inspection; Speechmatics written confirmation of
identifier semantics; any DPA/contract move; `SignInPage.tsx:34` "Never trained on your data".
