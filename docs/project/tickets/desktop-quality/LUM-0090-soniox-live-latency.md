# LUM-0090 — Soniox live transcription latency spikes to 8-9s (target: realtime)

**Status:** In Progress
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-12
**Issue:** #129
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

## Progress 2026-07-14 — worker-independent arrival-lag gauge (per-hop split, step 1)

The prior slice added the ≥1.2s final-run flush but left the *diagnosis* incomplete: the only caption-lag gauge (`AcousticEngineStatus::record_stream_lag`) is computed **inside the embedding worker**, i.e. downstream of the bounded 64-job queue, the `extract_range_ms` window check, and the ≥1.2s embed floor — and it only samples on turns that are actually embedded. That conflates two very different failures: (a) upstream vendor/relay/uplink finalization lag, and (b) on-device embedding backlog. The owner's own log analysis (tap ~1.0×, vendor-final ~0.25–0.38×, ~42s plateau, **no** `skipped`/`job queue full` warnings) pointed at (a), but nothing measured (a) in isolation.

This slice adds that missing measurement — the first half of the per-hop instrumentation the fix direction calls for, and the piece that can be shipped without owner-gated live access:

- `speaker_engine/embedding_worker.rs` — new `AcousticEngineStatus::record_arrival_lag(stream_end_ms_at_commit, final_end_ms)` plus `last_arrival_lag_ms` / `max_arrival_lag_ms` diagnostics fields. Vendor finals carry a *stream-relative* `end_ms`, and the `TurnAudioTap` is fed exactly when audio drains to the STT uplink, so `tap.stream_end_ms() - final_end_ms` at commit is the exact pre-worker speech→commit deficit on the same clock. No wall-clock epoch estimate is needed; readings clamp ≥0.
- `live_transcript_buffer.rs` / `audio/mod.rs` — the live path now attaches the same `TurnAudioTap` to the transcript buffer that is already used by the embedding worker, and `push_final_segment` (the single **vendor-agnostic** commit seam: Speechmatics direct, Soniox direct, ElevenLabs, and the managed relay all land here) records arrival lag at commit and logs a `[live-final] arrival lag …` WARN at ≥2s. This fires for every vendor and **before** the embedding worker sees the turn, so it isolates hop (a). Test-only/non-live buffers leave the gauge unmeasured instead of guessing from wall clock.
- `components/AcousticEngineDiagnostics.tsx` — a new "N.Ns arrival · peak N.Ns" pill next to the existing "lag" pill. Reading the two together localizes the hop live: **arrival high + lag low ⇒ upstream vendor/relay/uplink**; **lag ≫ arrival ⇒ on-device embedding backlog**.

Why this and not more tuning: LUM-0091 established the acoustic levers are exhausted and DER is sound (12-spk B3-F1 0.969, purity 1.000); the remaining safe path is measurement. This gauge turns the owner's next live run into a decisive per-hop readout instead of another ambiguous "lag climbed to ~40s".

Verification:

- `cargo fmt -- --check`, `cargo check`
- `cargo test speaker_engine:: -- --nocapture` — 130 passed, 7 ignored (adds 3 arrival-lag tests: exact tap-minus-final-end, growing-deficit ~42s reconstruction, final-ahead-of-tap clamps to 0)
- `cargo test live_transcript_buffer::tests -- --nocapture` — 18 passed (adds a commit-seam wiring test proving the gauge records with a tap attached and **no** worker attached)
- `pnpm --filter @lumen/desktop typecheck`; biome clean on the touched component

Remaining (unchanged, still owner-gated): a real live session + dashboard vendor switch to read the arrival-vs-lag split; then, if arrival lag dominates, extend the split to explicit relay-side receive/vendor-final/relay-outbound timestamps (`relay/live-relay.ts`) to pin the exact upstream hop.

## Native labelled vendor A/B (2026-07-14)

The owner-gated path is now exercised end to end: dashboard route v16 Soniox → v17 Speechmatics,
real desktop Record/Stop controls, and the same public VoxConverse `cqfmj.wav` streamed at real-time
pace through `LUMEN_TEST_AUDIO_FILE`. Stored commit timestamps provide a reproducible approximation
of speech-end → committed-final delay on the recording clock:

- Soniox: 40 finalized rows; **0.77 s min / 4.15 s mean / 5.39 s max**.
- Speechmatics: 225 word-level finalized rows; **2.56 s min / 2.73 s mean / 4.17 s max**.
- A shorter Soniox `fuzfh` run: 10 rows; **0.77 s min / 2.91 s mean / 4.96 s max**.

This confirms that the current experience is not realtime for either vendor. Speechmatics improves
mean and peak on the long fixture, but its best first committed word is later and neither route meets
the ~1.5 s acceptance bar. The arrival gauge and the stored commit calculation agree that the
dominant remaining latency is upstream finalization/commit cadence, not local ONNX throughput.
Next: add relay-in/vendor-final/relay-out timestamps for Soniox and an equivalent direct receive
timestamp for Speechmatics, then render stable partials rather than waiting for committed finals.

