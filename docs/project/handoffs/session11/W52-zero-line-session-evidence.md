# W52 — zero-line session evidence + false capture cause

Status: IN PROGRESS. Written incrementally; assume the agent may be killed.
All editing/builds happen in the APFS clone at
`<scratchpad>/clone`. Nothing under the owner's `apps/desktop/src-tauri/src/`
is written until one batched copy-back, announced first.

## 1. The brief's evidence, re-verified line by line

| brief claim | verdict | corrected citation |
|---|---|---|
| `db/transcript_document.rs:535` returns `Ok(None)` | **CONFIRMED** | `if speakers.is_empty() && segments.is_empty() { return Ok(None); }` |
| early return at `db/mod.rs:6400-6403` | **CONFIRMED** (starts :6399) | `let Some(doc) = …transcript_json_from_live_buffer(…)? else { return Ok(()) };` |
| row DELETEd at `db/mod.rs:1024-1037` | **WRONG FILE** | The DELETE is `db/transcript_document.rs:1024-1037`, inside `sync_transcript_document_snapshot`. `db/mod.rs:1024-1037` is a file-permission unit test (`restrict_local_db_permissions`) and has nothing to do with transcripts. `db/mod.rs:5894` also deletes the row but only inside a full meeting purge. Mechanism is real; the citation was mis-filed. |
| `capture_failure.rs:11-15` says "the sidecar is not the right carrier" | **MISREADING — see §4** | Those lines say the *transcript document's* `completion_state`/`completion_barrier`/`degradation_signals` were never the right carrier **for a plan block**. The sidecar rationale is at `:20-24` and is partly an ownership artifact ("adding a column means a schema migration in `db/mod.rs`, which another agent owns this round"). |
| `capture-failures.json` records `no_speech_detected` for uplink stalls | **CONFIRMED**, and the mechanism is worse than stated — see §3 |

## 2. 🔴 THE TRAP THE BRIEF MISSED — there are THREE gates, and gate 3 eats the fix

A zero-line session passes three independent empty-checks, not one. A fix that
only changes gate 1 is a **no-op on the real stop path**:

1. `db/transcript_document.rs:535` — live buffer empty → `Ok(None)`.
2. `db/mod.rs:6399-6403` — `flush_live_transcript_buffer_with_source` consumes
   that `None` and returns `Ok(())` without writing.
3. `db/transcript_document.rs:284-293` — `build_json_from_db` returns `Ok(None)`
   when the **relational** tables are empty, and its caller
   `sync_transcript_document_snapshot` (`:1024-1037`) then
   **`DELETE`s the `transcript_document` row and its `sync_state` row.**

The stop path calls them back to back:

```
ipc/recording.rs:437   flush_live_transcript_buffer_with_source(...)   // gate 1+2
ipc/recording.rs:449   sync_transcript_document_snapshot(...)          // gate 3 — DELETEs
```

So writing an empty-but-evidenced document at gate 1 and stopping there would be
**deleted ~milliseconds later by gate 3**, on the real path, while every unit test
that called only `flush_*` stayed green. This is precisely the failure mode the
project has already been burned by (unit-green, regressed under native replay).
Any fix must close gates 1 and 3 together, and the test must drive the real
two-call stop sequence, not `flush_*` alone.

## 3. 🔴 ROOT CAUSE of the false `no_speech_detected` — evidence is computed, then discarded

`classify()` (`post_meeting/capture_failure.rs:98-144`) returns
`CODE_NO_SPEECH_DETECTED` when **and only when**:

* `error == NO_USABLE_LINES_ERR` exactly, **and**
* `live_block_reason_now` is `None`/blank.

Its entire input is an error string plus the plan preflight. **It is never given
any evidence about the audio path.** It therefore cannot distinguish:

* the microphone genuinely heard nothing,
* audio was captured but the uplink never delivered it,
* audio was captured and delivered but the vendor returned no finals.

It resolves that ambiguity by *asserting the first one*. That is the false cause:
the user is told their microphone heard nothing when the uplink stalled.

**The discriminating evidence already exists and is already computed.**
`TranscriptStreamEvidence` (`live_transcript_buffer.rs:42-148`) carries exactly the
fields that separate these cases:

