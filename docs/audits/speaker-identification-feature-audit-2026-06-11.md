# Audit: Speaker identification & live transcription (feature pass)

**Scope slug:** speaker-identification
**Kind:** feature audit
**Date:** 2026-06-11
**Revision:** r1
**Base:** `feat/speaker-identification-v2` @ 58a642a
**Scope:** feature inventory on `feat/speaker-identification-v2` (not a single-PR diff)
**Auditor:** agent (fix pass applied in the same branch — see "Fix notes" under each finding)
**Supersedes:** _none_
**Superseded by:** _none yet_
**Related plans:** _none (audit + fix landed in one pass)_

## Audit scope & intent

End-to-end speaker identity for live capture: Speechmatics adapter
(`apps/desktop/src-tauri/src/transcription/speechmatics.rs` — wire-label
enrollment, `SpeakersResult` handling, partial/final speaker resolution), the
in-memory session model (`live_transcript_buffer.rs` — cluster rows, wire-label
map, identifier stash, fork/merge/redirect), persistence
(`db/mod.rs` speaker tables + `db/transcript_document.rs` flush,
`ipc/pipeline.rs` `get_speakers` / assignment commands), and the React surfaces
(`useSpeakers`, `speakerDisplay`, `SpeakerManagementPanel`, quick pickers).
Audited against `docs/utils/02-SPEAKER_IDENTIFICATION.md`.

Reported field failure: a 5-participant meeting produced ~20 speaker rows;
already-named voices intermittently spawned a fresh "Speaker N" that was then
auto-reassigned to the known person.

## Verdict

**Ship-blocking issues** (fixed in this pass). The merge path leaked permanent
ghost clusters on the live hot path, proactive row creation surfaced
zero-evidence speakers in the UI, and ghost rows were persisted to SQLite at
flush. Together these fully explain the reported 4× speaker proliferation.

## Counts

| Severity | Count |
|----------|-------|
| Critical | 2 |
| High     | 3 |
| Medium   | 2 |
| Low      | 2 |
| Nit      | 0 |
| Total    | 9 |

## Findings

### [SEV-1] Merged clusters resurrect as permanent ghost "Speaker N" rows

- **Severity:** Critical
- **Category:** Correctness
- **Location:** `apps/desktop/src-tauri/src/live_transcript_buffer.rs:592-628` (`ensure_speaker_row_for_label`), `:654-703` (`merge_cluster_into_canonical_speaker`); `apps/desktop/src-tauri/src/transcription/speechmatics.rs:1494` (partial hot path), `:1095` (SpeakersResult)
- **Problem:** `merge_cluster_into_canonical_speaker` removes the duplicate
  label's row from `speakers_by_label` and installs a `future_label_redirect`
  entry — but `ensure_speaker_row_for_label` (called on **every partial** via
  `resolve_live_partial_speaker_id`, and on every `SpeakersResult` item) only
  checks `speakers_by_label`. The very next partial bearing the merged-away
  label recreates a fresh anonymous row (new UUID) under that label. GUARD 0
  then blocks recognition for redirected labels and the redirect routes all
  finals to the canonical speaker — so the recreated row can never be named,
  never gets a segment, and never merges again. One permanent anonymous chip
  per merged label, flushed to SQLite at stop.
- **Impact:** Exactly the field report: a known voice talks → wire-label echo
  merges its duplicate cluster into the canonical row → next partial resurrects
  a ghost "Speaker N" chip that sticks for the rest of the session. Scales with
  the number of enrolled voices and vendor label churn (5 people → ~20 rows).
- **Recommendation:** (a) make `ensure_speaker_row_for_label` a no-op for
  labels present in `future_label_redirect`; (b) on merge, remap every
  `wire_label_to_internal` entry pointing at the duplicate label to the
  canonical label.
- **Effort:** S
- **Fix note:** Implemented both (a) and (b) in `live_transcript_buffer.rs`;
  regression tests `ensure_speaker_row_skips_redirected_labels`,
  `merge_remaps_wire_label_to_canonical`,
  `merged_cluster_not_resurrected_by_partial_path`.

### [SEV-2] Post-merge voice-print stash splits away from the canonical cluster

