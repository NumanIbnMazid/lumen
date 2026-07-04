# 02 — Speaker Identification

## Purpose

How speaker identification works in Lumen after the speaker engine rewrite
(brief 0024): the vendor configuration, the `SpeakerEngine` that owns live
identity, persistence, the IPC v2 surface, and the manual validation
checklist. This replaces the pre-rewrite description of label maps, GUARD
patches, and the raw-`SpeakersResult` replay queue — none of that code exists
anymore.

## Capability matrix

- `Speechmatics` (realtime): native diarization labels in-stream (`S1`, `S2`,
  …), biometric speaker identification via enrollment, voice prints via
  `GetSpeakers` / `SpeakersResult`.
- `Whisper` (local): no native live speaker identity.
- `Voxtral`: no reliable live speaker identity currently consumed by Lumen.

Capture is vendor-specific; everything downstream of the engine is
backend-agnostic (`speaker_id` is the shared key).

## Vendor configuration (Speechmatics `StartRecognition`)

Set in `transcription/speechmatics.rs`:

- `speaker_sensitivity` — the **Speaker match strictness** slider
  (0.60–0.95, default 0.82) is remapped linearly onto **0.30–0.70** so the
  default lands at ~0.55, straddling the vendor operating point of 0.5.
  Higher = the vendor splits voices into new speakers more readily. The
  pre-rewrite build shipped the slider value raw (0.82), which biased the
  vendor toward over-detection — the literal cause of "5 present →
  9–20 detected".
- `max_speakers` — the **Maximum speakers** setting (2–20, default 10).
  Caps generic (non-enrolled) cluster fan-out; enrolled voices don't count
  against it.
- `prefer_current_speaker: true` — suppresses false speaker switches between
  similar voices, the main source of spurious mid-session clusters.
- `speakers` — enrollment payload: every voice profile with at least one
  stored `voice_profile_identifier` ships as `lumen-{profile_id}` (the
  *wire label*), built by `build_speechmatics_enrollments`. User-confirmed
  voices are prioritised under the vendor's 50-identifier session cap.

## The SpeakerEngine (single source of truth)

`src-tauri/src/speaker_engine/` owns **all** live speaker identity. The
`LiveTranscriptBuffer` keeps transcript segments only and delegates every
speaker decision; `speechmatics.rs` feeds raw vendor labels straight in.

Two structures:

- **`clusters`**: `ClusterId → Cluster { label, identity, prints,
  created_at }` — one entry per distinct voice this session. The cluster id
  doubles as the public `speaker_id`.
- **`alias_index`**: `label → ClusterId` — every label (native `S{n}`,
  enrollment wire `lumen-{pid}`, engine-allocated `L{n}` fork labels, manual
  `M{n}`) resolves through this one map. Merge, per-line correction, and
  fork are alias re-pointing, so a label can never resolve to a merged-away
  cluster — ghost resurrection is impossible by construction, not by guard.

**Identity lattice**: `Anonymous → AutoRecognized → Manual`. Identity only
moves up. `Manual` is terminal — the recognizer can never rename, re-profile,
or merge away a cluster the user has touched; only another explicit manual
operation can.

Invariants enforced by construction:

1. One label → exactly one cluster.
2. One `voice_profile_id` → at most one cluster per session.
3. Manual identity is terminal.
4. Prints always travel with merges (union, never dropped, never refused for
   manual operations).
5. UI projection = clusters with evidence: a committed segment, the in-flight
   partial (so the active talker appears immediately), a display name, or a
   profile link. Zero-evidence clusters (proactive `SpeakersResult` arrivals,
   abandoned forks) stay internal.

## Recognition gates (`speaker_engine::gates`)

All thresholds live in one pure module:

