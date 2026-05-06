# Completed: 

- Phase 3
- Live transcript groups whisper chunks into sentences, with stable per-speaker colors (TODO #4)
- Overlay window no longer pinned always-on-top — behaves like a normal window (TODO #5)
- Stop button: immediate "Stopping…" UI + reentrancy guard so it works on the first click (TODO #6)
- Whisper model bumped to `small`, `condition_on_previous_text=False` for short-chunk live mode, language picker in Settings (Auto/EN/BN/HI/ES/FR/DE/JA/ZH/AR/PT/RU) wired through to `start_transcription` (TODO #4 + #5 from second batch)
- Brief 0006 task 1: PyInstaller spec + build script for the sidecar; verified 762 MB onedir bundle on macOS-arm64, `/health` 200, torch+faster-whisper load cleanly
- Brief 0006 task 2: `launch_sidecar` in main.rs prefers the bundled binary (env override → exe-sibling → dev `dist/`) and falls back to the venv-Python path
- Brief 0006 task 3: parent-death watchdog — Rust pipes child stdin (never written), sidecar's `_watch_parent_stdin` thread exits on EOF; verified clean close (0.00s) and SIGKILL parent (0.10s); `LUMEN_MODEL_DIR` now also routes pyannote/HF cache into the same dir
- Brief 0006 tasks 4-6 + 14: sidecar per-model cache (`tiny`…`large-v3` switchable per request); Rust `download_whisper_model` IPC streams from HuggingFace with `model-download-progress` events + HTTP Range resume; Settings has Whisper Model picker + per-model language quality warning; FirstRunWizard gates the app until at least one model is on disk; Record button locked + amber notice when selected model isn't downloaded

- Brief 0007 tasks 2-5: whisper-rs dep (Metal on macOS), `asr/` module with `WhisperBackend` + GGML model resolver + linear resampler; live transcription path replaced with in-process Metal-accelerated inference; downloader switched from CT2 (Systran/faster-whisper-*) to single GGML binary (ggerganov/whisper.cpp)

- Brief 0008: Voxtral (Mistral AI) transcription backend — `TranscriptionBackend` trait in `asr/`; `WhisperBackend` and new `VoxtralBackend` both implement it; backend selected at recording start from Settings; Settings → Transcription Backend picker + Mistral API Key field added

## TODO Items:

1. Enable users to ask questions or chat during live meetings, ensuring active participation and real-time interaction.
2. Provide real-time recommendations while the primary speaker is presenting—for example, suggesting improved phrasing or alternative ways to communicate key points.
3. Maintain a dedicated section to store and review all recommendations for future reference.
4. There should have a option to choose the input device to that will be recorder like - microphone.
5. Capture system audio in addition to mic so meeting participants' voices are transcribed too (Phase 1b — needs ScreenCaptureKit).
6. ~~Check transcription quality with Voxtral (Mistral AI – 2026)~~ — shipped in brief 0008
7. Allow application icon to hide from dock or taskbar.

## Useful Commands

### Decrypt Audio

$ apps/sidecar/.venv/bin/python scripts/decrypt-recording.py ~/.lumen/recordings/55f92c5b-5647-47d4-bf7a-98b8200db9d6/1778013457.wav.enc

### Run App

$ ./scripts/start.sh
