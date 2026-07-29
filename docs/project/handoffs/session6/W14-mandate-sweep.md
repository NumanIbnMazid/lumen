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
