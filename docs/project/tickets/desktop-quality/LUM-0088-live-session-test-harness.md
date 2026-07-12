# LUM-0088 — Live-session + vendor-switching test harness

**Status:** Todo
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
2. **Run without a paid subscription** — prefer **BYOK** (own vendor key, no managed
   minutes) for the test user; a debug entitlement override is the fallback.
3. **Vendor A/B benchmark** — set vendor → run clip → capture transcript + diarization
   → switch vendor → re-run → compare WER/DER/latency/cost. Add a vendor-STT stage to
   the benchmark. Short clips only (billing).

## 🔒 Owner-gated decision

The debug **entitlement override** (design Enabler 2, option 2) bypasses the signed
`SignedEntitlement` verify — a security-boundary change. Needs owner approval, and
must be impossible in release. BYOK (option 1) avoids this and is preferred.

## Acceptance

- A dev-gated file-as-mic source lets a session run from a WAV, end-to-end, no mic.
- One vendor exercised live via BYOK; transcript + diarization render.
- `scripts/diarization-benchmark.sh` (or a sibling) can A/B two vendors on a clip.

## Notes / updates

- 2026-07-12 — Ticket + design doc created (autopilot). Blockers traced: no file-input
  path, no auth bypass. `scripts/diarization-benchmark.sh` covers the local half now.