- **Severity:** Critical
- **Category:** Correctness
- **Location:** `apps/desktop/src-tauri/src/live_transcript_buffer.rs:654-703`; `apps/desktop/src-tauri/src/transcription/speechmatics.rs:1082-1097`
- **Problem:** After a merge, the stale `wire_label_to_internal` mapping makes
  `apply_speakers_result_to_live_buffer` resolve the wire label to the
  merged-away label and stash that item's `speaker_identifiers` under it. The
  canonical speaker never receives those prints, so
  `take_pending_identifiers_for_speaker` (rename → enrollment promotion) and
  the flush document miss them.
- **Impact:** Cross-session recognition silently weakens for exactly the voices
  the user most cares about (already-recognised ones); next session they are
  more likely to come up anonymous again — compounding proliferation.
- **Recommendation:** On merge, union the duplicate label's pending identifier
  stash into the canonical label's stash (same physical voice by definition of
  the merge) before dropping the duplicate.
- **Effort:** S
- **Fix note:** Implemented in `merge_cluster_into_canonical_speaker`; covered
  by `merge_remaps_wire_label_to_canonical`.

### [SEV-3] Zero-overlap fork fires with no minimum evidence

- **Severity:** High
- **Category:** Correctness
- **Location:** `apps/desktop/src-tauri/src/live_transcript_buffer.rs:432-449`
- **Problem:** The "Speechmatics recycled this label" fork triggers whenever the
  existing stash and the incoming `speaker_identifiers` share zero prints —
  with no minimum set size. A 1-print stash vs. a 1-print incoming set (engine
  recomputation noise; `GetSpeakers` snapshots are not guaranteed stable) forks
  an entire new speaker row. The adjacent low-Jaccard fork already requires
  ≥ `MIN_IDENTIFIERS_FOR_JACCARD_CHECK` on both sides; the zero-overlap branch
  does not.
- **Impact:** Spurious cluster forks → extra "Speaker N" rows, each of which
  also installs a `future_label_redirect` that suppresses later recognition for
  the original label.
- **Recommendation:** Require both sets ≥ `MIN_IDENTIFIERS_FOR_JACCARD_CHECK`
  before concluding label recycling; below that threshold, union the prints
  into the stash as a normal merge.
- **Effort:** S
- **Fix note:** Implemented; existing fork test updated to 2-print sets, new
  test `single_print_disjoint_does_not_fork`.

### [SEV-4] Live `get_speakers` returns zero-evidence clusters (disk path filters them)

- **Severity:** High
- **Category:** Cross-layer / UX
- **Location:** `apps/desktop/src-tauri/src/ipc/pipeline.rs:1249-1272`; `apps/desktop/src-tauri/src/live_transcript_buffer.rs:266-289` (`snapshot_speakers`)
- **Problem:** The disk path retains only speakers with ≥1 transcript segment
  (ghost filter, `pipeline.rs:1254-1259`), but the live path merges the raw
  `snapshot_speakers()` — which includes rows proactively created by partials
  (`ensure_speaker_row_for_label`), `SpeakersResult` items, and forks that have
  no segment, no name, and no profile link. The frontend
  (`SpeakerManagementPanel`, `stableSpeakerOrder`) renders every row and lets
  ghosts consume "Speaker N" numbers.
