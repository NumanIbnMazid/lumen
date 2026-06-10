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

Cross-session voice matching uses two independent signals:

1. **Speechmatics enrollment + wire-label echo (primary cross-session path)**.
   At `StartRecognition`, Lumen ships every voice profile that has at least one stored
   `voice_profile_identifier` as a `speakers` entry with the opaque label
   `lumen-{profile_id}` (built by `build_speechmatics_enrollments`). When Speechmatics
   biometrically matches a cluster against an enrolled voice, the word stream tags that
   cluster's words with the wire label and `SpeakersResult` echoes the label too. This
   is the only signal that reliably crosses sessions (per-session
   `speaker_identifiers` rarely match exactly across sessions).

2. **`SpeakersResult` identifier overlap (within-session strengthening)**. Independent
   of the wire-label echo, `evaluate_print_overlap_match` tallies how many of this
   session's prints overlap each stored profile. Auto-naming only fires when overlap ≥
   **3** prints on a new cluster, overlap ratio ≥ 45%, the best profile beats the
   runner-up by ≥ 2 prints, and Jaccard similarity with stored enrollment ≥ 0.35.
   Wire-label echo on **user-established** profiles (renamed or named in a prior
   session) is trusted when ≥ 1 print was shipped on enrollment — cross-session
   prints never overlap, so overlap gates do not apply. Auto-established profiles
   with ≥ 3 stored prints trust the wire echo on the word stream; the
   `SpeakersResult` path still needs ≥ 2 session prints unless user-established.

The pieces that prevent the prior "everyone is X" collapse from re-emerging when
enrollment is shipped:

- The live buffer **never uses the wire label as a `speakers_by_label` key**.
  `LiveTranscriptBuffer::resolve_wire_label_to_internal` maps each wire label to a
  session-local diarization key (`L{n}` by default). If that enrolled voice is already
  linked to another cluster in this session, the wire label reuses that canonical
  cluster instead of allocating a fresh `L{n}` — preventing transient "Speaker N" rows
  when a known voice re-enters mid-meeting.
- Cross-cluster GUARD 1 (`apply_voice_profile_recognition_for_label`) still blocks
  attaching the same `voice_profile_id` to two *different* speakers when the match is
  likely a false positive. **Wire-label recognition** (`lumen-{pid}` echoes) redirects
  the duplicate cluster onto the canonical row via `merge_cluster_into_canonical_speaker`.
  **Print-overlap recognition** redirects only when pending identifier sets overlap
  strongly (Jaccard ≥ 0.5 or any shared print); otherwise the new cluster stays
  anonymous until the user confirms.
- `meeting_voice_profile_claimed_by_other_speaker` mirrors GUARD 1 on the disk side,
  so post-stop replay can't link a second meeting `speaker` row to the same profile.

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

- **Multi-print + ratio + margin confirmation** — auto-recognition needs ≥3 confirming
  overlapping prints on new clusters, a clear winner over the runner-up, and sufficient
  Jaccard similarity with stored enrollment. Similar-sounding speakers often share 1–2
  stray prints; three independent confirmations is the precision floor.
- **`speaker_sensitivity`** — mapped from **Settings → Transcription → Speaker match
  strictness** (default 0.82). Higher values make Speechmatics less eager to match enrolled
  voices.
- **Enrollment shipping** — user-established profiles ship with ≥ 1 print; auto-only
  profiles need ≥ 3 prints. User-established voices are prioritised when the
  50-print global cap is tight (~12 voices at 4 prints each).
- **Cross-cluster guard (GUARD 1)** — `LiveTranscriptBuffer::apply_voice_profile_recognition_for_label`
  handles profile collisions by source: wire-label matches merge into the canonical
  cluster; print-overlap matches merge only when identifier sets suggest the same voice;
  otherwise the new cluster stays anonymous so two distinct people never collapse under
  one name.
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
