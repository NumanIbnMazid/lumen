# LUM-0090 — Soniox live transcription latency spikes to 8-9s (target: realtime)

**Status:** Todo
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
