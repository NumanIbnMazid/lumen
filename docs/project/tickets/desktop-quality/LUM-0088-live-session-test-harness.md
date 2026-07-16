# LUM-0088 — Live-session + vendor-switching test harness

**Status:** In Progress
**Area:** desktop-quality
**Priority:** P1

## Problem

Live meeting sessions (vendor STT + live diarization) cannot be exercised
headlessly today: audio capture is `cpal`-only (no file input) and managed-mode
live needs sign-in + a paid entitlement. So the vendor half of the owner's
"run → switch vendor → benchmark" flow can only be tested by a human speaking into
a mic on a subscribed account. The **local** diarization half already runs headless
(`scripts/diarization-benchmark.sh`); this ticket is the **vendor-STT** half.

## Design

Full grounded design (seams, options, cost discipline):
`docs/project/design/live-session-test-harness-2026-07-12.md`. Summary:

1. **File-as-mic source** (dev-gated) — feed a WAV to the shared `Mixer` (the single
   producer for the transcription ring + WAV writer) at real-time pace instead of
   `cpal`. Gate on `cfg!(debug_assertions)` + `LUMEN_TEST_AUDIO_FILE` so it never
   ships. Exercises the real pipeline with the mic swapped for a file. *(Touches
   `audio/mic.rs`/`mod.rs` — owner's audio lane; land behind the gate, tests green.)*
2. **Run against the local managed API without borrowing a human session** — a
   debug-build-only, process-local `LUMEN_TEST_API_TOKEN` may seed a local-dev
   API session. It is neither a vendor credential nor an entitlement override:
   the API still mints the short-lived vendor ticket, enforces its configured
   routing and quota, and keeps master vendor keys server-side. The hook must
   not compile into release, must never persist or log the token, and is only
   used with the local development API's documented static test token.
3. **Vendor A/B benchmark** — set vendor → run clip → capture transcript + diarization
   → switch vendor → re-run → compare WER/DER/latency/cost. Add a vendor-STT stage to
   the benchmark. Short clips only (billing).

## 🔒 Owner-gated decision

The debug **entitlement override** (design Enabler 2, option 2) bypasses the signed
`SignedEntitlement` verify — a security-boundary change. Needs owner approval, and
must be impossible in release. BYOK (option 1) avoids this and is preferred.

## Acceptance

- [x] **Enabler 1 — dev-gated file-as-mic source** (commit pending, iter 27). `mic::start_file_stream`
      reads a WAV → mono f32 → `StreamResampler` → `Mixer::push_mic` at real-time pace (10 ms ticks,
      absolute-time pacing), parks on stop after the clip. Wired at `audio/mod.rs` behind
      `cfg(debug_assertions)` **AND** `LUMEN_TEST_AUDIO_FILE` (belt + braces; the fn is
      `#[cfg(debug_assertions)]` so it does not compile into release). Decode path (`read_wav_mono_f32`)
      unit-tested headlessly against a committed `.qa-fixtures` clip. **Usage:**
      `LUMEN_TEST_AUDIO_FILE=.qa-fixtures/audio/<clip>.wav` on a debug build → the session runs from the
      file instead of the mic.
- [x] **Enabler 2 — debug-only local API session.** A process-local
      `LUMEN_TEST_API_TOKEN` now seeds an in-memory debug session for the local
      API only; it refuses to replace a real session and never persists, logs,
      or compiles into a release build. It is not a vendor key or entitlement
      bypass.
- [x] Both supported vendors exercised live via the managed local API. The
      labelled desktop replay rendered and persisted transcript + diarization
      through Speechmatics and the Soniox relay.
- [ ] `scripts/diarization-benchmark.sh` (or a sibling) can A/B two vendors on a clip.
- [ ] **Tier-2 (relay)** repro for LUM-0089/0090: file-as-mic → BYOK Soniox via the relay + a
      reconnect/stall injector (see Scope correction above).

## Scope correction (2026-07-12 iteration 26) — file-as-mic alone does NOT repro LUM-0089

The /investigate root-cause pass on LUM-0089 (see that ticket) showed the cross-vendor identity bug
lives in the **Soniox relay hop**: the relay can desync Soniox's segment clock from the local tap,
starving the vendor-agnostic acoustic engine. A file-as-mic source feeds the local tap + local
diarization (so it DOES reproduce LUM-0091 turn-boundary behavior headlessly), but it drives the tap
directly — it cannot reproduce a **relay-side** reconnect/backpressure drop. To repro LUM-0089/0090
this harness must also **exercise the relay path** (real or faked Soniox relay) and be able to inject a
relay reconnect / uplink stall. Split the harness accordingly:
- **Tier 1 (headless, no vendor):** file-as-mic → local acoustic engine + `der_eval` → LUM-0091 +
  local identity. Buildable + verifiable now.
- **Tier 2 (relay):** file-as-mic → BYOK Soniox **via the relay**, with a reconnect/stall injector →
  LUM-0089 + LUM-0090. Needs a live/fake relay; the caption-lag gauge (shipped, see LUM-0089/0090) is
  the measurement surface.

## Notes / updates

- 2026-07-14 — Added `scripts/stop-local.sh` (`pnpm stop:local`) for reliable
  teardown between live-vendor replay runs. It covers API, dashboard, landing,
  Vite fallback ports, and this checkout's debug/packaged desktop executable;
  it verifies a listener's working directory before terminating it so an
  unrelated local service is not stopped.

- 2026-07-17 — Completed the debug-auth and real-vendor half of the harness.
  The 15/20-reader official labelled fixtures ran through the exact native
  desktop bundle, dashboard-controlled route changes, local managed API, and
  both vendor paths. The fixture registry records results and costs are kept
  bounded by short replays. Remaining harness work is a repeatable scripted
  two-vendor score comparison and a fault-injection relay repro; neither is
  needed to validate the live route itself.

- 2026-07-14 — Added an official-source fixture registry at
  `docs/project/testing/labelled-audio-fixture-registry.md`. The first
  high-cardinality real desktop replay used an inaudible dev-only file-as-mic
  source with system-audio capture disabled, so it did not interfere with a
  concurrent user meeting. Speechmatics 20-speaker replay is intentionally
  recorded as a failed live speaker-recall/voice-library-precision result;
  retain it as a regression case rather than discarding the negative evidence.

- 2026-07-12 — Ticket + design doc created (autopilot). Blockers traced: no file-input
  path, no auth bypass. `scripts/diarization-benchmark.sh` covers the local half now.
- 2026-07-12 iteration 26 — Scope corrected (above): LUM-0089 is a relay-hop bug; Tier-1 file-as-mic
  won't catch it. Shipped the caption-lag gauge as the Tier-2 measurement surface ahead of the harness.
