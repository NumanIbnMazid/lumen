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

- Brief 0009 Phase A+A.5: app redesign — window resized to 1280×800, sidebar navigation (Home / Sessions / Settings), BrowserRouter + react-router-dom v7 routing, CSS custom-property token system, three themes (Midnight / Eclipse / Daybreak) + system auto-resolve, ThemeProvider cross-window sync via `settings-changed` Tauri event, ThemePicker in Settings, SparkButton component
- Brief 0009 Phase B (Sessions library): SQLite migrations (started_at / ended_at / duration_ms columns, private_note table), MeetingRow + list/get/rename/delete IPC, useSessions hook, SessionsList page with live row / inline rename / two-click delete, SessionDetail page with Recap+Echo+Margins tabs, Echo tab reuses LiveTranscript, Home recent-sessions strip
- Brief 0009 Phase C (Pulse window): `Pulse.tsx` compact always-on-top floating window (340×130, frameless), waveform bar visualiser, Mute/Pause/Stop/Expand controls, `mute_audio` + `is_recording_muted` + `open_pulse_window` + `close_pulse_window` + `focus_main_window` IPC commands, mic-muted zeroing in audio mixer, `useRecording` opens/closes Pulse window automatically
- Brief 0009 Phase D (Margins): `PrivateNoteRow` + 4 DB methods, `ipc/margins.rs` (add/list/update/delete_note), `useMargins` hook, full `MarginsTab` in SessionDetail — compose area (⌘↵ to save), inline edit, delete with hover reveal; note anchors to live recording timestamp when session is active
- Brief 0009 Phase E (Live Echo): Rust heartbeat thread emits `recording-state` event at 100ms; `RecordingHandle` wrapped in `Arc` for thread access; `useRecording` replaced polling with `listen('recording-state')` — single emit, both main + Pulse windows update together
- Brief 0009 Phase F (Polish): deleted 7 legacy components (RecordingControls, SettingsModal, SpeakerNameModal, AudioLevelMeter, RecordingPlayer, SummaryView, useMeetingFlow); global keyboard shortcuts (⌘N spark, ⌘1/2/3 nav, ⌘,  settings); SparkButton 4 states (idle/recording/paused/stopping); LiveTranscript CSS token adoption + renamed to "Echo"; Pulse window glass styling via body.pulse-window CSS; stopped→idle auto-reset after 1.5s; Whisper language picker in Settings
- Playback + terminology phase: recording metadata now persists encrypted audio path in DB (`insert_recording`/`finish_recording` wired in start/stop flow), new IPC `get_meeting_playback_path` decrypts audio by meeting id for session playback; Session Detail adds `Playback` tab with native audio controls + optional synced transcript (hidden by default), transcript click-to-seek routes from Transcript tab to Playback at exact timestamp; user-facing terminology standardized in UI and README (`Sessions→Recordings`, `Spark→Record`, `Echo→Transcript`, `Margins→Notes`, `Recap→Summary`)
- Brief 0010 phase 1: speaker identification architecture documented (vendor-specific capture + global abstraction), live Speechmatics speaker labels persisted to `speaker`/`transcript_segment.speaker_id`, new `speaker-updated` event path, speaker labels rendered across Pulse/Session/Playback/Overlay transcripts, and manual speaker naming UI added in Session Transcript
- Brief 0010 phase 2 (start): Speechmatics voice-memory bootstrap added — manual speaker rename now links to a persistent `voice_profile`, Speechmatics `SpeakersResult` identifiers are stored (`voice_profile_identifier` migration), and known profiles are sent back in `StartRecognition` so recurring voices can auto-label by name in future sessions
- Brief 0010 phase 2B (in progress): sidecar diarization now returns per-speaker embeddings, Rust diarization pipeline performs cosine match against stored `voice_embedding` profiles for Whisper/Voxtral auto-labeling, unmatched speaker embeddings are cached for deferred enrollment, and manual speaker rename promotes cached embedding into persistent profile memory
- Brief 0010 phase 2B: speaker auto-match threshold is now user-configurable in Settings (`speakerMatchThreshold`) and used by Rust diarization matching logic
- Brief 0010 phase 2C: speaker provenance tracking added (`auto` / `manual` / `unknown`) with DB persistence (`speaker.match_source`) and visible status badges in Session Transcript speaker chips
- Brief 0010 phase 2C+: provenance badges are now shown consistently across transcript surfaces (Session, Pulse, Overlay, and Playback via LiveTranscript)
- Brief 0010 phase 2D: in-transcript speaker controls added — one-click auto-match confirmation and sentence-range speaker correction (with manual provenance) from Session/Playback transcript lines
- Brief 0010 phase 2D+: correction loop improved — sentence actions now support unassign/reset, Session speaker chips include confirm shortcut for auto matches, and transcript refresh reacts to `speaker-updated` to immediately reflect reassignment
- Brief 0010 phase 2E: speaker assignment audit metadata added on transcript segments (`speaker_updated_at`, `speaker_update_reason`) with reasoned writes for live assignment, diarization overlap, manual assign, and manual reset paths
- Brief 0010 phase 2E+: transcript speaker badges now show audit tooltips (source + timestamp) derived from sentence-level assignment metadata
- Brief 0010 UI polish: transcript metadata tokens (status/correct labels) collapsed into tooltips; transcript lines now show only speaker name/label while preserving correction via speaker-name click and tooltip guidance
- Brief 0011 (perf): long-session responsiveness — two-phase `stop_recording` (capture join returns immediately; AES encrypt + DB finalize run on a worker thread, emitting `recording-finalized`); background playback decrypt + in-process cache (emits `playback-ready`); adaptive transcript polling (500ms while active, 5s when idle, suspended when hidden); dependency-free transcript virtualizer for sessions with > 200 sentences (Pulse, Echo, Session Transcript, Audio Playback). Eliminates the multi-second freezes on Stop and on opening Audio Playback / Transcript for long recordings.
- Brief 0011 (fix): chapter markers no longer cluster at the start of the seek bar on 30+ min sessions. Extracted `buildChapterMarkers` into a unit-tested helper that emits one marker per sentence (no downsampling — every chapter is rendered and labelled with its sentence text), requires the latest timestamp to reach ≥60% of the audio before trusting real timings, and falls through to a per-sentence synthetic timeline when timestamps are degenerate. Each marker now has a 14×18px transparent hit area wrapping a slim 2×12px pip, so dense long sessions stay tappable; click also plays the audio (`seek(ms)` instead of the previous no-op `seek(ms, false)`). Styling uses Lumen tokens so the strip remains legible on midnight and daybreak.
- Brief 0012 (perf, Windows): restored UI responsiveness during long live recordings. Live transcript inserts no longer rebuild the meeting FTS row per segment — `insert_transcript_segment_streaming` / `insert_speaker_streaming` defer the O(N) `group_concat` rebuild until the stop-finalize thread calls `refresh_meeting_search` exactly once. `useTranscript`'s safety-net poll switched from a full-table read to an incremental `get_transcript_segments_since` query, cutting per-poll DB lock hold time from O(N) to O(new rows since cursor) across all three windows (main, Pulse, transcript overlay). Speaker-updated events now go through the same delta query so in-place speaker assignments still surface in the UI without a full re-fetch.
- Theming hardening: fixed the "daybreak resets to a dark canvas on app reopen" bug — `ThemeProvider` now hydrates the persisted `Settings.theme` via `get_settings` on mount in every webview (Main, Pulse, overlay) instead of only listening for `settings-changed` (which never fires on boot). Added regression tests pinning the contract. Refactored the dark-only Tailwind colour utilities (`bg-rose-500/15 text-rose-300`, `bg-white/[0.06]`, `bg-black/40`, `border-white/10 border-t-indigo-400`, …) across the high-traffic surfaces (`SessionsList`, `SessionDetail`, `TrashList`, `Pulse`, `LiveTranscript`, `TranscriptOverlay`, `SparkButton`, `SessionRecapTab`, `SummaryTemplateManagerModal`, `VoicesLibrary`, `Home`, `Settings`, `AboutPanel`, `HelpDiagnosticsPanel`, `RecapTemplatePicker`, `AppErrorBoundary`) into a small set of theme-aware utility classes (`lumen-pill-{live|warn|success|info|neutral}`, `lumen-interactive-hover`, `lumen-danger-hover`, `lumen-spinner`) driven by new per-theme tokens in `themes.css`. The "Interrupted" session badge is now readable on daybreak (was previously near-invisible amber-on-cream). Codified the rule that every UI change must work on all three themes in `docs/guides/02-ENGINEERING_BEST_PRACTICES.md` §6.1 and the `lumen-theming` Cursor rule.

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

### Claude Resume Session
claude --resume 249d1a7d-c5f5-4348-83c4-023c943bfc54
