# 0024 — Speaker Engine Rewrite

## Problem

Speaker detection/assignment is structurally buggy. The June 2026 feature audit
(`docs/audits/speaker-identification-feature-audit-2026-06-11.md`) and the
fixes that followed it kept finding the same root cause: speaker identity state
is scattered across four label-keyed maps inside `LiveTranscriptBuffer` that
can disagree —

- `speakers_by_label` (one person reachable under `S1` + `L1` + `M1` at once),
- `future_label_redirect`,
- `wire_label_to_internal`,
- `pending_identifiers_by_label`,

patched by guards (GUARD 0/1/2), fork heuristics, and consolidation passes
layered on top. Three parallel voice-print stores (RAM stash,
`speaker.pending_speechmatics_identifiers`, `voice_profile_identifier`) and a
RAM/SQLite divergence window during live capture multiply the failure modes.

Separately, the Speechmatics session config is biased toward over-detection:
`speaker_sensitivity` shipped raw from the 0.60–0.95 strictness slider
(vendor default is 0.5; higher = more new speakers), and `max_speakers` /
`prefer_current_speaker` were unused. Field symptom: 5 participants → 9–20
"Speaker N" rows; merged speakers resurrecting; the active talker appearing
one turn late.

## Goals

1. **Accuracy at the source** — calibrated `speaker_sensitivity`, a
   user-configurable `max_speakers` cap (default 10), and
   `prefer_current_speaker: true` to suppress false speaker switches.
2. **One source of truth** — a new `speaker_engine` module owns all live
   speaker identity. Every vendor label (`S{n}`, wire `lumen-{pid}`) resolves
   through one alias index to exactly one cluster. Merge/redirect/fork are
   alias re-pointing — ghost resurrection becomes impossible by construction.
3. **Identity lattice** — `Anonymous → AutoRecognized → Manual`. Identity only
   moves up; manual is terminal authority; the recognizer can never override
   a user decision. Prints always travel with merges.
4. **Learning loop** — manual rename/merge/line corrections feed enrollment
   (`voice_profile_identifier`) so the next session recognizes the corrected
   voice; recognition gates keep the audited thresholds.
5. **Stable UI** — speakers appear the moment they start talking (active
   partial counts as evidence); zero-evidence clusters stay hidden; existing
   "Speaker N" numbering and theming unchanged.

## Scope

Full rewrite: backend engine, DB speaker-table shape (v2, local materialized
view — `voice_profile` / `voice_profile_identifier` stay, they're
cloud-synced per brief 0014), transcript document `speakers[]` v2 with v1
reader compatibility (brief 0015), IPC v2 surface, and frontend rewiring.

### Phases

| Phase | Deliverable |
|-------|-------------|
| 0 | This brief + vendor config fixes (`max_speakers` setting, `prefer_current_speaker`, sensitivity remap) |
| 1 | `speaker_engine` module: `ClusterStore`, alias index, identity lattice, pure recognition gates; all existing regression tests ported |
| 2 | Live pipeline delegates to the engine; old maps/guards/fork/redirect code deleted |
| 3 | `speaker` table v2 + migration; transcript document v2 (+v1 reader); flush/replay rewrite |
| 4 | IPC v2 (`speakers_list`, `speaker_rename`, `speaker_merge`, `speaker_assign_voice`, `speaker_correct_lines`); frontend rewire |
| 5 | Scenario test suite, full check run, manual live checklist, rewrite `docs/utils/02-SPEAKER_IDENTIFICATION.md` |

## Non-goals

- Visual redesign of the speaker strip / pickers (kept as-is).
- Changes to `voice_profile` / `voice_profile_identifier` schema or sync.
- Client-side splitting of clusters the vendor already merged (vendor-bound,
  see audit SEV-7) — manual per-line correction remains the recovery path.
- Batch (post-meeting) re-transcription speaker flow.

## Invariants (enforced by construction)

1. One label → exactly one cluster (alias index); no duplicate rows per id.
2. One `voice_profile_id` → at most one cluster per session.
3. Manual identity is terminal; auto-recognition cannot demote or flip it.
4. Prints union on merge — never dropped, never refused for manual ops.
5. UI projection = clusters with evidence (segment | active partial | name |
   profile link).
6. Recognition gate thresholds (from the audited implementation):
   print-overlap auto-naming needs ≥3 overlapping prints, overlap ratio ≥0.45,
   runner-up margin ≥2, profile Jaccard ≥0.35; wire-echo trust requires
   user-confirmed (≥1 print) or auto-established (≥3 stored prints) profiles;
   recycled-label fork needs ≥2 disjoint prints on both sides.

## References

- `docs/utils/02-SPEAKER_IDENTIFICATION.md` (to be rewritten in Phase 5)
- `docs/audits/speaker-identification-feature-audit-2026-06-11.md`
- Speechmatics realtime diarization + speaker identification docs
  (`speaker_sensitivity`, `max_speakers`, `prefer_current_speaker`,
  `GetSpeakers`/`SpeakersResult`, 50-identifier session cap)
- Briefs 0010 (original feature), 0014/0015 (sync constraints), 0019
  (misidentification analysis)