## Owner regression: mid-session 60-second Soniox stall (2026-07-14 14:48–14:54)

The prior native A/B did not exercise a long enough uninterrupted relay session to expose the
release-blocking failure the owner captured. The persisted 320.223 s session
`d11259ad-2962-4f14-b494-7f8229475042` proves the failure independently of the UI:

- Finals through audio 164.040 s committed within 0.79–5.41 s of their audio end.
- The next final (audio 166.740–170.460 s) did not commit until session 233.336 s: **62.88 s late**.
- Delivery then resumed from the old vendor clock and remained **53.30–64.30 s behind** through the
  final persisted row at audio 263.160 s / session 319.230 s. The final ~57 s of the recording never
  reached a committed transcript row before stop.
- `arrival lag` and embedding-worker `caption lag` are identical throughout the failure. This
  exonerates local segmentation/embedding and proves the deficit exists at the relay final commit.
- Six visible speaker ids were persisted for the owner-observed session, so delayed/sparse acoustic
  evidence compounds the speaker-count defect tracked by LUM-0103.

The root-cause investigation is therefore reopened. The current relay discards Soniox's explicit
`final_audio_proc_ms` and `total_audio_proc_ms` progress fields, so it cannot distinguish vendor
processing stall from finalization stall or enforce a realtime recovery policy. The next slice must
first lock this exact healthy→stall→recovery shape in tests, retain the progress clocks across the
relay boundary, and use Soniox's documented manual-finalization control only when finalized audio
falls behind. A long (≥5 minute) real-time replay is required before this ticket can return to review.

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
- [x] Commit-side per-hop split instrumented + logged: worker-independent arrival-lag gauge at `push_final_segment` uses the tap stream clock (all vendors) to separate vendor/relay/uplink finalization lag from on-device embedding backlog; surfaced as the "arrival" pill + `[live-final]` WARN. *(explicit relay-internal receive/vendor/outbound timestamps still TODO — do them only if the owner run shows arrival lag dominates.)*
- [x] Reproduced + measured from the owner's persisted 320 s session; the stall is upstream of the
  desktop final-commit seam. Relay-in vs Soniox processing vs Soniox finalization still requires the
  vendor progress clocks.
- [x] Reproduced and compared through dashboard → desktop on identical labelled audio; vendor-level commit latency measured for Soniox and Speechmatics.
- [ ] Steady-state Soniox live lag within ~1.5s of Speechmatics; no recurring multi-second spikes.
- [ ] Owner live verify.

## Update 2026-07-17 — explicit upstream readiness and paced post-stop drain

The labelled 15-reader Soniox replay made the remaining cold boundary
deterministic: the desktop began sending PCM as soon as its relay WebSocket
opened, while the API was still configuring Soniox. The API's bounded
connecting queue therefore dropped 0.6–0.8 s before the upstream could accept
audio. Stop had a second bug: the desktop receive loop observed the stop signal
and exited before the relay could return Soniox's final tail tokens.

Implemented and verified in session `9a12ffcc-4f0d-40c7-9523-5126a2f01b84`
(routing policy v46):

- the relay now emits `{t:"ready"}` only after the Soniox meeting config is
  flushed;
- desktop retains a bounded four-second startup buffer, then drains 20 ms PCM
  frames at 1.2× rather than bursting a cold backlog;
- Stop drains captured ring audio before the zero-length close frame, and the
  receive loop remains live through the bounded vendor-final wait.

The run kept ingress queue at 0.0–0.1 s and reported **0.0 s dropped**;
60 transcript rows persisted through audio 120.18 s. The previous 0.8 s cold
loss is closed. One tiny tail fragment stayed locally unidentified and only
13/15 labelled speakers persisted, which belong to LUM-0103 rather than this
transport ticket. Stable finals remain 4.8–6.7 s behind because Soniox still
holds approximately 4.1 s of provisional context; no endpointing default was
changed.

The audio-clock local-context experiment described above was also completed
and rejected: it made initial partial labels earlier but increased unresolved
final fragments from 2 to 27 on the same fixture. The final-driven local
context scheduling remains the safer default until a new labelled hypothesis
passes both recall and fragment coverage.

Verification: `cargo test transcription::relay::tests`,
`pnpm --filter @lumen/api test -- live-relay`, and API typecheck all pass.

## Rejected experiment 2026-07-17 — local identity scheduler followed the audio clock

The labelled 15-reader Soniox desktop replay `af44db7f-608b-4e26-b8e8-f4404072bb62`
reproduced a steady **5.6–7.3 s** final-arrival deficit while the relay queue
remained bounded at **0.7–0.8 s** and vendor processing at **0.2–0.5 s**. The
remaining ~4.1 s is Soniox finality, not local inference. This exposed a second,
independent user-visible delay: local-first acoustic contexts were enqueued only
from `push_final_segment`, so both partial-speaker attribution and the local
timeline necessarily waited for the late vendor final.

The experiment had the STT-ring drain notify the local-context scheduler after
it advanced the shared `TurnAudioTap` clock. It enqueued cadence-bounded,
label-less rolling contexts directly from the audio clock while text finals
remained the sole persistence path. It was reverted after the same 15-reader
fixture increased unresolved final fragments from 2 to 27. The final-triggered
context schedule and priority tail drain remain the shipping behaviour.