| Gate | Threshold |
|------|-----------|
| Print-overlap auto-recognition | ≥ 3 overlapping prints (≥ 2 to re-confirm an already-linked cluster), overlap ratio ≥ 0.45 of the incoming set, runner-up margin ≥ 2 (or profile Jaccard ≥ 0.35 when contested) |
| Wire-echo trust | user-confirmed profile with ≥ 1 stored print, or auto-established profile with ≥ 3 stored prints |
| Recycled-label fork | ≥ 2 prints on both sides AND (fully disjoint OR Jaccard < 0.5) |
| Consolidation (same voice, two clusters) | smaller print set fully contained in the larger (the label-churn shape), or ≥ 2 shared prints with overlap coefficient ≥ 0.5 |

Rationale: `GetSpeakers` snapshots accumulate, so two snapshots of the same
voice overlap heavily (often by containment after label churn), while
different voices share zero prints. One stray shared print is never enough on
its own.

## Live flow

1. **Partial** → `observe_partial` resolves the label (creating a cluster on
   first sight) and marks it the active partial — visible in the UI at once.
2. **Final** → `observe_final` resolves the label, clears the active partial;
   the buffer stores the segment with the cluster id as `speaker_id`.
3. **`SpeakersResult`** → per label, `observe_prints`:
   - prints union into the cluster's stash;
   - the fork gate may split a *recycled* label into a fresh `L{n}` cluster
     and route the label's future words there;
   - the print-overlap gate may auto-recognize a stored profile;
   - finally, consolidation folds clusters whose prints say "same physical
     voice" (label churn, warm-up clusters before a biometric lock) — the
     main defence against "5 people → 9 speakers". Identity rules ensure two
     established speakers never collapse.
4. **Wire-label echo** (`lumen-{pid}` in the word stream) → `recognize`
   attaches the enrolled identity, subject to the wire-echo trust gate. If
   that profile already lives on another cluster, the engine merges the
   duplicate into the canonical cluster — or refuses, if the evidence says
   they're different people.
5. Operations that change segment attribution return a `MergeEffect`
   (orphan → canonical) which the buffer applies to its segment store, so RAM
   segments can never disagree with engine identity.

## Manual operations (always win)

- **Rename** (`speaker_rename`) — marks the cluster `Manual`, creates/updates
  the voice-library profile, links it, enrolls stashed prints.
- **Merge** (`speaker_merge`) — folds one cluster into another; aliases
  re-point, prints union, segments reassign.
- **Assign voice** (`speaker_assign_voice`) — attaches a whole cluster to a
  voice-library profile.
- **Per-line correction** (`speaker_correct_lines`) — moves only the
  overlapping lines. The source cluster is *detached*: it keeps its other
  segments, consolidation will not fold it into the correction target, and
  the corrected label is never forked. Anonymous source clusters get their
  future words routed to the target (the first correction acts as "name this
  cluster"); established source clusters do not (one stray line on a known
  voice is a transient vendor mis-tag).

Each manual operation feeds the learning loop: stashed prints are promoted to
`voice_profile_identifier` rows so the next session recognizes the corrected
voice biometrically.

### Corrective (negative) learning — LUM-0025

The learning loop is **two-way**. Auto-recognition is *additive*: it enrolls
prints with `insert_voice_profile_identifier` (`INSERT OR IGNORE`), so it can
fill a profile but never steal a print already bound to another profile.
Manual corrections are *authoritative*: rename, merge, assign-voice, and
per-line correction route their prints through
`reassign_voice_profile_identifiers`, which **moves** each print onto the chosen
profile — off any profile a prior auto-match wrongly bound it to, reviving
tombstones as needed.

Why this matters: `voice_profile_identifier` has `UNIQUE(vendor, identifier)`,
so a vendor voice-print belongs to exactly one profile. Without the corrective
move, a wrong auto-match would pin the print to the wrong profile forever (the
re-enroll would be a silent `INSERT OR IGNORE` no-op) and
`strongest_voice_profile_match_top_two` would keep returning the wrong voice
every session. The corrective move is what makes "fix it once and it stays
fixed" true across sessions. It never resurrects a deleted target profile.

What still cannot be auto-repaired: a vendor *over-merge* (one Speechmatics
`S{n}` covering two physical voices in one turn) — see audit SEV-7. The managed
recovery is per-line correction, which moves the mis-tagged lines and routes the
anonymous cluster's future words to the target.

