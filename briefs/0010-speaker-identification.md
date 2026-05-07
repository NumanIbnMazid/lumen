# Brief 0010 — Speaker Identification (Live + Global)

## Goal

Ship a production speaker-identification experience across all transcript surfaces:

1. show speaker identity in every transcript window,
2. keep colorization consistent per speaker,
3. support manual speaker naming,
4. preserve naming information for future automatic labeling.

## Scope

### In scope (this phase)
- Global transcript model supports speaker ids in live and stored segments.
- Speechmatics live stream emits speaker labels and maps them to local `speaker` rows.
- UI shows speaker label/name in Pulse, Session Transcript, Audio Playback transcript, and Overlay.
- Manual speaker naming in Session Transcript updates DB and live UI.
- Documentation for capability matrix and architecture path.

### Out of scope (next phase)
- True cross-meeting voice-print matching for Whisper/Voxtral local paths.
- Voice profile management UI (merge/delete/retrain).
- End-to-end embedding enrollment for non-Speechmatics vendors.

## Vendor-specific vs global architecture

Speaker identification is **vendor capability-specific at capture time**, but should be delivered as a
**global app feature**.

- Speechmatics realtime: supports diarization + speaker labels in stream.
- Whisper local: no built-in speaker ID; requires separate diarization/embedding pipeline.
- Voxtral realtime: diarization support is not reliable in current realtime integration path.

Therefore:
- **Vendor adapter layer** extracts speaker hints if available.
- **Global persistence layer** stores speaker rows and segment `speaker_id`.
- **Global UI layer** renders speaker names/colors consistently regardless of backend.

## Implementation plan

1. Extend transcript event payloads with `speaker_id`.
2. Add DB helpers to fetch/upsert speakers by `(meeting_id, label)`.
3. In Speechmatics streaming path:
   - enable speaker diarization,
   - read speaker labels from token alternatives,
   - upsert speaker row,
   - assign speaker to emitted transcript segment.
4. Emit `speaker-updated` events for live additions and manual renames.
5. Add React `useSpeakers(meetingId)` hook.
6. Render speaker names in all transcript surfaces.
7. Add manual rename UI in Session Transcript.
8. Document architecture and current limitations.

## Risks

- Speechmatics speaker labels can fluctuate for short turns/noise (`UU` / rapid switches).
- Existing meetings without speaker assignments remain unlabeled until diarization or new streaming labels.
- Cross-vendor voice memory needs additional embedding infrastructure; defer to next phase.

## Future work

- Persist cross-meeting speaker identity via voice profiles + embedding match.
- Add configurable similarity threshold and confidence display.
- Backfill speaker tags for existing sessions with offline diarization jobs.
