# Brief 0007 — Live Transcription via whisper-rs (Phase 2b)

## Goal

Move the **live-transcription hot path** out of the Python sidecar and into
the Rust process via [`whisper-rs`](https://crates.io/crates/whisper-rs)
(whisper.cpp bindings) with Metal acceleration on Apple Silicon. Outcome:
~3–5× faster per-chunk inference, no HTTP hop per chunk, ability to drop the
1.5 GB-of-torch dependency from the sidecar bundle.

The Python sidecar stays — it still owns diarization + summarization (which
genuinely need PyTorch + Anthropic SDK). It just stops being on the hot path.

## Scope

**In:**
- `whisper-rs` integration in a new `apps/desktop/src-tauri/src/asr/` module.
- Replace `transcribe_samples()` in `transcription/mod.rs` (currently a
  blocking HTTP POST to the sidecar) with an in-process Whisper call.
- Switch the model picker + downloader to **GGML / GGUF** format from
  [`ggerganov/whisper.cpp`](https://huggingface.co/ggerganov/whisper.cpp),
  with quantized variants (`q5_0` default — best size/quality trade-off).
- Remove the `download_whisper_model` IPC's dependency on CT2 layout; the
  GGML path is single-file, so the downloader simplifies.
- Sidecar Dockerfile + PyInstaller spec drop `faster-whisper`, `CTranslate2`,
  and the `transcribe.py` route. Estimated bundle shrinkage: 762 MB → ~400 MB.
- Per-platform build flags: Metal on macOS, CPU/CUDA on Linux/Win (Vulkan
  optional later). cfg-gated in `Cargo.toml` features.

**Out (later or won't):**
- Voxtral comparison — separate evaluation brief once whisper-rs is in.
- Word-level streaming partial outputs (the prerequisite ground for sub-500ms
  latency). Possible follow-up; today's chunked approach works fine on top of
  whisper-rs and gives the immediate quality + speed win.
- Removing the `/transcribe` Python endpoint code from the sidecar source —
  leave it for one more cycle as a back-out option; flip the call sites first,
  delete it in a follow-up brief once we've shipped on whisper-rs.
- Windows/Linux CUDA acceleration. Default to CPU on those platforms;
  CUDA build is a feature flag a brave user can enable.

## Architecture decisions

1. **Crate**: `whisper-rs ^0.13` (or latest stable). Pinned with the
   `metal` feature on macOS targets; default features only on others. Vendors
   whisper.cpp via git submodule and builds it via CMake on first compile —
   adds ~30 s to a fresh `cargo build`, cached after that.

2. **Model format change**: GGML (`.bin`) instead of CTranslate2.
   - URL pattern: `https://huggingface.co/ggerganov/whisper.cpp/resolve/main/<file>`
   - Single-file download per model — much simpler than CT2's
     `model.bin` + `config.json` + `tokenizer.json` + `vocabulary.*`.
   - Per-model best quantization variant (verified against the actual files
     in `ggerganov/whisper.cpp` — naming isn't uniform):
     - `tiny`     → `ggml-tiny-q5_1.bin`     (~31 MB)
     - `base`     → `ggml-base-q5_1.bin`     (~57 MB)
     - `small`    → `ggml-small-q5_1.bin`    (~181 MB)
     - `medium`   → `ggml-medium-q5_0.bin`   (~514 MB)
     - `large-v3` → `ggml-large-v3-q5_0.bin` (~1.0 GB)
   - Note `large-v3` has no q8_0 variant — the only quality step up is fp16
     (3 GB). If q5_0 quality regresses on Bengali, the fallback is fp16.
   - Stored at `<LUMEN_MODEL_DIR>/<name>/<file>`. Settings file still holds
     the same short name (`tiny`/…/`large-v3`); the Rust resolver maps short
     name → on-disk filename via a static table.

3. **Whisper context lifecycle**: one `Arc<Mutex<WhisperContext>>` per loaded
   model, cached in a `dashmap::DashMap<String, Arc<…>>` keyed by short
   name. Switching models is cheap once both are loaded; mirrors the
   sidecar's per-name dict cache from brief 0006 task 9.

4. **Threading**: keep the existing background-thread chunk loop in
   `transcription/mod.rs`. The HTTP-blocking call inside it is replaced
   with `WhisperState::full(params, samples)` — also blocking, but executed
   in-process (no socket roundtrip, no JSON serialize). The same
   `transcript-segment` Tauri event protocol is preserved end-to-end so the
   React side needs no changes.

5. **Resampling**: Whisper expects 16 kHz mono Float32. Mic captures at
   native rate (typically 48 kHz mono i16). Today scipy does this in the
   sidecar; we'll do it in Rust via the [`rubato`](https://crates.io/crates/rubato)
   crate (sinc resampler, ~6× faster than scipy on the same chunk).

6. **VAD-driven chunking — investigated, deferred.** whisper.cpp ships
   Silero VAD which can mark utterance boundaries. Cleaner output than the
   current 1.5 s fixed-window approach. Worth it but not required for the
   speed/quality win. Tracked as a follow-up; do NOT couple it to this brief.

7. **Sidecar trim**: keep `lumen_ai/api/transcribe.py` source as-is for the
   commit that flips the live path (so we can A/B), but stop including it in
   the included `router` and stop downloading faster-whisper at sidecar
   start. PyInstaller spec drops `faster_whisper`, `torch.utils.tensorboard`,
   and the unused submodules — should pull bundle size meaningfully under
   500 MB. Sidecar still imports torch (pyannote needs it), so we don't get
   the full Rust-port-of-everything win until we also onnx-port pyannote
   (separate brief 0008?).

## Default model + hardware-tier UX

**Default stays `small-q5_1`** — safe everywhere. Picking `large-v3` by
default would be wrong on an 8 GB M1 Air, an Intel Mac, or any
Windows/Linux box without CUDA.

**Model picker shows a hardware-tier badge per row** (computed in React from
a new `system_info()` Tauri command returning `{ os, arch, ram_gb, has_metal }`):

| Hardware tier             | small | medium | large-v3 |
|---------------------------|:-----:|:------:|:--------:|
| Apple Silicon, 16+ GB     | ✅    | ✅     | ✅       |
| Apple Silicon, 8 GB       | ✅    | ⚠️     | ⚠️       |
| Intel Mac (no Metal)      | ✅    | ⚠️     | ❌       |
| Win/Linux CPU only        | ✅    | ⚠️     | ❌       |
| Win/Linux CUDA            | ✅    | ✅     | ✅       |

`⚠️` means "works but slow / tight on RAM" — kept enabled, with a tooltip.
`❌` disables the option in the picker entirely (offline benchmark suggests
RTF > 1, i.e. would lag realtime).

The first-run wizard surfaces a one-line hint: *"Detected Apple M5 Pro with
24 GB RAM. `large-v3-q5_0` runs comfortably here (best Bengali / accent
quality)."* — but **never auto-picks** beyond the safe `small` default.

Spike (task 1) confirmed the M-series ceiling: tiny-q5_1 hits 21 ms per
1.5 s chunk (RTF 0.014). Extrapolating, large-v3-q5_0 lands around
150–300 ms per chunk on M-series — well under realtime — but on Intel Macs
without Metal, large-v3 is genuinely unusable for live captions. The badge
table reflects that asymmetry.

## Risks / open questions

- **Metal availability check**: `whisper-rs` panics or silently falls back to
  CPU when Metal isn't available. Need to log which device was actually
  selected and surface it in Settings ("ASR device: Metal (M-series GPU)" /
  "CPU (no Metal available)"). Helps debug perf reports.
- **Quantized model quality regression**: q5_0 is the sweet spot per
  whisper.cpp benchmarks (~0.5 % WER over fp16) but worth a one-meeting A/B
  before declaring victory. If quality regresses on Bengali specifically,
  fall back to q8_0 for `medium`/`large-v3` (still much smaller than CT2).
- **Cross-platform CMake build**: CI runners need `cmake` + a C++ compiler.
  Already required for cargo on most boxes; document in CONTRIBUTING.
- **Existing CT2 downloads become orphans**: same migration cost as the
  layout switch in brief 0006 — users get re-asked to download once. Add a
  one-line cleanup in the new downloader that `rm -rf`s the old CT2 files
  if the GGML file isn't present yet.
- **whisper.cpp's GPL-vs-MIT story**: it's MIT — confirmed safe to bundle.
- **Concurrent transcribe + diarize**: today they don't overlap (diarize
  runs post-recording). Future change to concurrent diarize-while-recording
  would need to think about whisper-rs and pyannote contending for the same
  GPU. Out of scope for this brief.

## Task list

1. **Spike** (throwaway): add `whisper-rs` to a new
   `spikes/whisper_rs_metal/` standalone Cargo project; load `ggml-tiny-q5_0.bin`,
   transcribe a 10-second WAV, print device used + ms-per-chunk. Validate
   Metal is actually engaged on Apple Silicon before committing to the
   integration.
2. Add `whisper-rs` and `rubato` to `apps/desktop/src-tauri/Cargo.toml`
   with cfg-gated features (`metal` on macOS).
3. New `asr/` module: `WhisperBackend` struct holding the `DashMap` cache,
   `transcribe(samples_i16, native_rate, language, model) -> Vec<Segment>`
   method that resamples + invokes whisper-rs.
4. Replace the body of `transcription/mod.rs::transcribe_samples` with a
   call into `WhisperBackend`. Delete the HTTP request code path.
5. Update `models/mod.rs::download_whisper_model` to fetch the GGML file
   from `ggerganov/whisper.cpp` instead of CT2 files.
6. Update `installed_whisper_models()` to check for the GGML file path.
7. Sidecar: remove `transcribe` from `api/__init__.py` router includes;
   strip `faster-whisper` from `pyproject.toml` deps and PyInstaller spec
   `_pkgs` list. Rebuild bundle, confirm size dropped.
8. Settings UI: surface "ASR device" line + hardware-tier badges in Settings
   and the wizard, read from a new `system_info()` IPC returning
   `{ os, arch, ram_gb, has_metal }`. Use [`sysinfo`](https://crates.io/crates/sysinfo)
   crate for the RAM probe; stdlib `cfg!()` + a runtime Metal-availability
   check for `has_metal`.
9. Smoke test on macOS-arm64: record a 30 s English + 30 s Bengali clip,
   compare against current state. Capture per-chunk latency before/after.

## Future work spawned by this brief

- **VAD-driven chunking**: emit one segment per detected utterance instead
  of one per fixed 1.5 s window. Better sentence boundaries, often <1 s
  latency for short utterances. Brief 0009.
- **Voxtral evaluation**: now that we have a clean `WhisperBackend` trait
  surface, A/B against a `VoxtralBackend` is a one-day swap. Brief 0010 if
  Bengali quality on `large-v3-q5_0` still isn't enough.
- **Pyannote → ONNX in Rust**: would let us drop torch entirely from the
  sidecar (final ~50 MB Python sidecar). Brief 0008.
- **Word-level streaming partials**: combined with VAD, gets us to
  <500 ms perceived latency. Brief 0011.