This is deliberately separate from endpointing. Soniox's current diarization
documentation warns that endpoint detection and manual finalization reduce
diarization accuracy; no lower-latency endpoint profile will become the default
without a labelled A/B proving that it does not recreate speaker fragmentation.

## Historical baseline 2026-07-17 — bounded steady state, before the readiness fix

A fresh native debug replay through the managed Soniox route (`1987e6e3-…`,
the public labelled LibriSpeech-derived 15-reader fixture) kept the steady
transport bounded: queue reduced from 0.8 s to 0.2 s and vendor processing
stayed 0.2–0.4 s. It also retained exactly two local acoustic people for the
first two readers, with no provider ghosts.

It nevertheless measured a new explicit failure at the cold boundary:
`dropped 0.8s` from the relay before the upstream configuration completed.
Stable-final arrival was still 5.6–6.8 s (the same roughly 4.1 s Soniox
finality window plus bounded ingress). This is not an acoustic-engine issue.

Do **not** raise `MAX_CONNECTING_QUEUE_BYTES` blindly. The prior five-second
experiment already showed that draining a cold burst into the vendor socket can
reduce effective throughput and recreate the long-run stall. The next change
must introduce an explicit upstream-ready signal plus paced desktop catch-up,
and it must add a deterministic test that verifies no startup frame is dropped
without exceeding the existing realtime/backpressure cap.

## Owner YouTube replay regression (2026-07-14, policy v30)

The exact 135-second `lBVtvOpU80Q` excerpt reproduced the transport failure on
the rebuilt app. Relay ingress reached 153.3 s while only 54.1 s had reached
Soniox; the strict queue discarded 97.2 s. The desktop persisted 21 finals only
through audio 43.9 s with **58.68 s mean / 110.57 s max arrival**, so later
speakers could not possibly be identified. Speechmatics on the identical WAV
persisted 233 finals through 131.96 s at **3.19 s mean / 3.87 s max** and found
the four sequential voices.

This reopens the original fixed-cadence implementation, not the pacing target:
Soniox's primary documentation requires real-time or near-real-time streaming
and warns against large queued bursts. The pump therefore stays deadline-
anchored at 120 ms of audio per 100 ms rather than switching to a 2× wire mode.

### Deadline-pacing and TLS-jitter result

The first full replay after deadline pacing kept the relay queue at
0.02–0.10 s after startup and held sent/processed audio near live through
134.7 s. Dropped audio stayed fixed at 0.62 s of cold negotiation instead of
growing to 97.2 s; all 134.7 s reached persisted finals. Mean/max stable-final
arrival fell to **5.92/7.32 s**. The remaining ~4.1 s Soniox finality window is
vendor-side and still fails the 1.5 s stable-final target, but realtime partials
and complete transport no longer stall or fall minutes behind.

A later cold soak exposed the intermittent branch: Node's TLS
`WebSocket.bufferedAmount` could settle around **1.08 s**, just above Lumen's
1.00 s cutoff. The relay then refused every packet, saturated its application
queue, and silently discarded current audio. Instrumentation now logs the wire
clock; the bounded allowance is 30 s while packet ingress remains paced at
1.2×, and the sent clock advances only when the WebSocket callback completes.
The final exact-video soak (`1bf3af2c-3020-4af9-8c3b-92a833b4988a`) delivered
the full stream with queue **0–0.10 s**, wire **0 s**, and no post-startup drop
under dashboard polling. Stable finals remained **6.17/9.46 s mean/max**, so
the vendor-finality acceptance item remains open even though the runaway stall
is closed.

## Progress 2026-07-14 — labelled relay stall reproduced and transport backlog fixed

The exact debug bundle (single verified process, `LUMEN_TEST_AUDIO_FILE`) replayed public
VoxConverse `cqfmj.wav` through dashboard policy v20 with Soniox. Before the fix, the relay
tracked real time for ~55 s, then its sent-audio clock slowed, the 2 s queue saturated, and
arrival lag grew from 10.7 s to 21.1 s by 82.8 s while 13.8 s of audio was discarded. This
reproduces the owner's mid-session stop/old-transcript failure with vendor progress clocks.

Root cause: the Soniox pump sent only one 120 ms packet per 100 ms timer tick and reset its
schedule from wall time after every send. Event-loop delay accumulated, so effective throughput
fell below capture rate. The pump now drains bounded bursts whenever `WebSocket.bufferedAmount`
permits, retaining a strict socket cap and 2 s streaming queue. Drop warnings are aggregated
instead of logging every 20 ms frame. Cold negotiation gets a bounded 5 s queue so a normal
2–3 s handshake does not delete the beginning of a meeting.

