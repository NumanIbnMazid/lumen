# Brief 0006 — Packaging + First-Run (Cross-Platform)

## Goal

Ship a single installer per platform (`.dmg` for macOS, `.msi` for Windows,
`.deb` + `.AppImage` for Linux) that contains everything Lumen needs at
runtime — including the Python sidecar — so end users **never touch Docker,
Python, or pip**. On first launch, a setup wizard downloads Whisper (and
optionally pyannote) models with a real progress bar and stores them in
`~/.lumen/models/`. Model size is configurable in Settings afterward.

## Scope

**In:**
- Bundle the FastAPI sidecar as a per-platform native executable via
  PyInstaller; auto-spawn it from the Tauri app via the sidecar feature
- GitHub Actions matrix building installers for macOS-arm64, macOS-x64,
  Windows-x64, Linux-x64
- First-run wizard: detect missing assets, model-size picker, HF token entry
  (optional), Anthropic-key entry (optional), streaming download progress
- Settings: "Whisper model" dropdown + "Re-download" button
- Cross-platform audio gating — mic-only on Win/Linux for now via
  `#[cfg(target_os = "...")]` modules; Mac keeps the SCK path from brief 0005

**Out (separate briefs):**
- Real Windows (WASAPI loopback) and Linux (PipeWire monitor) system-audio
  capture — separate brief once 0005 lands
- Code signing & notarization (Apple $99/yr, Windows EV cert) — operational,
  not architectural; doc only
- Auto-update infrastructure (Tauri Updater plugin) — defer to a later brief
- Rewriting the sidecar in pure Rust (whisper-rs + pyannote-onnx) — flagged
  as a follow-up; see "Future work"

## Architecture decisions

1. **Sidecar = PyInstaller `--onedir`** (not `--onefile`). One-file unpacks to
   `/tmp` on every launch — adds ~3 s startup per process and breaks model
   caching. One-dir produces a folder Tauri ships verbatim. PyInstaller spec
   collects `faster_whisper`, `pyannote.audio`, `torch`, `scipy`,
   `transformers`. Size budget: ~1.8 GB unpacked (torch dominates).

2. **Sidecar handoff** — declare in `tauri.conf.json`:
   ```json
   "bundle": { "externalBin": ["binaries/lumen-sidecar"] }
   ```
   Tauri appends the target triple at build time. Rust spawns it with
   `tauri_plugin_shell::ShellExt::sidecar("lumen-sidecar")` and tracks the
   child for clean shutdown on app exit. Replaces the current
   `.venv/bin/python3` launcher in the existing sidecar boot path.

3. **Model downloads happen in Rust, not in the sidecar.** `reqwest` streams
   from HuggingFace's CDN directly to `~/.lumen/models/`, emits a
   `model-download-progress` Tauri event every 250 ms. Keeps the sidecar
   stateless about provisioning and avoids forwarding SSE through two hops.
   Pyannote files require an `Authorization: Bearer <hf_token>` header;
   Whisper CTranslate2 weights are public.

4. **First-run gate** — new `Settings.first_run_complete: bool`. While
   `false`, `App.tsx` renders `<FirstRunWizard>` instead of `<MainApp>`. The
   wizard sets the flag only after the chosen Whisper model is on disk. HF
   token and Anthropic key entry are *optional* steps in the wizard but the
   wizard cannot be skipped entirely — minimum bar is one Whisper model
   downloaded.

5. **Model-size choices** in the wizard + Settings dropdown:
   `tiny` (75 MB) · `base` (145 MB) · `small` (480 MB) · `medium` (1.5 GB)
   · `large-v3` (3 GB). Each shows a one-line tradeoff blurb. Default
   selection: `small`. (Sizes shown are post-download disk footprint, not
   wire transfer.)

6. **Cross-platform audio** — split `audio/loopback.rs` into
   `loopback_mac.rs`, `loopback_win.rs`, `loopback_linux.rs`, all behind
   `#[cfg]`. Win/Linux start as silent stubs (mic-only recording works);
   real loopback for those is a later brief. Mic via `cpal` already runs on
   all three.

7. **CI matrix** — one workflow `release.yml` triggered on tags. Steps per
   target:
   1. Check out
   2. Set up Python + uv → `pyinstaller lumen-sidecar.spec` →
      upload artefact to `apps/desktop/src-tauri/binaries/`
   3. Set up Rust + Node + pnpm → `pnpm tauri build`
   4. Upload `.dmg` / `.msi` / `.deb` / `.AppImage` to the GitHub Release

   macOS needs both `macos-14` (arm64) and `macos-13` (x86_64) runners.

## Risks / open questions

- **Installer bloat** — torch is the heavyweight. `~/Lumen.dmg` ≈ 1.8–2.2 GB
  with PyInstaller. Mitigations: `pyinstaller --strip`, exclude unused torch
  ops via `--exclude-module`, ship CPU-only torch wheel. If still too large,
  the long-term answer is the Rust-port follow-up below.
- **Pyannote license gating** — users must accept the model agreements on
  HuggingFace before their token can download the weights. Wizard must
  surface a clickable link and a "Test token" button rather than failing
  silently with a 401.
- **Sidecar zombie processes** — if the Tauri app crashes, the spawned
  sidecar can leak. Use `Stdio::piped()` + a parent-death watchdog (Linux
  prctl, mac/win poll on parent PID).
- **PyInstaller + macOS gatekeeper** — unsigned binaries inside the `.app`
  bundle get quarantined. Either sign the sidecar binary as part of the
  build, or have the app `xattr -dr com.apple.quarantine` on its bundle path
  on first launch. Code signing solves it permanently — flagged for ops.
- **Model download interruption** — partial files must be detected and
  resumed (HTTP `Range` request) rather than re-downloading 1.5 GB from
  scratch. `reqwest` supports this; wizard UX needs a "Resume" affordance.

## Task list

1. PyInstaller spec for `lumen-sidecar`; verify on macOS-arm64 first
2. Tauri config: declare external binary; rewrite sidecar launch in Rust
   (`SidecarState::spawn` replaces the venv invocation)
3. Sidecar startup tweaks: read `LUMEN_MODEL_DIR` from env, exit when stdin
   closes (parent-death watchdog)
4. Rust IPC: `download_whisper_model(name)` and
   `download_pyannote_models(hf_token)` with `model-download-progress`
   events; HTTP `Range` resume support
5. Add `first_run_complete: bool` to `Settings`; gate `App.tsx` on it
6. React: `<FirstRunWizard>` — model picker, optional token entry, progress
   bars wired to the IPC events
7. Settings: Whisper model dropdown + "Re-download" button reusing the same
   IPC
8. `audio/loopback.rs` → cfg-gated mac/win/linux modules; win+linux are
   silent stubs returning empty samples
9. CI: `release.yml` matrix building installers per target; upload to
   GitHub Release
10. Smoke test on each OS: install → first-run wizard → record → transcript

## Future work spawned by this brief

- **Rust-port the sidecar.** Replace faster-whisper with [`whisper-rs`](https://crates.io/crates/whisper-rs)
  (whisper.cpp + Metal on Apple Silicon) and pyannote-audio with the published
  ONNX exports via [`ort`](https://crates.io/crates/ort). Drops the installer
  from ~2 GB to <100 MB and removes the entire Python toolchain. Tracked as
  brief 0007 if size ever becomes the dominant complaint.
- **Auto-update** via the Tauri Updater plugin once we're code-signed.
- **Win/Linux loopback** — separate brief; WASAPI loopback for Windows,
  PipeWire monitor enumeration for Linux, both surfaced through the same
  `Settings → Capture system audio` toggle as the macOS path.
