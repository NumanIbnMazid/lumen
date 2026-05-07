# 03 — Speaker Identification Guide

## Purpose

This guide explains how speaker identification works in Lumen, including vendor-specific behavior,
global data flow, UI behavior, and current limits.

## Capability matrix

- `Speechmatics` (realtime): native speaker diarization labels in stream (`S1`, `S2`, ...).
- `Whisper` (local): no native speaker identity in live decode; requires separate diarization/embedding.
- `Voxtral` (current realtime path): no reliable live speaker identity currently consumed by Lumen.

Conclusion: capture is vendor-specific, but Lumen unifies the result into a common speaker model.

## Global model

Lumen stores speaker identity in two levels:

1. `speaker` rows per meeting (`id`, `meeting_id`, `label`, `name`).
2. `transcript_segment.speaker_id` linking each segment to a speaker row.

Every transcript surface renders from the same normalized shape (`speaker_id` in transcript payloads),
so UI behavior is consistent regardless of backend source.

## Live path (Speechmatics)

1. Speechmatics stream runs with `diarization: "speaker"`.
2. For each final transcript packet:
   - read speaker label from word alternatives,
   - upsert `speaker` row by `(meeting_id, label)`,
   - assign `speaker_id` to inserted transcript segment.
3. Emit `transcript-segment` with `speaker_id`.
4. Emit `speaker-updated` for UI caches.

## Manual naming

Manual speaker naming is available in Session Transcript.

- Users rename a speaker label (`S1`) to a friendly name (for example, `Alice`).
- Lumen updates the `speaker.name` field via `assign_speaker_name`.
- `speaker-updated` event refreshes all open transcript views.

## UI behavior

- Speaker labels are visible in:
  - Pulse live transcript,
  - Session transcript,
  - Audio Playback transcript,
  - Overlay transcript.
- Speaker color is deterministic and tied to speaker identity.
- Named speakers display as the configured name; otherwise the vendor/system label is shown.

## Voice memory status

Current implementation now includes an initial cross-meeting memory path for Speechmatics:

- manual rename creates/links a `voice_profile`,
- Speechmatics `SpeakersResult` identifiers are persisted under that profile,
- future Speechmatics sessions preload enrolled identifiers so known voices are auto-labeled.

Cross-meeting automatic voice re-identification (true voice memory) requires additional enrollment and
embedding matching infrastructure for non-Speechmatics paths and is tracked as next phase work.

## Whisper/Voxtral memory path (current phase update)

For non-Speechmatics paths, Lumen now captures diarization-time speaker embeddings from sidecar
(`POST /diarize`) and performs Rust-side cosine matching against stored voice-profile embeddings:

- if similarity is above threshold, segment speakers are auto-linked to the matched profile,
- otherwise speaker remains anonymous and the embedding is stored for later enrollment when user renames.

When the user manually names that speaker, Lumen links/creates a `voice_profile` and promotes the cached
speaker embedding into `voice_embedding` so future sessions can auto-label that voice.

## Engineering rules for future changes

- Keep vendor extraction logic in backend-specific adapters.
- Keep persistence and UI contracts backend-agnostic (`speaker_id` is the shared key).
- Never let UI infer speaker identity from raw text order.
- Emit events for every speaker metadata change (`speaker-updated`) to avoid stale windows.