Post-fix, the same labelled stream ran 129 s: relay queue stayed at 0.8–0.9 s (startup offset),
Soniox processing stayed ~0.2 s behind, and no additional audio was dropped or backlog accumulated.
Soniox's documented lower-latency endpoint profile (level 2, sensitivity 0.3, 1500 ms cap) is now
sent on relay and direct paths. Continuous-speech *stable finals* still trail by ~5.6–6.0 s because
Soniox keeps ~4.1 s provisional; live partials remain the realtime UI path. This is now a bounded
vendor finalization limitation, not the former growing 54–64 s transport failure.

Verification: API relay tests **7/7**, API typecheck and Biome pass; desktop `cargo check` and
`cargo fmt --check` pass; dashboard Soniox route and real desktop Record/Stop were used for the
labelled replay.

## Progress 2026-07-14 — cold-start burst saturation reproduced

A rebuilt native replay with dashboard polling active exposed a second transport failure mode.
Preserving five seconds during negotiation and draining it immediately could fill the WebSocket's
hidden buffer; effective upstream throughput then fell to ~0.35× realtime and the strict live queue
began dropping audio. This is distinct from the original reset-from-now timer drift.

The pump now uses deadline-anchored 1.2× pacing (120 ms audio per 100 ms), permits at most three
catch-up packets after an event-loop stall, retains explicit socket backpressure, and restores the
two-second cold cap. This preserves bounded recovery headroom without either accumulated timer drift
or an unrestricted handshake burst.

## Progress 2026-07-14 — revised cold-load native soak passed

The rebuilt exact macOS bundle replayed all 114.944 s of labelled `cqfmj.wav` through dashboard
policy v22 Soniox while dashboard/API polling remained active. Relay queue held at **0.4–0.5 s**,
Soniox processing at **~0.2 s**, and dropped audio stayed fixed at **0.4 s startup**; sent and total
audio clocks remained aligned through the end, with no recurrent queue growth or mid-session stall.
At recording 66 s the visible partial carried timestamp 1:03 (about **3 s** behind live), while stable
finals alternated between near-zero and **~4.1 s** vendor finality. The session persisted only two
recognised dominant speakers and no provider-namespace ghosts. The former 54–64 s runaway transport
lag is closed; Soniox's bounded stable-final window and owner microphone verification remain open.

## Progress 2026-07-14 — meeting endpointing A/B

Primary-source review found that Lumen was applying Soniox's documented
voice-agent endpoint preset to meeting transcription. Soniox states that early
endpoint finalization reduces diarization accuracy and recommends disabling it
when diarization quality matters. The managed relay and BYOK adapter now use a
meeting policy: live partials and speaker diarization stay enabled, while
endpoint detection is disabled.

The exact 114.944 s, expert-labelled 4-speaker `cqfmj.wav` replay measured the
tradeoff on the same desktop build and dashboard route:

- Baseline endpoint preset: 47 stored finals, 15 shorter than 800 ms, mean/max
  final arrival 3.13/6.10 s, 2/4 confirmed speakers. The live UI showed runs of
  one-word permanent rows (`Yes.`, `CBS.`, `Style.`) and adjacent
  `Identifying…` lines.
- Meeting policy: 51 stored finals, zero shorter than 800 ms, mean/max final
  arrival 6.18/7.03 s, 2/4 confirmed speakers. Sentence grouping became
  coherent and false short-row churn disappeared; live partial text remained
  current. Speaker recall did not improve.

Conclusion: endpointing caused visible fragmentation but not the brief-speaker
recall failure. Final latency remains red and needs progress-clock-driven
bounded/manual finalization, not aggressive voice-agent endpoints. API relay
9/9, Soniox Rust 4/4, API typecheck, and formatting checks pass. Research and release targets:
`docs/research/live-transcription-speaker-experience-2026-07-14.md`.

A fresh rebuilt-bundle Soniox replay then verified the UI fix against the same
fixture through dashboard policy v28: the previously disappearing committed row
remained append-only while its suffix streamed, and the endpoint-off meeting
policy retained coherent sentence rows. The run still confirmed only 2/4
ground-truth speakers, so speaker recall and stable-final latency remain open.
Routing was restored to Speechmatics at policy v29 after the paid check.

## Progress 2026-07-16 — controlled three-speaker vendor comparison

The debug desktop bundle replayed the local public LibriSpeech-derived fixture
`librispeech-3speaker-live-20260716.wav` at real-time pace with system capture disabled.
It contains six alternating turns by three known readers. Soniox completed with exactly
three local acoustic speakers and separate rows at every handoff. A relay fix now flushes
the committed portion when a Soniox response contains provisional words for another vendor
speaker, preventing the live UI from appending the new turn to the prior row and rewriting it later.

Speechmatics completed the same fixture with exactly three speakers. The previous major
defect (the whole tail of speaker 2 moving under speaker 3) is fixed by splitting mixed
provider messages into contiguous diarized word spans before persistence/render. A remaining
vendor-boundary issue labels one or two trailing words as the incoming speaker on uninterrupted
hand-offs; this remains open under LUM-0103 rather than being concealed by an unsafe text-only
heuristic. API relay tests 11/11, API typecheck, desktop formatting, mixed-span test, and mixer
echo tests pass.

## Progress 2026-07-16 — endpointing correction

