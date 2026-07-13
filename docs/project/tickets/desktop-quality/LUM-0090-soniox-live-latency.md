# LUM-0090 — Soniox live transcription latency spikes to 8-9s (target: realtime)

**Status:** In Review
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-12
**Related:** LUM-0062 (Soniox audio relay), LUM-0063 (tap↔vendor clock alignment), LUM-0088 (live
harness — REQUIRED to reproduce/measure), `transcription/relay.rs`, `transcription/soniox.rs`,
`relay/live-relay.ts` (api)

## Symptom (owner report, 2026-07-12, live)

Live transcription under Soniox sometimes gets slow — occasionally an **8-9 second** lag between
speech and caption. Target is realtime (Speechmatics was accepted at a ~1s floor). 8-9s is unusable
for a live meeting.

## Why this is hard to root-cause without live

Soniox is the **server-proxied relay** vendor (LUM-0062): desktop PCM → Lumen API relay
(`relay/live-relay.ts`, holds the Soniox key) → Soniox → normalized frames back. So the latency
budget spans desktop capture → WS uplink to the relay → relay → Soniox → relay → WS downlink → render.
Any hop can stall. Candidate causes to instrument (needs the LUM-0088 live harness + timing logs):
1. **Uplink buffering** — `liveTranscriptUplinkMaxSeconds` (the "Max uplink buffer" setting) batches
   PCM; if set high or backpressured, frames wait. Check the effective value + backlog on the relay.
2. **Relay round-trip / reconnect** — a dropped/retrying WS to Soniox, or head-of-line blocking on the
   relay socket, would produce multi-second stalls that come and go ("sometimes").
3. **Soniox finalization cadence** — partials vs finals timing; if the client only renders finals and
   Soniox holds them, perceived lag spikes.

## Fix direction (once measured via LUM-0088)

Add per-hop latency instrumentation (capture→uplink→relay-in→vendor→relay-out→render timestamps) to
find the dominant hop, then attack it: cap/lower uplink buffering for the relay path, render partials
promptly, and add relay WS keepalive/fast-reconnect. Compare against Speechmatics' ~1s floor as the
bar.


## Progress 2026-07-14 — flush Soniox finalized-token runs before endpoint

Owner log analysis showed the desktop audio tap advancing at ~1.0× realtime while vendor-final `endMs` advanced at only ~0.25–0.38× during sustained speech, then plateaued ~42s behind. That rules out desktop capture/uplink/mixer/embedding backlog for this run (there were no embedding queue skip/full logs) and points at finalization/segmentation behavior downstream of upload.

Code trace found a concrete finalization-delay source in both Soniox paths:

- Direct desktop Soniox (`apps/desktop/src-tauri/src/transcription/soniox.rs`) accumulated `is_final` tokens and emitted a transcript row only on Soniox `<end>`, speaker switch, stream finish, or socket close. During long continuous speech, already-final text could sit in memory for the whole utterance, so live captions and acoustic speaker jobs were delayed.
- Managed Soniox relay (`apps/api/src/relay/live-relay.ts`) used the same accumulate-until-endpoint behavior server-side before sending normalized `{t:"final"}` frames to the desktop.

Fix shipped in this slice: flush already-final Soniox runs once they reach 1.2s (`MAX_FINAL_RUN_MS_BEFORE_FLUSH`), matching the acoustic embedder's minimum useful turn length. Endpoint/finish still flushes the tail. This keeps text finals and speaker-embedding jobs flowing during continuous speech instead of waiting for VAD endpoint detection.

Verification:

- `cargo test transcription::soniox::tests -- --nocapture`
- `pnpm --filter @lumen/api test -- live-relay`
- `pnpm --filter @lumen/api typecheck`
- `pnpm --filter @lumen/api test`
- `pnpm --filter @lumen/api lint`
- `cargo check`

Remaining: owner live verification across managed Soniox relay and vendor-switch dashboard path. If lag persists, next step is per-hop timing instrumentation (desktop send time, relay receive/send, vendor receive/final, relay outbound, desktop commit) rather than more acoustic-engine tuning.

## ⚠️ Inference EXONERATED (RTF benchmark, iter 1 loopdriver) — re-open on the vendor/uplink path

The iter-30 "embedding worker backlog" conclusion below was **wrong**, and a benchmark caught it before
it became a false fix. `der_eval::real_audio_inference_throughput` measures the per-turn ONNX cost
(segmentation + embedding) on real audio:
- **CPU: 183ms for 11s of audio → RTF 0.02× (50× faster than real time).** CoreML: 254ms (slightly
  *slower* — EP overhead). So the on-device engine keeps up with a huge margin; inference is **not** the
  bottleneck, and CoreML is **not** the latency fix (see LUM-0093).

⇒ Since the worker isn't inference-bound, the growing caption lag (tap − vendor-final-end) is the
**vendor finalization / uplink / receive path**: finals arrive with an `end_ms` that lags the tap and
grows. The iter-30 embedding skip-to-live is harmless (no-op when the queue is empty, which it is) but
does not address this. **Next step:** instrument the final *arrival* latency directly — when
`push_final_segment` fires, compare wall-clock-now to the final's audio `end_ms` (independent of the
worker) — to localize the hop (uplink buffering `liveTranscriptUplinkMaxSeconds`, WS backpressure, or
vendor finalization cadence). Do NOT ship another fix until that pins the hop.

## ~~Root cause found from live telemetry (owner run, iter 30) — embedding worker backlog~~ (SUPERSEDED)

