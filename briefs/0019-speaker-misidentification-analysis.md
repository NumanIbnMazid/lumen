# Brief 0019 — Speaker misidentification regression: analysis

> **Status:** Analysis only — no code fix applied this session.
> **Owner:** Numan Ibn Mazid
> **Tracks:** ASR / SYNC

## Symptom

After landing the `refactor/local-first-cleanup` branch (briefs 0017 +
0018), the user reported: *different people are sometimes recognised
as the same speaker. Previously it was working fine.*

## What changed on the branch that could affect this

The speaker identification *code path* itself was not modified. The two
relevant changes were structural:

1. **Phase 2 (commit `c1a85f0`)** — Added a `UNIQUE(meeting_id, label)`
   constraint to `speaker`, plus the v30 → v31 dedupe migration that
   collapses any pre-existing duplicate `(meeting_id, label)` rows
   into one canonical row.
2. **Phase 3 (commit `775d624`)** — The schema reset. On first launch
   of the new build, the existing user DB is backed up to
   `<path>.legacy-<unix-ts>.sqlite.bak` and recreated empty from the
   consolidated SCHEMA. **The voice library — `voice_profile` rows and
   the `voice_profile_identifier` rows that carry Speechmatics's
   per-voice enrollment ids — is wiped on the live DB.**

## Most likely root cause

The schema reset wiped the user's enrolled Speechmatics identifiers.
Within a single meeting, Speechmatics's diarization clusters voices on
its own — its cluster ids ("S1", "S2", …) are usually stable for the
length of a session, but its **biometric matcher can confuse similar
voices when no enrollment hint is provided**. Before the reset, every
session benefited from cross-session enrollment data
(`voice_profile_identifier` rows) that nudged the matcher toward the
right person. After the reset there's nothing to anchor against;
distinct people who sound alike can land in the same cluster.

Put differently: this is a **Speechmatics-level diarization mistake
made more visible by the local data loss**, not a code regression in
our paths.

## Secondary contributor

The v31 dedupe migration may have over-merged a small number of
pre-existing rows in edge cases. Within one meeting, if Speechmatics
ever attached the same `label` (e.g. `S1`) to two genuinely distinct
voice clusters across a long session — which it normally doesn't but
can on hard audio — the dedupe block kept the earliest-created row
and re-pointed every transcript_segment.speaker_id to it. The
resulting on-disk state has both voices attributed to one row.

This is an irreversible flatten for any meeting that ran through the
migration; the .legacy backup is the only path to the pre-migration
state.

## What does NOT match the symptom

- **No race in `insert_speaker_streaming_inner`.** With the new UNIQUE
  index, a colliding INSERT returns the existing canonical row id
  (verified by `insert_speaker_streaming_does_not_create_duplicates`).
- **No bug in `LiveTranscriptBuffer.push_final_segment`.** Different
  Speechmatics labels create different in-memory speaker entries; same
  labels share one entry. That part is unchanged from main.
- **No bug in `apply_voice_profile_recognition_for_label`.** Only the
  label-keyed map entry is mutated; other entries are untouched.

The code paths are correct given the design choice that `(meeting_id,
label)` is the identity key.

## Mitigations available today

- **Re-enrol speakers in Settings → Voices.** Recreate the
  `voice_profile` rows the user previously had. After the next session
  with each person, Speechmatics will start echoing the enrolled label
  back and matching will tighten again.
- **Manual reassignment.** The existing `reassign_meeting_speaker` IPC
  + the per-sentence speaker picker in the Transcript tab can split
  any wrongly-merged speaker into the correct attribution on a
  per-segment basis.

## Possible code paths to harden (deferred)

If after a few sessions the matcher is still wrong, the next code-level
mitigations would be:

1. **Disambiguate clusters when SpeakersResult identifiers diverge.**
   If two `SpeakersResult` emissions for the same label carry
   substantially different `speaker_identifiers` (the biometric voice
   signature), our code currently merges them under one row. We could
   instead split the label into `S1` and `S1.2` at the live buffer
   layer.
2. **Cosine-similarity hint at recognition time.** The deprecated
   `voice_embedding` table held diarization embeddings that were used
   for cosine matching before the pyannote sidecar was removed. Even
   though the sidecar is gone, we could reintroduce a lightweight
   client-side similarity check using Speechmatics's own
   `speaker_identifiers` as the feature vector (they're not actual
   embeddings but they encode enough biometric information that
   distance metrics on them are meaningful).
3. **UI affordance to *split* a wrongly-merged speaker.** Mirror the
   existing "merge two speakers" path with a "split this speaker's
   utterances into two by time range" action.

None of these are small changes. They warrant their own brief if the
user pushes back on the data-side mitigations first.

## What landed in this session

Nothing for this regression specifically — the analysis above is the
deliverable. The other tasks the user requested (kill dead-code
warnings, continue deferred items) ship in separate commits
(`040adca` and following).