The temporary low-latency Soniox endpoint preset was reverted. The existing labelled A/B showed
endpointing fragmented meeting turns and reduced diarization quality without materially reducing
the approximately four-second continuous-speech stable-final interval. Meeting routing now keeps
endpoint detection off; immediate partial captions carry the realtime experience and stable finals
retain full speaker context.

## Update 2026-07-19 — deterministic no-caption defect fixed

The current disabled endpoint policy sent `endpoint_sensitivity`,
`endpoint_latency_adjustment_level`, and `max_endpoint_delay_ms` anyway. Soniox
rejected the session after its first PCM packet with `invalid_request: Field
endpoint_sensitivity can only be set when enable_endpoint_detection is true.`
This exactly explains a recording clock continuing with no captions.

The relay now omits endpoint tuning unless endpointing is enabled. A five-second
managed relay probe verified both configurations: disabled endpointing returned
22 partials and one final; enabled endpointing returned first partial at 2.17 s
and first final at 6.31 s, with zero errors. The dashboard default is now the
provider-recommended enabled low-latency policy; the disabled setting remains a
valid, tested operator choice.

The native desktop replay `6db8dbd0-a90c-4d1a-a349-a8f380847e94` completed the
120 s / 15-reader fixture through Soniox with 15/15 persisted speakers, 32
final segments through 119.88 s, and zero unattributed final segments. The
deterministic no-caption path is closed. Long noisy/overlapping soak and owner
microphone verification remain open; this clean sequential result is not a
universal realtime guarantee.

## Update 2026-07-21 — Sentrana owner call isolates bounded Soniox finality

The 568.7 s `Sentrana 07/21` owner/client call provides a fresh long-session
observation. Relay ingress stayed around 0.0–0.1 s, vendor processing around
0.2–0.6 s, and no audio was dropped, while stable final arrival remained about
5 s behind the audio clock. Soniox's progress clocks consistently account for
approximately 4.1 s of that deficit as finality context. This rules out a local
ONNX backlog and a recurring transport-queue stall for this session and agrees
with the prior labelled replays: immediate partials are the realtime caption
path; stable finals remain deliberately slower to preserve meeting-quality
context. No endpointing policy was changed from this evidence because the prior
controlled A/B showed aggressive meeting endpoints fragment turns without
materially improving the continuous-speech finality window. LUM-0090 remains
open for the stable-final acceptance target and fresh owner live verification.

## Update 2026-07-22 — Same-call Speechmatics comparison

The same 568.7 s audio was exercised through the real Speechmatics live route,
not an offline transcript substitute. It delivered 957 final segments with a
median final latency of 894 ms, p95 of 1,116 ms, mean of 913 ms, and observed
range of 710–2,031 ms relative to the replay audio clock. This confirms that the
client/relay path can sustain sub-second median finality and provides a concrete
vendor comparison for the remaining Soniox finality work. Routing was restored
to the original Soniox policy after the controlled pass.

## Update 2026-07-22 — Lossless recovery warning throttled

A fresh current-build Soniox replay exposed an observability defect during the
normal 1.2× startup recovery drain: once retained lossless audio crossed the
configured ring threshold, the send loop emitted the same warning on every
20 ms frame. Audio remained lossless, but a long recovery could flood the log
and obscure the progress telemetry that explains the delay. The warning is now
rate-limited to one immediate message and at most one every five seconds while
the condition persists. Skip-to-live behavior, ring retention, pacing, and
audio delivery are unchanged; focused tests cover both recovery retention and
the warning interval.

## Update 2026-07-25 — 44.4-second relay backlog reproduced; managed route moved direct

The owner run reached `44.4s caption gap` and `44.4s upstream` with 104
embedded turns and 18 enrolled voices loaded. Equal caption/upstream values
localize the delay before the acoustic worker. Relay progress provided the
missing decomposition: desktop ingress was 234.18 s, WebSocket send callbacks
were 189.72 s, the application queue was pinned at 2 s, and 12.5 s had already
been discarded. The remaining deficit matched the 30 s hidden socket
allowance. The transcript ended about 32 s before the saved recording.

This also explains degraded speaker identity after a stall. Deleting audio
shortens Soniox's token clock but not the desktop capture clock, so subsequent
token timestamps select the wrong local acoustic windows.

Implemented:

- Soniox is now `temp-token`; `/session/token` mints a single-use,
  `transcribe_websocket`-scoped 60 s temporary key with a 3,600 s connection
  ceiling and returns a direct grant. The master key remains server-only.
- The desktop dispatches a direct Soniox grant to the native streamer and
  applies the signed endpoint policy.
- The relay remains as fallback. Hidden WebSocket audio is capped at 3 s, its
  observable application queue retains 60 s (1.92 MB) so this incident cannot
  delete the capture, and sent progress advances when the transport accepts
  audio rather than in a delayed completion callback.
- A sustained 2–3× catch-up experiment was rejected because Soniox documents
  realtime/near-realtime pacing and warns that large queued bursts may close a
  session.
- The UI label now distinguishes `caption gap` and pre-engine `upstream` from
  acoustic ID status.

