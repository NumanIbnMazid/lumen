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

Cross-meeting voice memory works via `SpeakersResult` identifier matching, **not** vendor enrollment:

- manual rename creates/links a `voice_profile` and stashes the in-flight Speechmatics
  `speaker_identifiers` for that diarization cluster under `voice_profile_identifier`,
- subsequent sessions read `SpeakersResult` events and call
  `strongest_voice_profile_match_for_speechmatics_identifiers` — auto-naming only fires when
  the cluster's prints overlap a stored profile by **at least
  `MIN_PRINTS_FOR_AUTO_RECOGNITION` (currently 2)** distinct voice-prints. Single-print
  matches are kept as a strengthening signal but never drive UI naming on their own,
- Lumen no longer ships a `speakers` enrollment payload to Speechmatics. Earlier builds did,
  but Speechmatics' biometric matcher periodically false-positive-matched two or three
  distinct voices to the same enrollment, so the word stream tagged every false match with
  the same label and collapsed those voices into one speaker row ("everyone is X").

## Whisper/Voxtral memory path (current phase update)

For non-Speechmatics paths, Lumen now captures diarization-time speaker embeddings from sidecar
(`POST /diarize`) and performs Rust-side cosine matching against stored voice-profile embeddings:

- if similarity is above threshold, segment speakers are auto-linked to the matched profile,
- otherwise speaker remains anonymous and the embedding is stored for later enrollment when user renames.

When the user manually names that speaker, Lumen links/creates a `voice_profile` and promotes the cached
speaker embedding into `voice_embedding` so future sessions can auto-label that voice.

## Avoiding "everyone is X" collapse

With enrollment removed, the word stream returns only `S1`, `S2`, … — Speechmatics never
replaces those with an enrollment label. The remaining guards layer on top:

- **Multi-print confirmation** — auto-recognition needs ≥2 confirming Speechmatics
  voice-prints (`MIN_PRINTS_FOR_AUTO_RECOGNITION`). A single accidental print collision is
  the noise-floor failure mode; two or more is strong evidence.
- **Cross-cluster guard (GUARD 1)** — `LiveTranscriptBuffer::apply_voice_profile_recognition_for_label`
  refuses to attach a `voice_profile_id` to a cluster when *any* other cluster in the
  session is already linked to it (whether by automatic recognition, manual rename, or
  per-line correction). The first cluster wins; the others stay anonymous until the user
  confirms.
- **Disjoint-merge refusal** — `merge_pending_identifiers_for_label` refuses to merge
  identifier sets that share zero prints with the existing stash for the same label. This
  guards against Speechmatics ever recycling an `S{n}` label for a different voice mid-session.
- **DB-side mirror** — `meeting_voice_profile_claimed_by_other_speaker` mirrors GUARD 1 in
  `persist_speakers_result_db` so the same constraint holds after the live buffer has
  flushed to SQLite, even when the first cluster's `match_source` is anything other than
  `voice_library`.
- **Manual-rename buffer propagation** — `assign_speaker_name` calls
  `apply_voice_profile_link_in_buffer` so the in-memory speaker row carries the same
  `voice_profile_id` as the SQLite row. Without this, GUARD 1 couldn't see manual
  attachments and a second cluster could still be auto-attributed to the same profile.

## What no client-side fix can repair

Speechmatics performs diarization clustering **server-side**. When the vendor groups
multiple physically distinct voices into one `S{n}` cluster, every word in that cluster
arrives tagged with the same label and we have no signal to split them. The symptom is
**one speaker badge covering speech from multiple people** — and unlike the auto-naming
collisions above, no amount of client-side gating can split a cluster the vendor already
merged.

When this happens, the recovery path is the user-driven UI:

- **Per-line correction** (transcript line badge ▾ menu) reassigns a single line to a
  different speaker or voice library profile.
- **Speakers strip reassign** moves a whole diarization cluster.

If the issue is severe (large meetings, many similar voices), the structural fix is on
the vendor side — better diarization, longer warm-up, or a different ASR backend.

## Engineering rules for future changes

- Keep vendor extraction logic in backend-specific adapters.
- Keep persistence and UI contracts backend-agnostic (`speaker_id` is the shared key).
- Never let UI infer speaker identity from raw text order.
- Emit events for every speaker metadata change (`speaker-updated`) to avoid stale windows.