- **Impact:** Chips appear for clusters that never produced a final ("Speaker
  14 appears then renames itself"), and real speakers get inflated numbers.
- **Recommendation:** Add a filtered `snapshot_speakers_for_ui()` (keep rows
  with ≥1 segment, a non-empty name, or a voice-profile link) and use it for
  the live `get_speakers` path.
- **Effort:** S
- **Fix note:** Implemented; used in `pipeline.rs` `get_speakers` and
  `session_chat.rs` snapshot; test
  `snapshot_speakers_for_ui_hides_anonymous_zero_segment_rows`.

### [SEV-5] Flush persists ghost speaker rows to SQLite and the sync document

- **Severity:** High
- **Category:** DB
- **Location:** `apps/desktop/src-tauri/src/db/transcript_document.rs:236-267`
- **Problem:** `transcript_json_from_live_buffer` serialises the unfiltered
  `snapshot_speakers()`, so anonymous zero-segment ghosts present at stop time
  are written into the `speaker` table and the synced transcript document. The
  read-side ghost filter hides them locally, but they inflate the document,
  sync payloads, and any consumer that reads the table directly.
- **Impact:** Permanent data pollution per session; ghost rows survive into
  cloud sync.
- **Recommendation:** Flush via the filtered snapshot.
- **Effort:** S
- **Fix note:** Implemented — flush now uses `snapshot_speakers_for_ui()`.

### [SEV-6] Wire-label recognition runs 2–3 DB queries on every partial

- **Severity:** Medium
- **Category:** Perf
- **Location:** `apps/desktop/src-tauri/src/transcription/speechmatics.rs:1509-1533` (`try_apply_wire_label_name_on_final`), called from `:1495` (partials) and `:1386` (finals)
- **Problem:** Once a cluster is already linked to the echoed profile (the
  steady state for a recognised voice), every subsequent partial still pays
  `voice_profile_display_name` + `voice_profile_has_user_confirmation` +
  `count_speechmatics_identifiers_for_profile` before
  `apply_voice_profile_recognition_for_label` no-ops. Partials arrive several
  times per second.
- **Recommendation:** Early-exit on a cheap buffer read when
  `voice_profile_id_for_label(mapped) == profile_id` or when the label is
  redirected (GUARD 0 would skip anyway).
- **Effort:** S
- **Fix note:** Implemented both early exits.

### [SEV-7] Pre-recognition utterances of an enrolled voice strand on an anonymous cluster

- **Severity:** Medium
- **Category:** Product-Gap (vendor-bound)
- **Location:** `apps/desktop/src-tauri/src/live_transcript_buffer.rs:368-411` (`resolve_wire_label_to_internal`); behavior documented in `docs/utils/02-SPEAKER_IDENTIFICATION.md`
- **Problem:** Speechmatics tags a known voice's first words with a native
  `S{n}` until its biometric matcher locks on, then switches to the
  `lumen-{pid}` wire label. The wire label allocates a fresh `L{n}` cluster
  (nothing links it to the earlier `S{n}`), and because per-session
  `speaker_identifiers` never overlap stored prints, the print-overlap path can
  never name the early `S{n}` cluster. One anonymous chip per enrolled voice's
  warm-up utterances can remain. It self-heals only when the end-of-session
  `SpeakersResult` carries overlapping prints for both labels.
- **Impact:** A residual extra "Speaker N" per enrolled voice in some sessions
  (now bounded — with SEV-1/3/4 fixed it no longer multiplies).
- **Recommendation:** No safe client-side auto-merge exists (adopting the
  preceding native cluster risks misattributing a different person's speech).
  Keep the existing manual reassign path; revisit if the vendor exposes
  cluster-identity continuity.
- **Effort:** — (documented; no code change)

### [SEV-8] `useVoiceLibrary` reloads on every `speaker-updated` regardless of meeting

- **Severity:** Low
- **Category:** Perf
- **Location:** `apps/desktop/src/hooks/useVoiceLibrary.ts:31-35`
- **Problem:** The listener ignores the event payload's meeting id, so any
  meeting's speaker churn re-fetches the global voice library.
- **Recommendation:** Acceptable while events are debounced and the library is
  small; filter by payload if profile counts grow.
- **Effort:** S (not fixed in this pass — backend fixes remove the churn that
  made this visible)

### [SEV-9] Echo tab mounts two independent `useSpeakers` subscriptions

- **Severity:** Low
- **Category:** Perf
- **Location:** `apps/desktop/src/pages/SessionDetail.tsx:685-691`, `apps/desktop/src/components/LiveTranscript.tsx` (second hook instance)
- **Problem:** Each `speaker-updated` triggers two debounced `get_speakers`
  IPC calls for the same meeting.
- **Recommendation:** Hoist to a shared store/context if IPC volume becomes a
  concern; harmless at current scale.
- **Effort:** M (not fixed in this pass)

## Out of scope

- Whisper/Voxtral sidecar embedding path (`POST /diarize` cosine matching) —
  unchanged by this pass and not implicated in the Speechmatics live report.
- Vendor-side diarization quality (cluster splits/merges inside Speechmatics)
  — unfixable client-side per `docs/utils/02-SPEAKER_IDENTIFICATION.md`.
- Cloud sync conflict semantics for the transcript document.
- Historical meetings already containing persisted ghost rows (read-side ghost
  filter hides them; no data migration attempted).

## Positive notes (not counted as findings)

- GUARD 0/1/2 layering in `apply_voice_profile_recognition_for_label` is
  sound and well-tested; no path lets two clusters share a profile.
- The DB-side mirror (`meeting_voice_profile_claimed_by_other_speaker`) keeps
  the live-buffer invariant after flush.
- `speakerListsEqual` + the 80 ms debounce in `useSpeakers` already prevent
  most frontend churn; `stableSpeakerOrder` numbering is stable by design.
- The wire-label → session-local key indirection correctly prevents the
  historical "everyone is X" collapse.