Focused API provisioning, relay, vendor-seed, desktop Soniox config tests,
typechecks, and `cargo check` pass. Owner live verification is still required;
the route change is not accepted until a fresh session proves the grant is
`direct/soniox`, no monotonic backlog forms, and the final tail is complete.
Full evidence and sources:
`docs/project/audits/2026-07-25-speaker-identification-live-transcription-labelled-audit.md`.

## Update 2026-07-25 — credentialed direct-protocol completion and cadence gate

A sample-clock-paced credentialed runner exercised every implemented live
adapter with fresh scoped credentials and the same PCM. Soniox's documented
empty-frame EOS did not produce `finished:true` on this account; one combined
finalize/EOS run eventually returned `request_timeout`. The manual-finalize
control did produce `<fin>`, a complete tail, and
`final_audio_proc_ms == total_audio_proc_ms` beyond the fixture duration.

The native direct path now sends 100 ms wire batches, drains the final partial
batch, requests manual finalization once at recording Stop, and waits on `<fin>`
for at most 15 seconds. Periodic forced finalization remains disabled because
Soniox documents a diarization-quality trade-off.

Measured evidence:

- exact 20.055 s / 49-word LibriSpeech utterance: first partial 1.377 s, first
  stable final 7.028 s, completion 20.656 s, WER 4.08%, both cursors 20.160 s;
- 24 s / three-reader lane: first partial 1.378 s, exact anonymous labels
  `1/2/3`, completion 24.324 s, both cursors 24.120 s;
- repeated eight-second comparison: 100 ms lane completed at 9.185 s, while
  the 20 ms lane completed at 18.645 s.

The pass closes the concrete tail-loss and unbounded-stop defects. The ticket
remains In Progress because stable Soniox finals are still slower than
Speechmatics and the required long noisy/overlap soak has not run.

## Update 2026-07-26 — 180-second completion timeout reproduced

A fresh sample-clock probe replayed the exact 270.24-second natural meeting
source for a bounded 180-second speaker-correlation lane. Soniox returned the
complete target transcript region, four session-local speaker labels, and
usable progress evidence, but never produced a successful terminal completion;
the runner ended with `request_timeout` rather than `finished:true`. This is a
recurrence of this ticket's existing completion/finality defect, not a new
speaker-quality ticket.

The rebuilt native direct path on the same source continued to deliver stable
finals, but commit-side arrival lag was typically 2–5.5 seconds while local
caption lag matched it. That again localizes the steady deficit upstream of
the acoustic worker. Retain the current manual-finalization/stop barrier and
do not weaken the separate speaker-convergence gate to compensate.

## Update 2026-07-26 — exact-control EOS recurrence separated from lexical evidence

The LUM-0130 reliability probe reproduced the terminal split on the exact
20.055-second / 49-word control. Ordinary EOS processed 20.04 seconds and
emitted 83 final token-confidence values, then returned `request_timeout`;
terminal text available before the error scored WER 0.0816 / CER 0.0644.

The manual-finalize → `<fin>` acknowledgement lane passed at 20.358 seconds
with full 20.16/20.16-second final/total processed coverage, 90 final scores,
and 0 WER/CER. GitHub #129 was updated; no duplicate ticket was created. This
is direct evidence that lexical score, audio coverage, and completion health
must remain separate dimensions.

## Update 2026-07-26 — relay completion aligned with verified `<fin>` barrier

A fresh exact-control probe received `<fin>` plus full 20.16/20.16-second
provider cursors, then reproduced `request_timeout` only after sending an
additional empty EOS. The same fresh fixture using finalize → `<fin>` → close
passed at 20.347 seconds (WER 0.0408, CER 0.0086).

The fallback API relay previously used the failing empty-EOS behavior. It now
sends the documented manual-finalize control, treats either `<fin>` or
`finished:true` as the terminal barrier, emits one normalized `complete` frame
with the last progress snapshot, and closes without a redundant EOS. The
desktop retains provider cursors, dropped-audio duration, terminal error codes,
and incomplete timeout/close states in transcript stream evidence. Direct
Soniox was already using the verified barrier.

## 2026-07-28 — Same defect, still live, and worse. Measured on a real meeting.

Owner report after a real meeting: *"Live transcription still got a lot delay —
more than 1 minute delay."* He understated it.

**Measured end-to-end (speech-end → committed), all segments, real user data:**

| Meeting | median | p90 | max |
| --- | ---: | ---: | ---: |
| AI Assistant Demo Review (37.2 min, 1002 segs) | **74.6 s** | 145.1 s | **167.2 s** |
| Sentrana 07/28 (19.8 min, 459 segs) | 0.87 s | 4.96 s | 5.61 s |

The title of this ticket ("spikes to 8-9s") is now an order of magnitude out of
date. The 2026-07-14 entry recorded 53.3–64.3 s behind; today's median is 74.6 s.

