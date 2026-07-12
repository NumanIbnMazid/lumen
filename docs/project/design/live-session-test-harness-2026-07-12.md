# Design: live-session + vendor-switching test harness

**Goal (owner directive 2026-07-12):** exercise a *live* meeting session end-to-end —
feed real audio, run STT + diarization, switch vendors from the dashboard, re-run,
benchmark the differences — without a human speaking into a mic, and without a paid
managed subscription blocking the run. Real vendors permitted but used sparingly.

This is the design; it is **not built** because the two enablers touch owner-gated /
owner-active lanes (audio capture + auth/billing). Decisions flagged 🔒 need the owner.

## Current state (traced 2026-07-12)

- **Audio is mic-only.** `audio/mic.rs::start_stream` captures via `cpal`, resamples to
  `MIXED_RATE` mono f32, and pushes frames to the shared **`Mixer`** — which is *"the
  single producer for the WAV writer and the transcription ring buffer"* (`mixer.rs`).
  There is **no file-input path**. → The Mixer is the clean injection seam.
- **Live needs auth + entitlement.** Managed-mode live sessions require sign-in +
  a live-capable entitlement (concurrency slot, minutes). No dev bypass exists
  (`LUMEN_DEV_DIAGNOSTICS` only gates `peek_sync_queue`). BYOK (`byokEnabled`) is an
  admin-granted per-user entitlement, still delivered inside the signed envelope.
- **Local diarization already runs headless** (`scripts/diarization-benchmark.sh`) —
  that covers the *no-vendor* half. This harness is specifically for the *vendor STT*
  half, which local can't exercise.

## Enabler 1 — file-as-mic source (safe, behind a debug gate)

Add a `cpal`-alternative capture source that reads a WAV and pushes frames to the
Mixer at **real-time pace** (so the vendor streamer + diarization see live-like timing,
not a burst). Activation strictly dev-only:

```
// audio/mod.rs start_capture(): before cpal, check a debug-only env.
if cfg!(debug_assertions) { if let Ok(p) = std::env::var("LUMEN_TEST_AUDIO_FILE") {
    return start_file_source(&p, Arc::clone(&mixer));   // reads wav, paces to MIXED_RATE, feeds Mixer
}}
```
- **Never ships:** gate on `cfg!(debug_assertions)` **and** the env var (belt + braces,
  like `devBrowserMock`'s `import.meta.env.DEV`).
- Pacing: sleep-per-chunk to match wall-clock so vendor commit/VAD windows behave.
- Reuse the existing resampler; the Mixer + downstream (ring buffer, WAV writer,
  speaker engine) are unchanged → **exercises the real pipeline**, mic swapped for a file.
- ⚠️ Touches `audio/mic.rs`/`mod.rs` (owner's audio lane, where the flaky timing tests
  live) — land behind the gate with the audio tests green.

## Enabler 2 — run a live session without a paid managed subscription 🔒

Two options, cheapest first:

1. **BYOK path (preferred, least invasive).** Flip `byokEnabled` for a test user and
   run with an own vendor key (Speechmatics/Soniox/ElevenLabs). Avoids managed
   minutes/subscription entirely; the app already supports own-key mode. Needs: a test
   vendor key (short clips only — billing) and a way to set `byokEnabled` locally.
2. **Debug entitlement override 🔒 (owner decision).** A `cfg!(debug_assertions)`-gated
   `LUMEN_TEST_ENTITLEMENT=1` that injects a live-capable entitlement locally, bypassing
   the signed envelope check. Powerful but touches the security boundary
   (`SignedEntitlement` verify) — **owner must approve**; must be impossible in release.

## The vendor-switching benchmark flow (once enabled)

1. Set the managed vendor for the test user in the dashboard (`VendorRoutingPage`) — or,
   BYOK, point the own-key at vendor A.
2. `LUMEN_TEST_AUDIO_FILE=test-data/<clip>.wav` → start a session → capture the live
   transcript + speaker attribution.
3. Switch to vendor B, re-run the same clip.
4. Compare: WER/CER (if a reference transcript exists), diarization DER/speaker-count,
   latency, cost. Extends `der_eval` / the benchmark script with a vendor-STT stage.
5. **Cost discipline:** short clips (≤60 s), one run per vendor per change, prefer the
   local diarization benchmark for volume.

## Recommended increments

1. Build Enabler 1 (file-as-mic, dev-gated) — safe, unblocks feeding audio. *(owner's
   audio lane — coordinate.)*
2. Use BYOK (Enabler 2 option 1) with a test key to run one vendor end-to-end; verify
   transcript + diarization render live.
3. Add a vendor-STT stage to the benchmark so A/B vendor runs are one command.
4. Only if BYOK is insufficient, get owner sign-off on the debug entitlement override.

Until Enabler 1 lands, live-vendor testing stays manual (owner runs a real session).
The **local** diarization benchmark (`scripts/diarization-benchmark.sh`) already covers
the on-device half with no vendor cost.