The caption-lag instrument caught it. Owner's live log:
```
caption lag 11.6s (tap 27960ms vs vendor final 16320ms)
caption lag 12.4s (tap 31400ms vs vendor final 18960ms)
caption lag 15.6s (tap 47000ms vs vendor final 31440ms)
```
Two facts kill the earlier hypotheses:
1. **The tap advances at ~1.0× real time** (27960→47000ms over 19s wall) → the **mixer is NOT the
   bottleneck** (the iter-29 mixer-backlog hypothesis was wrong — instrumentation saved a blind fix).
2. **The lag GROWS monotonically** (11.6→15.6s) → a backlog processing *slower than real time*, and it
   is **vendor-common** (Speechmatics + Soniox) → the one vendor-independent heavy component: the
   **on-device ONNX embedding worker** (pyannote segmentation + ResNet34, on CPU). The bounded job queue
   (`JOB_QUEUE_CAP = 64`, `try_send` drops *new* turns when full) lets identity drift further behind live
   every turn. Note: the transcript *text* is emitted by the vendor receive loop and is NOT gated on this
   worker, so this is the **speaker-ID** lag; any residual text lag is a separate vendor/uplink question.

**Fix shipped: embedding skip-to-live.** The worker now drains any already-queued turns and keeps only
the NEWEST, so identity snaps back to live. Adaptive (no-op when the worker keeps up), safe (a skipped
turn only forgoes acoustic evidence for that span — text + WAV untouched, centroids keep converging),
and self-diagnosing: the new `skipped N stale turn(s)` log confirms the backlog, and the caption-lag
metric will drop. If after this the lag stays high with `skipped=0`, the residual is vendor/uplink-side.

## ⚠️ Diagnosis corrected (owner live test, 2026-07-12 iter 29) — NOT Soniox-specific

Owner ran a real live session on **both Speechmatics (direct WS) and Soniox (relay)** and saw the
**same 8-9s transcription delay + 3-4s speaker-naming lag on BOTH**. That rules out the relay as the
latency cause — the bottleneck is in the **vendor-common desktop path** (capture → mixer → ring →
uplink → render), not the Soniox hop. Retitle scope: this is general live-caption latency, not a
Soniox relay stall.

Code trace narrows it to the **mixer** (`audio/mixer.rs::mixer_loop`):
- The mixer is wall-clock driven and drains exactly **one 20 ms chunk of source audio per 20 ms tick**
  (`drain_one_chunk` → `drain_up_to(mic_buf, TICK_SAMPLES)`). So any backlog in the source buffers
  drains only at **1x real-time** and becomes a **persistent latency offset** shifting every downstream
  caption late — identically for every vendor.
- A backlog builds when the mixer thread stalls: the **startup ONNX model load** (embedder + pyannote
  segmentation — heavy CPU, visible in the owner's log at session start) and/or **sustained inference
  contention** on the same CPU. The wall-clock catch-up (`MAX_TICKS_PER_SPIN = 25`) only recovers if the
  CPU is free enough; under contention the mixer runs persistently behind.
- Consistent with every data point: common to both vendors; **no** "uplink ring capped"/"skip-to-live"
  warnings in the owner's log (ring is fed at real-time rate, just shifted late); ~5s first-final
  (engine start 16:51:08 → first embed 16:51:14) despite Speechmatics `max_delay` = 0.7s; long-standing
  ("as earlier"); correlates with the on-device inference.

**NOT blind-fixed** (Iron Law + owner "no compromise"): dropping mixer source backlog would gap the WAV
recording (the mixer feeds both the WAV writer and the uplink ring), a worse compromise. Confirm the
hop first, then fix precisely (candidates: keep the mixer thread off the inference-contended cores /
raise its priority; a recording-safe catch-up; move the first embed off the startup-stall window).

**Instrumentation shipped this iter (measurement-only, safe):**
- `mixer.rs` — rate-limited log of the **source-buffer backlog (s)** + a **catch-up SATURATED** flag
  (mixer behind real time). A backlog that stays high on the owner's next run confirms the mixer as the
  dominant hop.
- `embedding_worker.rs` — logs **caption lag (s)** per final (tap-vs-vendor) at WARN when >2s, so the
  end-to-end delay is visible in the console without opening the (currently buried, LUM-0092)
  diagnostics pill.

## Progress (autopilot, 2026-07-12 iteration 26)

First instrument shipped: an end-to-end **caption-lag gauge** — `AcousticDiagnostics.lastStreamLagMs`
/ `maxStreamLagMs` (tap stream position − latest vendor final end; `turn_audio.rs:stream_end_ms` +
`embedding_worker.rs:record_stream_lag`), surfaced as a live "N.Ns lag · peak N.Ns" pill in the
Acoustic-engine diagnostics. This measures the TOTAL render lag (the 8-9s the owner saw) but not yet
the per-hop split. Next: instrument capture→uplink→relay-in→vendor→relay-out timestamps to find the
dominant hop (shared root cause with LUM-0089 — see its clock-desync analysis).

## Acceptance
- [x] End-to-end caption lag instrumented + surfaced (tap-vs-vendor gauge). *(per-hop split still TODO)*
- [ ] Per-hop latency instrumented + logged on the Soniox relay live path.
- [ ] Reproduced + measured on the LUM-0088 harness; dominant stall hop identified.
- [ ] Steady-state Soniox live lag within ~1.5s of Speechmatics; no recurring multi-second spikes.
- [ ] Owner live verify.