**Verdict: genuine end-to-end latency (a).** Not stall-then-flood, not a render
artifact. Ruled out with evidence: not silence (consecutive committed segments
are audio-*adjacent*, median gap 0.18–0.36 s, yet wall-separated by 11–58 s; the
worst pair is audio 959.5→959.5 s delivered 57.9 s apart); not a flood (segments
kept arriving at 1.85 s median spacing, and the best sustained recovery drains
only **1.16× realtime**, so the 167 s peak needs 17.3 minutes of continuous
speech to clear — which is why it never recovered); not the UI (all 7 components
audited, no debounce, virtualizer force-includes the newest row during live
capture, worst case ~32 ms); not reconnect (0 out-of-order arrivals across 1002
segments, 0 reconnect lines); not the mixer or mute (WAV writer and uplink ring
are fed independently).

### Root cause — the ring is unbounded, and the gauge cannot see it

1. **Unbounded lossless uplink ring.** `AudioRingBuffer.samples: Mutex<Vec<i16>>`
   (`audio/buffer.rs:10`); `push` extends with **no cap and no eviction**
   (`buffer.rs:49-54`). The only shed path is `skip_to_live`
   (`buffer.rs:98-106`), called at `soniox.rs:446-462` **only when the flag is
   on**. Default is `false` (`settings.rs:789-791`). `max_ring_seconds = 2.0`
   **caps nothing** — it is only a log threshold inside the disabled branch
   (`soniox.rs:463-468`), which is why the logs read "backlog: 35.00s retained"
   with no bound. Peak retained measured: **149.92 s**.
2. **The `arrival lag` gauge is structurally blind to cause 1 — and this is why
   this ticket kept concluding "vendor finalization".** The tap is fed at *drain*
   (`buffer.rs:19-24, 43-47, 66-79`), so `tap − final.end_ms`
   (`live_transcript_buffer.rs:691-694`) cannot see the ring at all. At +1080 s it
   logged 4.8–9.0 s while the true delay was ~155 s. The instrument only ever saw
   link 2. Every prior diagnosis on this ticket was made with a blind gauge.
3. **Soniox finalization backlog** — 63.3% of total delay. `soniox.rs:661-673`
   already captures `final_audio_proc_ms`/`total_audio_proc_ms`, but only as a
   running max, never used to trigger recovery — which this ticket explicitly
   asked for.
4. **The send loop blocks in `ws_tx.send().await`.** The warning at
   `soniox.rs:463-468` is not rate-limited, yet only 58 fired in 37 min while the
   backlog was routinely >2 s — the loop was not iterating. Speechmatics caps
   per-wake sends (`UPLINK_FLUSH_BATCHES = 2`, `speechmatics.rs:85, 775`); Soniox
   has no equivalent (`soniox.rs:470-479`).
5. **Stop-path ordering race.** `receive_loop` arms its 15 s `FINAL_DRAIN_MS`
   deadline the instant stop flips (`soniox.rs:606-613`) while `flush_and_finalize`
   (`soniox.rs:501-522`, no timeout) is still pushing the ring. With a large
   backlog the receiver gives up before `{"type":"finalize"}` is sent. Cost here:
   **56.5 s of tail audio permanently lost.**
6. `should_flush_final_run` gates on audio duration, not wall time
   (`soniox.rs:556-558`).

### Proposed fixes

- **Bound the ring regardless of the flag** — shed oldest past a cap via the
  existing `record_dropped_audio` so the loss is typed and honest. **This
  ticket's stated blocker does not apply:** the WAV writer (`mixer.rs:427-434`)
  is fed independently of `output_ring` (`mixer.rs:436`), so shedding uplink
  backlog **cannot gap the recording**. The speaker-identity objection was
  already engineered away by LUM-0063 (tap fed on drain).
- **Fix the gauge** (`live_transcript_buffer.rs:691-703`) to report true E2E. Cheap,
  and it unblocks every future diagnosis on this ticket.
- Use the progress fields already captured to send the mid-session `finalize`
  control — `finalize_control_text()` already exists at `soniox.rs:330-332`.
- Scale `FINAL_DRAIN_MS` (`soniox.rs:68`) to the outstanding deficit and start the
  deadline *after* the flush completes.

### Conventions and limits

t0 = `meeting.started_at` vs self-calibrating `min(created_at − end_ms)` differ by
+0.79 s / +0.77 s across two independent sessions, so convention choice moves
every number by <0.8 s. Keying on speech *start* rather than *end* adds ~1.9 s.
The log source is censored at 2.0 s (`ARRIVAL_LAG_WARN_MS`,
`live_transcript_buffer.rs:35`), which is why Sentrana's log median (4.90 s)
differs from its document median (0.87 s) — only 23.5% of its segments cleared the
threshold. For the Demo meeting 96.7% cleared it and the two independent sources
agree to 0.07 s (75.8 vs 74.6 median; 167.30 vs 167.23 max).

**Not measurable offline:** send→partial and partial→final are not recorded
anywhere — no partial timestamps are persisted or logged. Settling them needs a
wall-clock stamp at socket-receive per Soniox message paired with the token's
audio `end_ms`. Also unmeasurable: why Soniox stopped consuming.

**Board correction:** `status-board.md:240` lists this as In Progress, not In
Review.

---

## 2026-07-29 (session 5) — the two missing instruments now exist