## Persistence

- **During live capture** everything lives in RAM (engine + segment buffer).
- **Stop-flush** builds transcript document v2 from the engine snapshot —
  each speaker carries `name`, `voice_profile_id`, `match_source`,
  `pending_speechmatics_identifiers` (the print stash), and `aliases` (every
  label that resolved to the cluster) — and destructively replaces the
  relational `speaker` / `transcript_segment` rows from it.
- **Document v1 compatibility**: documents from older devices parse through
  serde defaults (`aliases` empty); readers accept any schema ≥ 1.
- **Enrollment finalize** (`finalize_speaker_enrollment_after_flush`)
  promotes stashed prints into `voice_profile_identifier` for named/linked
  speakers and backfills names from linked profiles. A cross-cluster guard
  refuses to link two speakers in one meeting to the same profile. There is
  no raw-`SpeakersResult` replay queue anymore — the engine snapshot is the
  consolidated truth.
- `speaker` is a **local materialized view** (reshapeable);
  `voice_profile` / `voice_profile_identifier` are **cloud-synced** (brief
  0014) and unchanged.

## IPC v2 surface

| Command | Purpose |
|---------|---------|
| `speakers_list` | Speakers for a meeting (live engine snapshot merged over disk rows while recording) |
| `speaker_rename` | Manual rename (terminal identity) |
| `speaker_merge` | Fold one meeting speaker into another |
| `speaker_assign_voice` | Attach a cluster to a voice-library profile |
| `speaker_correct_lines` | Per-line correction with a tagged target union: `speaker` / `voice_profile` / `new_name` / `reset` |

Frontend: `lib/speakerAssignActions.ts` (actions), `hooks/useSpeakers.ts`
(list + `speaker-updated` subscription). The wire contract for
`speaker_correct_lines` is locked by twin tests (Rust serde +
`toLineCorrectionWire` in vitest). Every speaker metadata change emits
`speaker-updated`.

## What no client-side fix can repair

Speechmatics clusters **server-side**. When the vendor groups multiple
physically distinct voices into one `S{n}` cluster, every word arrives under
one label and there is no signal to split them. The recovery path is the
user-driven UI: per-line correction for single lines, Speakers-strip
merge/assign for whole clusters. If this is frequent (large meetings, many
similar voices), the structural fix is vendor-side.

## Manual live-meeting checklist

Run after any change to the engine, the Speechmatics adapter, or the speaker
UI. Verify on a dark theme **and** daybreak.

1. **Single talker** — record solo for ~2 minutes. Exactly one speaker row;
   the row appears with the first partial, not the first final.
2. **Five-person churn** — a 5-voice meeting (or recorded fixture) with
   frequent turn-taking. Speaker count stays at 5 through the session; no
   "Speaker 6+" rows from label churn; stop and confirm SQLite has 5 rows.
3. **Enrolled voice rejoin** — name a speaker, stop, start a new session with
   the same voice. The voice is recognized (name appears without manual
   action), and no duplicate anonymous cluster lingers once recognition
   lands.
4. **Mid-session rename** — rename a speaker while recording. The name
   sticks across subsequent `SpeakersResult` deliveries and after stop-flush;
   it is never overwritten by auto-recognition.
5. **Mid-session merge** — merge two clusters while recording. The merged
   cluster's lines move immediately, the source row disappears, and the
   vendor label keeps routing to the merge target for the rest of the
   session (no resurrection).
6. **Per-line correction** — reassign one line from an established speaker
   to someone else. Only that line moves; the source cluster keeps its other
   lines and its future words.

## Engineering rules

- Vendor extraction stays in backend-specific adapters; identity decisions
  stay in `speaker_engine` (pure gates in `gates.rs` — new thresholds go
  there, with tests).
- Persistence and UI contracts are backend-agnostic (`speaker_id`).
- Never let the UI infer identity from text order; render from
  `speakers_list` + `speaker-updated`.
- The engine performs no I/O and owns no segments — keep it that way; it is
  what makes the invariants testable.
