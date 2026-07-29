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