### 1. The byte counter at the socket write — B3, previously "root cause remains unmeasured"

`live_common.rs::UplinkDrainMeter` no longer has a single `record_send`. It has
`record_feed(bytes, audio_ms, blocked)` and `record_flush(blocked)`, and the
**wire clock advances only after `Sink::flush` returns Ok** — i.e. once the bytes
really are in the kernel socket buffer. A pended write therefore leaves the wire
clock stationary instead of optimistically advanced.

Two new persisted fields on `TranscriptStreamEvidence`:
`uplink_wire_audio_ms`, `uplink_wire_bytes`.

`sent_audio_ms` (the tap clock, advanced when a chunk leaves the ring) minus
`uplink_wire_audio_ms` is **exactly** the audio the uplink took from the ring and
never delivered. That is the discrimination this ticket has needed since
2026-07-28: "the send loop never read from the ring" vs "the send loop read from
the ring and the socket refused the bytes". It is now in the durable transcript
document, so the next real failure is attributable without the rotated desktop
log.

`live_common.rs:269 audio_ms_sent is never used` — the abandoned instrument
session 4 flagged as a load-bearing dead-code warning — is now read by
production. The warning is gone because the instrument is wired, not because it
was deleted.

Verified at native-replay tier under a real wedged socket
(`transcription/stop_wedge_injector.rs`): tap clock 26,000 ms vs wire clock
25,000 ms / 800,000 bytes — 1.00 s taken from the ring and never accepted.

Applied to `soniox.rs` and `relay.rs`. **Not** applied to `speechmatics.rs`,
which predates `live_common` and keeps its own copy of the send loop.

### 2. An uncensored latency distribution — the log gauge could never produce a median

`ARRIVAL_LAG_WARN_MS = 2_000` gates the `[live-final]` log, so a session whose
true median is 0.4 s and one whose true median is 1.9 s emit **byte-identical**
logs. `LiveTranscriptBuffer` now records every commit-latency observation
(bounded reservoir, `MAX_LATENCY_SAMPLES = 20_000`) and
`commit_latency_distribution()` reports nearest-rank p50/p90/p99/max plus the
uplink share, with `n` always beside them. The percentiles are folded into
`stream_evidence_snapshot()`, so they persist per meeting:
`final_arrival_p50_ms`, `final_arrival_p90_ms`, `final_arrival_p99_ms`,
`final_arrival_samples`, `uplink_backlog_p50_ms`.

First measurement, native replay of the owner's **real 37-minute meeting audio**
at its native 48 kHz through the real ring / resampler / socket / commit path
(`transcription/latency_replay.rs`, mock vendor consuming at 1.00× realtime —
so link 3 is a control, not a Soniox measurement):

```
first 60 s:  n=60  p50=820ms  p90=1380ms  p99=1560ms  max=1560ms
             uplink p50=40ms | peak backlog 100ms
             tap 60,000ms vs wire 59,900ms | dropped 0.00s | state complete
```

**Every one of those 60 samples is below the 2 s log floor**, so the shipped
instrumentation would have emitted *zero* `[live-final]` lines for this run and
reported nothing at all. That is the concrete demonstration that the previous
"n=6, median 5.0 s" figure is a property of the gate, not of the system.

### Conventions and limits (unchanged rules, applied)

- The mock vendor is a control. Nothing here measures Soniox's own finalization.
- `transcript_segment` rows are bulk-written at Stop, so `created_at` still
  cannot be used for live latency. The distribution is read from the live buffer
  in-process.
- Percentiles are nearest-rank, never interpolated, so every reported value is a
  delay some line actually experienced.

### Full 15-minute distribution (added after the first 60 s sample above)

Same replay, mock vendor given headroom (`consume_rate = 1.50×`) so the vendor is
never the bottleneck:

```
source                 a6ee2513-demo-review.wav (48000 Hz, 900.0s fed)
committed lines        900
end-to-end latency     n=900  p50=60ms  p90=60ms  p99=60ms  max=60ms
uplink share           p50=60ms | peak backlog 100ms
tap clock              900,000ms | wire clock 900,000ms / 28,800,000 bytes
dropped                0.00s   signals []   state complete
```

Tap and wire agree **exactly**, and 28,800,000 B = 900 s × 16 kHz × 2 B to the
byte. Over 15 minutes of sustained real 48 kHz audio the local uplink neither
fell behind the ring nor left anything unwritten, and every one of the 900
samples is below the 2 s log gate — so the shipped instrumentation would have
printed nothing for this run.

**Do not quote 60 ms as user-visible caption latency.** It is Lumen's own
contribution; the vendor term sits on top and is not measured here.

**Retracted before it could be quoted:** a companion run at `consume_rate = 1.00`
showed latency growing linearly (p50 820 → 2480 ms over four minutes). That is
the mock vendor's own ≈2%-under-realtime pacing deficit, not a Lumen behaviour —
`tap == wire == wall clock` throughout, so the number is by definition the mock's
lag. It is a harness constant read as a measurement, the same class of error as
the retracted "20 clusters for 4 speakers".
