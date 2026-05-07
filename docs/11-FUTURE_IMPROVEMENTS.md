# 12 — Future Improvements

Deferred features and known limitations that are **not** on the active roadmap.  
Each entry records what was tried, why it was deferred, and what a future implementer needs to investigate.

---

## Transcription Language Selection

**Status:** Deferred — language picker removed from Settings UI. Both backends hard-code `language = "auto"`.

### What was tried

A language dropdown (auto / English / Bengali / Hindi / Spanish / …) was wired into Settings and passed as the `language` parameter to both backends at recording start.

- **Whisper** — the `language` parameter works correctly. Whisper's multilingual models (small, medium, large-v3) can transcribe most listed languages.  The `LanguageQualityNote` component (removed) warned when a small model was paired with a low-resource language.

- **Voxtral (Mistral AI)** — passing `language: "bn"` (Bengali) to the `/v1/audio/transcriptions` endpoint did not produce Bengali output; the model returned Hindi instead. `"language"` in the JSON response was always `null`, and the Mistral docs do not publish a definitive supported-language list for Voxtral.

### Why it was removed

Exposing a language option that silently produces wrong output is worse than not exposing it.  Auto-detect works acceptably for English.

### What a future implementer needs to do

1. **Confirm Voxtral language support.** Check the Mistral documentation or API changelog for the list of language codes actually supported by `voxtral-mini-latest`. Bengali (`bn`) may simply not be supported; the fallback is likely the closest high-resource language (Hindi in this case).

2. **Re-add the picker for Whisper only** if Voxtral cannot be fixed.  The Rust-side `language` parameter thread and all IPC plumbing still exist — the only change needed is uncommenting the `<select>` in `SettingsModal.tsx` (currently replaced with a comment) and restoring the `LanguageQualityNote` component for Whisper.

3. **Re-add the picker for Voxtral** once confirmed language codes are known. Use the `form.text("language", lang)` call already present in `asr/mod.rs → VoxtralBackend::transcribe`.

4. **Bengali specifically:** Voxtral may require the ISO 639-1 code `"bn"` or the BCP-47 tag `"bn-BD"` / `"bn-IN"`. Try both. If neither works, file an issue with Mistral AI — Bengali is a top-5 language by speaker count and a core use-case for this app (see `08-ROADMAP.md § strategic principles`).

### Related files

| File | What to change |
|---|---|
| `apps/desktop/src/components/SettingsModal.tsx` | Restore `<select>` for language and `LanguageQualityNote` |
| `apps/desktop/src/hooks/useSettings.ts` | `transcriptionLanguage` field already present |
| `apps/desktop/src-tauri/src/asr/mod.rs` | `VoxtralBackend::transcribe` — `language` param already forwarded |
| `apps/desktop/src-tauri/src/ipc/settings.rs` | `transcription_language` field already persisted |

---

## Speechmatics Mixed-Language / Code-Switching

**Status:** Deferred — single-language mode only in the real-time API.

### What was tried

Speechmatics batch transcription API supports `language_identification_config` with a `targets` list to enable code-switching between languages (e.g. Bengali + English in the same audio stream). We added this field to the `StartRecognition` message in the real-time streaming API.

**Result:** The real-time endpoint rejected the config with `"additional config language_identification_config is not allowed"`. The feature is batch-API-only.

### Current behaviour

Speechmatics uses a single primary language (defaulting to `"en"` when the setting is `"auto"` or unset). If the user has a non-English language saved, that language alone is transcribed — English words mixed in are dropped.

### What a future implementer needs to do

1. **Check Speechmatics RT API changelog** for when `language_identification_config` (or an equivalent) is added to the real-time endpoint. Their batch API already supports it; RT parity is likely coming.

2. **Alternative — Speechmatics "global" language code**: Speechmatics may offer a special language code (e.g. `"gl"` or `"auto"`) for the real-time API that enables language-agnostic transcription. Check their latest real-time API reference.

3. **Alternative — dual-stream approach**: Run two parallel Speechmatics connections (one `"en"`, one `"bn"`), merge segments by timestamp, deduplicate. Expensive but works today.

4. **When the RT API supports it**, re-add the `language_identification_config` block inside `stream_loop()` in `apps/desktop/src-tauri/src/transcription/speechmatics.rs`, controlled by the same `primary != "en"` guard that was removed.

---

## Speaker Diarization (Multi-speaker attribution)

**Status:** Planned for v2. Blocked on HuggingFace pyannote model download + Python sidecar.

See `08-ROADMAP.md` for timeline.

---