* `sent_audio_ms` — tap clock (audio leaving the ring)
* `uplink_wire_audio_ms` / `uplink_wire_bytes` — wire clock (bytes the socket accepted)
* `uplink_stall_blocked_ms` vs `uplink_stall_starved_ms` — socket backpressure vs runtime starvation
* `completion_state`, `completion_barrier`, `degradation_signals`

It is snapshotted at `db/transcript_document.rs:614`
(`stream_evidence: Some(buffer.stream_evidence_snapshot())`) — which sits inside the
`Ok(Some(TranscriptJson{…}))` construction at `:604`, i.e. **after** the `Ok(None)`
early return at `:535`.

> **The evidence that would prove the cause is discarded precisely and only in the
> case where it is the sole remaining evidence.**

That is the root cause, and it is sharper than "zero-line sessions persist nothing".
A session with one line keeps its full uplink forensics; a session with zero lines —
the only kind the user complains about — keeps none.

## 4. Where the brief's design constraint is wrong

The brief says `capture_failure.rs:11-15` "explicitly says the sidecar is not the
right carrier for this evidence". Read literally, those lines say the opposite thing
about a different object: the *transcript document's* stream-coverage fields are not
the right carrier **for a plan block**. That reasoning is correct for plan blocks and
**does not generalise**. An uplink stall is not a plan block — it *is* a stream-coverage
fact, and stream coverage is exactly the right carrier for it.

Practical consequence: this is not "move everything out of the sidecar". The two
carriers are complementary and should stay that way:

* **sidecar** (`capture-failures.json`) — the *verdict*: a short, closed-vocabulary
  code the UI maps to copy. Survives without the DB, safe in a diagnostic bundle.
* **transcript document** — the *measurements* behind the verdict: timestamped stream
  coverage, which is meeting-scoped data that already has a schema and a sync path.

A verdict with no measurements behind it is how `no_speech_detected` became a lie in
the first place.

## 5. ⭐ THE NEGATIVE CONTROL — and it refutes the brief's own prescription

Ran three times against the new test
`db::streaming_insert_tests::the_real_stop_sequence_leaves_a_dead_session_its_evidence`,
which drives **both** stop calls in order (`flush_live_transcript_buffer_with_source`
then `sync_transcript_document_snapshot`), not `flush_*` alone.

| build | result |
|---|---|
| both gates fixed | `test result: ok. 922 passed; 0 failed; 15 ignored` |
| **gate 1 reverted** (`return Ok(None)`) | **FAILED** — `a zero-line session must still persist a document` |
| **gate 3 reverted** (DELETE restored), gate 1 still fixed | **FAILED** — same assertion |

The third row is the important one. **The fix the brief prescribed — change the
`Ok(None)` at `transcript_document.rs:535` — produces no user-visible improvement on
its own.** The DELETE at gate 3 erases the document milliseconds later on the real stop
path, while a unit test that exercised only `flush_*` would have gone green. That is
this project's documented failure mode (unit-green, regressed 3x under native replay)
reproduced deliberately, and it is why the test drives the two-call sequence.

## 6. What changed (4 files, all inside this round's ownership)

`apps/desktop/src-tauri/src/…`

1. **`db/transcript_document.rs`**
   * gate 1 → returns a zero-line document carrying `stream_evidence` instead of `Ok(None)`.
   * gate 3 → rewrites the row as a zero-line document instead of `DELETE`ing it. No
     row at all stays a no-op (nothing to preserve).
   * new `zero_line_document_with_evidence`, `zero_line_document`,
     `transcript_document_row_exists`.
2. **`db/mod.rs`** — the new two-call stop-sequence test; and
   `sync_transcript_document_snapshot_removes_orphan_document_row` renamed to
   `…_empties_orphan_document_row_but_keeps_its_evidence`, asserting the invariant the
   source comment actually states ("never a **non-empty blob** over an empty meeting")
   rather than row absence. **Checked before changing it:** no production consumer
   treats row-existence as "has a transcript" — `ipc/recovery.rs:183-204` keys off
   `meeting.segment_count`, and `post_meeting.rs:739/:775` sit after the non-empty
   `transcript_lines` check at `:724`.
3. **`post_meeting/capture_failure.rs`** — `CaptureEvidence` +
   `classify_with_evidence` + `record_post_meeting_error_with_db`; new codes
   `uplink_stalled`, `no_audio_captured`; the stale module doc corrected (§4).
4. **`ipc/pipeline.rs`** — both post-meeting error paths classify against the DB evidence.

