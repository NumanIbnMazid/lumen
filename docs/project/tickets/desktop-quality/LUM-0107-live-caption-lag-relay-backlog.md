# LUM-0107 — Live caption lag grows to 42-48s and never recovers (relay pump)

**Status:** In Review — fix landed, awaits owner live verify
**Track:** desktop-quality
**Priority:** P0 (owner-reported repeatedly; blocks trust in live transcription + speaker ID)
**Created:** 2026-07-14
**Related:** LUM-0090 (relay instrumentation), LUM-0091 (speaker turn latency), `21c6d89` (regressor)

## Symptom (owner, live Soniox session)
```
14:17:03  lag  2.8s   (tap 22740  vs vendor final 19920)
14:18:08  lag  3.3s   (tap 87440  vs vendor final 84120)   <- healthy for ~90s
14:18:29  lag 16.0s
14:19:06  lag 43.1s                                        <- explodes
14:19:25  lag 48.8s                                        <- peak
14:19:53  lag 42.3s                                        <- PLATEAUS, never recovers
```
Owner also reports speaker assignment lagging — largely a *symptom*: attribution cannot look correct
when captions are 43s behind the audio.

## Root cause — the relay pump, NOT the ONNX speaker engine
The desktop was **exonerated by the owner's own numbers**. `TurnAudioTap` is fed only at drain time
(`audio/buffer.rs:66`), so the tap advances only when a websocket send completes. Back-solving session
start `t0` from every log line gives a constant `14:16:40 ±0.4s` across 3+ minutes ⇒ **the tap advances
at exactly 1.00× wall clock** ⇒ the mixer → ring → `ws_tx.send()` path never stalled. (Corroborated: the
repo's own RTF benchmark measures CPU segmentation+embedding at **0.02× realtime**.)

Soniox's `end_ms` is an **audio-position** clock, so its *rate* is diagnostic. Derived from the log:
healthy **0.99×** → **0.39×** → **0.25×** during the explosion → **1.23×** recovering. Finalization delay
adds a constant offset; it **cannot slow the clock's rate**. So audio was reaching Soniox late — a
**send-side backlog in `apps/api/src/relay/live-relay.ts`**.

Two defects, both in the relay:
1. **`MAX_UPSTREAM_SOCKET_BUFFER_BYTES = 30_000ms`** — the pump's only backpressure signal is
   `up.bufferedAmount <= cap`, so **30 seconds of audio** could sit unflushed in Node's TLS write buffer.
   That is 30s of caption lag *by construction*, and it is invisible to every gauge (`noteAudioSent` fires
   when *Node* wrote to the socket, not when *Soniox consumed* it). Raised 1_000 → 30_000 by `21c6d89`,
   which traded an audio-deletion bug for a caption-lag bug.
2. **Hard 1.2× drain ceiling** — each pump turn sends one 120ms packet and advances the deadline by
   `intervalMs = 100`, so sustained rate is pinned at 120/100 = **1.2×** (burst count only releases
   *overdue* packets; the deadline-debt clamp discards the rest). Net repayment is 0.2×/s, so a 42s
   deficit needs **210s** to repay. The meeting ends first ⇒ reads as permanent. The observed **1.23×**
   recovery slope is exactly this ceiling — a fingerprint that the backlog sat in the relay.

## Fix (`apps/api/src/relay/live-relay.ts`)
- `MAX_UPSTREAM_SOCKET_BUFFER_BYTES` **30_000 → 3_000ms** — cap hidden, unrepayable wire backlog. (Stays
  above the ~1.08s a healthy TLS socket idles at; the old 1_000 sat *below* it, so the pump refused every
  packet and the queue deleted audio.)
- `sonioxPumpPolicy` — **backlog-aware interval**: idle 100ms (1.2×), ≥500ms → 60ms (2.0×), ≥1_200ms →
  40ms (3.0×). Makes a deficit repayable in seconds instead of minutes. Soniox warns against *large
  bursts*, not a bounded catch-up; burst count stays bounded.
- `MAX_UPSTREAM_QUEUE_BYTES` **2_000 → 60_000ms** — if the vendor stalls, the audio must live *somewhere*.
  Holding it in our own queue is strictly better than hiding it in the TLS buffer: it is measurable and
  drains at 3×. Sized to absorb the owner's ~45s stall losslessly.

### ⚠️ Why NOT just drop audio to make the number look good
Soniox timestamps by **audio position**, so every dropped byte shifts the vendor clock behind the tap
**1:1, permanently** — the lag metric "heals" while the transcript keeps holes. A dropped span is also
never embedded ⇒ **permanently lost speaker evidence**. Drop-oldest is retained only as a hard last-resort
bound. This is the one lever that trades away speaker identity and it was deliberately not pulled.

## Verification
- New regression tests (`live-relay.test.ts`): drain rate per tier (1.2× / 2.0× / 3.0×); the 42s deficit
  repays in <30s not 210s; hidden-wire audio bounded ≤3s; a 45s stall is absorbed with **zero** deletion.
- **Time-stepped simulation of the owner's incident** (60s stall at the measured 0.25× vendor rate),
  committed as a test. It caught a real regression in the first version of this fix (a 3s wire cap with
  only an 8s queue **deleted 36s of audio**) — which is why the queue is 60s. It also showed the *shipped*
  config posts a lower lag number only *because* it deletes audio.
- API suite **271/271**, tsc + biome green.

## Self-diagnosis (`classifyRelayHealth`, 2026-07-14)
The relay logged raw cumulative counters and left the diagnosis to a human — and its main gauge was
actively *misleading*: `upstreamAudioSentMs` counts bytes **Node wrote to the socket**, not bytes Soniox
consumed, so it read perfectly healthy while 30s sat stranded in the TLS buffer. Nothing computed the
number the user actually feels.

Added a pure, tested `classifyRelayHealth(progress, wireMs)` that derives it from the vendor's OWN clock:
- `captionLagMs = relayAudioReceivedMs − totalAudioProcMs` — the real, user-visible lag (would have read
  **42 000ms** in the owner's incident; nothing computed it before).
- `vendorBacklogMs = upstreamAudioSentMs − totalAudioProcMs` — handed over but not processed.
- Status, severity-ordered: **`dropping-audio`** (first — the only IRREVERSIBLE one: holes + lost speaker
  evidence) → **`socket-backlog`** (audio stranded in the TLS buffer; suspect a starved event loop or the
  network) → **`vendor-behind`** (pump is draining, Soniox is not keeping up ⇒ escalate to the vendor) →
  `ok`. The 5s progress line now `console.warn`s the named failure instead of dumping counters.

**Deliberately NOT done: gating the pump on `totalAudioProcMs`.** If the vendor is behind, refusing to send
does not make it catch up — it just moves the same audio from the socket into our queue, and pushes us
toward the overflow that DELETES audio. The 3s wire cap already bounds what can hide on the wire, so the
gate would add drop-risk for no lag benefit. What was genuinely missing was *observability*, not control.

## Desktop-side audio deletion (latent landmine, found + fixed 2026-07-14)
Auditing the same class on the DESKTOP found the uplink ring was quietly deleting audio too:
- `ring.trim_to_max_samples()` runs **unconditionally** in the pump loop — it is NOT gated by
  `skip_to_live_enabled` (which is safely `false` by default). It caps the ring and `drain(..excess)`s the
  oldest samples.
- The trim **bypasses the tap**, so deleted samples reach neither the vendor (transcript hole) nor the
  embedder (**permanently lost speaker evidence**).
- Its return value was **discarded** in `soniox.rs`, `elevenlabs.rs` and `relay.rs` — only `speechmatics.rs`
  logged it. So the owner's own vendor deleted audio *silently*, with no log, no metric, no surface.
- The cap defaulted to **2.0s**, and `normalize_live_transcript_uplink_max_seconds` **clamped any value to
  ≤10.0s** — a hidden ceiling that truncated even an explicit user setting. The relay stalled ~60s in this
  incident, so any stall past 2s would have silently eaten the meeting. (It did not fire in the owner's
  session — the tap tracked wall clock 1:1, proving nothing was trimmed — but tightening the relay's socket
  cap makes desktop-side backpressure *more* likely, so this fix precedes that risk.)

Fixed: default **2.0 → 60.0s**, clamp ceiling **10.0 → 120.0s**, and all four streamers now `warn` with the
deleted duration + running total. Test `default_uplink_cap_absorbs_a_long_stall_without_deleting_audio`
pins the property (a 45s stall must buffer, never delete) — it is what caught the hidden 10s clamp.
Rust **591/591** (×3), clippy clean.

## Honest limits / open
- [ ] **Owner live verify** — the decisive test. Cannot run headless (needs vendor creds + a real mic).
- Recovery is bounded by **Soniox's own intake rate**, which we cannot exceed and have not measured. The
  owner's session recovered at exactly our old 1.23× ceiling, so the vendor was never *observed* to be the
  limiter — but its true headroom is unknown. If lag persists after this, the next signal is the relay's
  own `[relay:soniox] progress … wire=… queue=… dropped=…` line (every 5s) vs Soniox's `total_audio_proc_ms`.
- **Suspected trigger — HARDENED (2026-07-14).** If `apps/api` runs on the *same Mac* as the desktop, the
  desktop's ONNX could starve the relay's Node event loop and stall the `setTimeout`-driven pump. Both ORT
  sessions (embedder + segmentation, which reuses `load_onnx_session`) previously took ORT's defaults:
  an intra-op pool sized to **every physical core**, with `allow_spinning=1` so those threads **spin-wait
  between jobs** (visible in the owner's log). Now bounded in `embedder.rs`: `intra_threads=2` (env
  `LUMEN_ONNX_INTRA_THREADS` to override), `inter_threads=1`, **spinning off**. Free at RTF 0.02×.
  - **Accuracy re-verified, not assumed** (thread count can change float reduction order, and speaker
    identity is no-compromise): `der-nspeaker-benchmark.sh` on the 12-speaker exact-truth set gives clean
    **B3-F1 1.000** / pipeline **0.969** — identical to the pre-change baseline. Rust 590/590 (x3), clippy clean.
  - This is defence-in-depth on the *trigger*; the 42s *plateau* was the relay pump policy fixed above.
