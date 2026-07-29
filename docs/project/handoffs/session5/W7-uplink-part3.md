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