`live_transcript_buffer.rs` was **read only** — no change needed; the evidence it
already collects was sufficient.

### The honesty change, stated plainly

`no_speech_detected` is no longer the default for a zero-line session. It must now be
**earned** by positive proof the vendor socket accepted audio
(`uplink_wire_audio_ms > 0` or `uplink_wire_bytes > 0`, written by `soniox.rs:682` and
`relay.rs:529`). Everything short of that resolves to `uplink_stalled`,
`no_audio_captured`, or — when the evidence does not separate the cases — `unknown`.
An absent field is never read as a zero.

## 7. Verification tier — stated honestly

**Tier achieved: native-replay-adjacent unit, NOT real user data.**

| claim | tier | evidence |
|---|---|---|
| the evidence survives the real two-call stop sequence | **unit driving the real persistence path** + negative control on each gate independently | table in §5 |
| a stalled uplink is never reported as silence | unit | `a_stalled_uplink_is_never_reported_as_silence` |
| absent evidence never manufactures a verdict | unit | `absent_stream_evidence_fields_never_manufacture_a_verdict` |
| full suite / fmt / dead-code | measured | `test result: ok. 922 passed; 0 failed; 15 ignored`; `cargo fmt --check` clean; dead-code set back to **exactly the 4 known pre-existing** |
| **the owner's five dead sessions would now be diagnosable** | **NOT VERIFIED** | see §8 |
| **the wire fields are populated on his actual failing route** | **NOT VERIFIED** | writers exist in `soniox.rs`/`relay.rs`; I did not replay his audio |

### What I could not measure, and why

* **This fix is prospective, not retrospective.** It cannot diagnose the five existing
  dead sessions — their evidence was already discarded. It guarantees the *next* one
  leaves a record. Nothing in this change recovers 05c73275/10b75402/42e7f1ae/548df061/17ed5fae.
* **42e7f1ae (SIGKILL, no stop path ran) is still not covered.** Both gates live on the
  stop path. A killed process writes nothing, and no change inside `db/**` can fix that —
  it needs a write at *start* of recording, not at stop. Named, not fixed.
* **548df061 (status `recording`, never stopped)** has the same gap.
* I did **not** run the real app, and I did not replay the owner's audio. The claim
  "this would have diagnosed his failure" is therefore **unproven**; what is proven is
  that the evidence now survives the stop path and that the classifier stops asserting
  a cause it cannot support.

## 8. Handoffs — changes needed in files I do not own

1. **`apps/desktop/src/lib/captureFailure.ts`** (frontend, not mine) — needs copy for
   `uplink_stalled` and `no_audio_captured`. **Verified graceful in the meantime:** the
   module treats its vocabulary as closed and routes unrecognised codes to the
   honest-unknown branch, so today they degrade to "we don't know" rather than to a
   wrong statement. But the current `no_speech_detected` copy — *"check that the right
   microphone and system audio were captured"* — is precisely the false advice this
   ticket exists to stop, and it should not be reused for the new codes.
2. **`ipc/recovery.rs:380`** (not mine) — one-line upgrade from
   `record_post_meeting_error(&mid, &e)` to
   `record_post_meeting_error_with_db(&db, &mid, &e)` so the retranscribe path also
   classifies from evidence. Without it that path yields `unknown` (honest, just less
   specific).
3. **Coverage for the SIGKILL/never-stopped signatures** needs an owner outside `db/**`:
   a durable "recording started" marker written at start.

## 9. Environment note — the shared clone was reset mid-session

Edits to `<scratchpad>/clone` were silently discarded twice despite success responses
(file mtimes reverted to `Jul 29 10:49:54`; a `cargo check` observed code that later
vanished). I moved to a private copy at `<scratchpad>/w52-work` and thereafter verified
every write by reading it back. **If another agent shares that `clone` directory, its
work is at risk too — worth telling the other workstreams.**

**Isolation held throughout.** `~/.lumen/lumen.db` still mode `0600`, size `66985984`,
mtime `Jul 29 18:45:43`; `~/.lumen/tmp` still 128 files; `find ~/.lumen -newermt` empty.
The owner's `apps/desktop/src-tauri/src/` was never written — verified by grep and by
mtimes unchanged from before this session. No git state-changing command was run. All
`cargo` runs used `CARGO_TARGET_DIR=<scratchpad>/w52-target`.
