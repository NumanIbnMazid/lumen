# LUM-0093 — CoreML execution provider for on-device ONNX (cut speaker-ID inference latency)

**Status:** In Review (seam landed; CoreML is NOT the latency fix — see benchmark)
**Track:** desktop-quality
**Priority:** P3
**⚠️ Update (iter 1 loopdriver):** the `real_audio_inference_throughput` benchmark shows on-device
inference is **RTF 0.02× (183ms for 11s of audio) on CPU** — already 50× faster than real time — and
**CoreML is slightly SLOWER** (254ms, EP overhead) for this workload. So CoreML is **not** the fix for
the live latency (that is not inference-bound; see LUM-0090's re-opened vendor/uplink investigation).
The env-gated seam is kept (opt-in `LUMEN_ONNX_EP=coreml`, default CPU, verified numerically identical)
but must **NOT** be made the default, and this is deprioritized to P3 (a future option for slower
devices / bigger models, not a live-latency lever).
**Owner:** Unassigned
**Created:** 2026-07-12
**Issue:** #132
**Landed:** commits 5d2a5c0 (merged to `main`)
**Related:** LUM-0090 (live latency root cause), `speaker_engine/embedder.rs`,
`speaker_engine/segmentation.rs`, `Cargo.toml`

## Why

LUM-0090's live telemetry proved the 8–15s live speaker-ID lag is the **on-device ONNX embedding
worker** (pyannote segmentation + ResNet34) running on **CPU**, slower than real time — the queue backs
up and identity drifts further behind live every turn. The iter-30 embedding skip-to-live keeps identity
*live* by dropping stale turns, but the **durable** fix is to make the inference itself faster by moving
it off the CPU onto Apple's Neural Engine / GPU via the **CoreML** execution provider.

## Slice 1 — wiring + safety verification (landed 2026-07-12 iter 31)

- `ort` gains the `coreml` feature on macOS targets only (the prebuilt onnxruntime already ships the EP,
  so this only enables the Rust binding). `Cargo.toml` `[target.'cfg(target_os = "macos")'.dependencies]`.
- New `embedder::load_onnx_session` selects the EP from `LUMEN_ONNX_EP` (**default: CPU**; `coreml` on
  macOS registers `CoreMLExecutionProvider`). Both the embedder and the (heavier) segmentation model use
  it. ORT falls back to CPU per-op for anything CoreML can't run — never fails hard.
- **No-compromise verification (the gate):** ran `der_eval::real_audio_cross_session_identity` under CPU
  vs `LUMEN_ONNX_EP=coreml`. Result **identical** — same-voice cosine `0.694`, different-voice `0.173`,
  enrol→recognise passes both ways. So CoreML does **not** shift embeddings or the calibrated 0.45
  threshold — safe to use.

Default stays CPU so shipping this changes nothing until the speedup is measured and CoreML is proven a
win on-device.

## Remaining
- [ ] **Measure the speedup on-device** — run a live session (or a throughput benchmark) with
      `LUMEN_ONNX_EP=coreml` and confirm the embedding worker keeps real time (caption lag stays low,
      few/no `skipped stale turn` warnings) vs CPU. Confirm CoreML actually *activates* for these models
      (op coverage) rather than silently falling back.
- [ ] If it's a clear win with no accuracy regression → make CoreML the **default on macOS** (opt-out via
      `LUMEN_ONNX_EP=cpu`), and consider a managed-config toggle.
- [ ] Windows/Linux: evaluate DirectML / CUDA equivalents later (macOS is the priority surface).

## Acceptance
- [ ] On-device: embedding worker keeps real time under CoreML; live speaker-ID latency within ~1–2s.
- [ ] Identity invariants unchanged (same-voice ≥ 0.45, different < 0.30) — regression-gated by the
      real-audio harness.
- [ ] Owner live verify.

## Status audit — 2026-08-19

- `**Landed:**` filled in with the commits that carry this ticket's implementation and are
  ancestors of `main`, so the `In Review` status is now backed by merged code rather than by
  assertion. Status left at `In Review` because the ticket still records an outstanding
  review or owner-verification step.
