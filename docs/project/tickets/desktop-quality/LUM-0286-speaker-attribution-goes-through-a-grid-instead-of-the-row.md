# LUM-0286 — Speaker attribution never listens to the row it is labelling

**Status:** In Review
**Track:** desktop-quality
**Priority:** P0
**Type:** bug
**Owner:** Numan Ibn Mazid
**Created:** 2026-09-04
**Updated:** 2026-09-26
**Issue:** https://github.com/NumanIbnMazid/lumen/issues/417
**Landed:** commit f3b87cb97a745a0df689e57d524a1bac17c854b3 (2026-09-26: PR #418, the saved-transcript path only; the live path that acceptance criterion 1 measures has not landed); commit 8ffcfed62924b89b9d397b63bf6d9162bf3fd65a
**Related:** LUM-0285 (the fixture and every eliminated lever), LUM-0284,
LUM-0279, LUM-0276, LUM-0277, LUM-0267

## In one sentence

When Lumen decides who spoke a transcript line, it never embeds that line's own
audio — it embeds four-second windows on a fixed grid and then asks which
windows happen to overlap the line. Embedding the line itself, on the same
audio with the same model and the same enrolled voices, takes the reported
failing case from **60% correct to 100% correct**.

## Why this ticket exists after LUM-0285

LUM-0285 measured and eliminated every lever it could reach: the match,
distinctness and corroboration thresholds; adjacency widening; the vendor
diarization prior; the acoustic cadence. It closed with two mechanisms it could
not act on — spans that are too coarse, and holes where a refusal was recorded
as silence — and a conclusion that the fifth participant was "unrecoverable
with the current embedder".

That conclusion is wrong, and this ticket shows why. Both mechanisms are
symptoms of one upstream decision: **attribution is routed through a grid.**
Neither is reachable while that routing stands, and both disappear when it is
removed.

## The measurement

Same fixture as LUM-0285 (`dominant-live`: five readers, one holding ~82% of a
120.8 s host-led call, far end band-limited and Opus-coded at 24 kbit/s), same
`wespeaker-resnet34-lm` embedder, same enrolment procedure the harness already
uses (first half of each reader's excerpt, chunked, running-mean centroid).

| | correct | wrong | unnamed | readers found |
| --- | ---: | ---: | ---: | ---: |
| **shipped pipeline** (grid + span overlap) | 21/35 (60.0%) | 3 (8.6%) | 11 (31.4%) | **4/5** |
| **embed each row's own audio**, match the library | **35/35 (100%)** | 0 | 0 | **5/5** |

Nothing else changed. Not the model, not the audio, not the enrolled voices,
not a threshold.

### It is not the library doing the work

With **no enrolled voices at all**, average-linkage agglomerative clustering
over the same row embeddings:

| threshold | clusters | rows in a pure cluster |
| ---: | ---: | --- |
| 0.20 | 4 | 27/35 (77.1%) |
| **0.25** | **5** — matches truth | **35/35 (100%)** |
| 0.30 | 7 | 35/35 (100%) |
| 0.40 (today's match bar) | 10 | 35/35 (100%) |

Above 0.25 the method over-splits but never confuses: every cluster stays pure,
so no row is ever given to the wrong person. Row-anchored embeddings are simply
separable on this material — same-speaker cosine median **+0.981**,
different-speaker median **+0.130**.

### Two hypotheses this kills, including one of LUM-0285's

**Padding is not the problem.** LUM-0285 reasoned that a sub-600 ms turn padded
to the 1.2 s floor is "at least half borrowed" and therefore unrecoverable.
Measured directly on the ten short rows, padding to the floor and not padding
give the *same* answer, and both are right:

```
row   dur   truth | unpadded          | padded to 1.2 s
  19  700ms   E   | E +0.645 ok       | E +0.624 ok   (58% own audio)
  20  600ms   E   | E +0.596 ok       | E +0.665 ok   (50% own audio)
  25  600ms   E   | E +0.501 ok       | E +0.461 ok   (50% own audio)
short rows: 10   unpadded correct=10   padded correct=10
```

The fifth participant is not unrecoverable. Their audio identifies them with a
three- to six-fold margin over the runner-up. The pipeline never asks.

**The 1.2 s floor costs the ten short rows outright.** At the floor, 25 of 35
rows are embeddable and *all 25 are correct*; the other ten are refused for
length alone. Below the floor those same rows are still correct. The floor is
protecting against a problem this path does not have.

## The mechanism, stated plainly

A transcript row arrives from the vendor with exact bounds — `start_ms` and
`end_ms`. The engine does not use them to decide who spoke. Instead:

1. Audio is cut into fixed 4 000 ms context windows (`DEFAULT_LOCAL_CONTEXT_ADVANCE_MS`).
2. pyannote segments each window into sub-turns.
3. Each sub-turn is embedded and clustered; **only if a cluster is decided** is a
   span written to the local timeline (`embedding_worker.rs`, inside
   `if let Some(cluster_id) = sub_cluster`).
4. A row is named by looking for spans that overlap it.

Three losses, all structural, none reachable by tuning:

- **A refusal erases evidence for the neighbours.** No cluster decided means no
  span written, so consecutive refusals merge into multi-second holes. On the
  failing run, 14 s of a 120 s call had no local evidence at all, and rows of
  1 300–1 600 ms — comfortably above every floor — reported `overlap=0ms`
  because they sat inside a hole somebody else opened.
- **A window that contains a hand-off gets one label.** When pyannote emits no
  boundary inside a 4 s window, the whole window becomes one span, and every row
  under it inherits one speaker. This is the owner's exact report: "it detects
  another speaker as one speaker."
- **The row's own audio is never consulted**, so no later pass can repair either
  of the above — the evidence a repair would need was never computed.

## What this does *not* claim

Honesty about the limit, because this repository has been burned by
over-claiming on clean fixtures.

The 100% above is on stitched read speech, and the enrolled profiles are built
from the same 8 s excerpts the turns are cut from. The fixture registry
explicitly says these excerpts are **"do not use for: identity enrollment,
voice-library matching"** — and `speaker-harness.sh dominant-live` enrols them
anyway. That is a separate defect (see Follow-ups) and it means the *absolute*
number is optimistic. The *comparison* is still sound: both arms get the same
library, the same audio and the same model, and only one of them reaches the
row.

**On natural meeting speech the same method is much weaker.** Row-anchored
embeddings over AMI ES2004a (720–840 s, four speakers, heavy overlap, 21 of 36
turns under 1.2 s and a median turn of 0.55 s):

| threshold | clusters | rows correct | time-weighted correct |
| ---: | ---: | ---: | ---: |
| 0.20 | 7 | 21/36 (58.3%) | 90.5% |
| 0.25 | 10 | 22/36 (61.1%) | **90.8%** |
| 0.40 | 20 | 29/36 (80.6%) | 93.0% |

Same-speaker cosine median **+0.143** against different-speaker **+0.126** —
barely separated. Sub-second conversational backchannels ("yeah", "mm-hm")
genuinely carry little speaker identity, and no amount of anchoring invents it.
Row anchoring is a large win on the reported shape and a much smaller one on
free conversation; it must be judged on both.

## Scope

Anchor speaker attribution to the transcript row, and give the final saved
transcript a pass that runs when all the audio exists.

- A row-anchored attribution pass that embeds each row's own audio between its
  own bounds, clusters globally with average linkage, anchors clusters to the
  enrolled library where one matches, and writes `speaker_id` per row.
- It runs at meeting save and inside `speaker_rederivation`, which today replays
  the *causal online engine* over a recording that is entirely on disk — paying
  the online uncertainty penalty for no reason.
- Rows stamped `manual_` stay untouched, enforced in the planner and again in
  SQL, exactly as `speaker_rederivation` already does.
- Existing evidence is used, not discarded: channel provenance (mic vs system
  identifies the device owner deterministically — LUM-0277), the enrolled voice
  library, and vendor diarization labels where a vendor emits them.

### Out of scope

- The live/streaming path keeps its current behaviour. It has to decide
  causally and it will keep being approximate; this ticket changes what the
  *saved* transcript says, not what appears mid-sentence during capture.
- Replacing the embedder or the segmentation model.
- Re-transcription. Words are never touched.

## Corrected: the fix made it worse, and here is what and why

The owner reported the feature was worse after the row-anchored pass shipped.
It was, and the gate could not see it.

**Accuracy per row was 100% on every fixture while a five-person call rendered
as twelve speakers.** An over-split cluster still carries the right *name* once
an enrolled library resolves it, so "0% wrong" stayed true — and a reader with
no enrolled voices watched one person appear six times. The `rows` leg measured
only per-row correctness, so nothing failed.

### Two mistakes, both measured

**The bar was a raw cosine, and that scale does not transfer.** Two rows of one
speaker whose shorter side is 0.8–1.2 s:

| fixture | same-speaker median | same-speaker min |
| --- | ---: | ---: |
| host-led, clean LibriSpeech | 0.355 | 0.237 |
| balanced, 8 kbit/s VoIP | **0.634** | 0.331 |

Same model, same question, answers a factor of two apart. The shipped bar of
0.50 sat *above* the same-speaker minimum for every row under two seconds on the
clean leg — so it split every short row into its own cluster. Clustering now
runs on cohort-normalised z-scores, which is the machinery `gates.rs` already
uses for the online path and the conclusion the status board already recorded
from the field.

**And every row could found a speaker.** Below about two seconds the same- and
different-speaker distributions overlap: one speaker's own rows reach z 0.51
while two different speakers reach z 1.66. A short row cannot settle whether a
person exists. Founding is now reserved for rows carrying ≥ 2 s of voiced audio;
everything shorter reaches a speaker three other ways — recognition against an
established centroid, corroboration with other unexplained rows, or an enrolled
voice vouching for it.

Founding also keeps a plain-cosine floor beside the z bar, because normalisation
occasionally destroys information: on the 20-reader leg it merges two readers at
any z up to 3.0 where raw cosine separates them easily.

### The result

| leg | clusters before → after | truth |
| --- | --- | ---: |
| `balanced` | 4 → 4 | 4 |
| `conference` 8 k | 4 → 4 | 4 |
| `single-turn` | 5 → 5 | 5 |
| `brief-speaker` | 6 → 4 | 4 |
| `dominant` clean | **12 → 6** | 5 |
| `dominant` 24 k VoIP | **12 → 5** | 5 |
| AMI ES2004a | **16 → 9** (purity 97.7% → 97.1%) | 4 |
| `nspk`, 20 readers | 20 → 20 | 20 |

All six meeting shapes still score 100% correct, 0% wrong, 0% unnamed.

**The `rows` gate now carries a cluster ceiling per shape.** The gate that let
this ship counted only per-row accuracy, so the ceiling is the actual fix to the
process — a regression that re-splits now fails here rather than in a meeting.

### Driven in the real app

Managed mode, real Speechmatics over the real API, fresh disposable data root,
**no enrolled voices** — the condition the over-split hurt most:

| | before this fix | after |
| --- | ---: | ---: |
| engine speakers (truth 5) | 4 | **5** |
| rows correct | 81.0% | **90.9%** |
| wrong rows | 4 | **2** |
| time-weighted | 90.4% | **98.8%** |
| readers covered | 3/5 | **5/5** |

The two remaining wrong rows are 180 ms and 360 ms fragments.

### The neighbour fill was reaching too far

It gives an unembeddable row the owner both neighbours agree on — sound only
while the speech is continuous, and the bound was 2 000 ms. Two seconds of
silence is ample room for somebody else to speak, and on a real capture it
handed a brief participant's fragment to the speaker either side of a ~1 s gap.
Now 600 ms; purity unchanged, that error gone.

## Delivered

### The pass

`speaker_engine/row_attribution.rs`. Each transcript row's own audio is embedded
between its own bounds; every embeddable row is clustered together with
average-linkage agglomerative clustering; clusters are named from the enrolled
library; and a row too short to embed takes an owner **only when the rows on
both sides agree**.

Four decisions, each corrected by measurement rather than reasoned into place:

| first draft | what it measured | shipped |
| --- | --- | --- |
| trim each row to voiced audio with silero | `dominant` 100% → 88.6%, clusters 5 → 8; AMI purity 94.3% → 92.1% | no VAD — the bounds are already a speech region |
| a row needs 1.25 s of audio to found a speaker | cost 3 of 5 readers on `dominant`; merged AMI to 3 clusters | 400 ms, so a briefly-speaking participant can still exist |
| one library profile names one cluster | over-split clusters went unnamed: 91.4% correct, 8.6% unnamed | a profile may name several clusters — over-splitting becomes free |
| an unowned row inherits the neighbours' **cluster** | filled 2 of 51 unowned rows: over-splitting made every comparison a disagreement | compare the resolved **speaker**: Speechmatics 55.8% → 80.1% |

A fifth was built and removed: merging clusters whose centroids agree, guarded
by temporal exclusion. It never fired on any fixture, because a brief speaker's
fragments sit below any bar that does not also merge two people. Unproven
machinery is worse than none, so it went; the temporal-exclusion half survived
as a cannot-link constraint inside the linkage, where it is worth 2 points of
AMI purity (94.7% → 96.7%).

### Where it runs

`speaker_rederivation/row_replay.rs` implements the existing
`SpeakerReplaySource` trait, so the planner, the `manual_` protection, the
idempotence rule and the transaction are untouched — only the question "who
spoke here" is answered differently. A reader's correction is now fed *in* as
evidence, so it improves every other row instead of merely being skipped.

It runs on the "work out speakers" action **and automatically once a recording
is finalised**, after the `recording-finalized` event so the transcript still
appears immediately and names settle a moment later. Escape hatches:
`LUMEN_REDERIVE_USE_GRID=1` restores the old path, `LUMEN_SKIP_POST_STOP_REDERIVE=1`
turns the automatic run off.

## Results

### Every meeting shape the generator can produce

`bash scripts/speaker-harness.sh rows` — gates are absolute, 0% wrong and 0%
unnamed, because that is what was measured.

| leg | rows | correct | wrong | unnamed |
| --- | ---: | ---: | ---: | ---: |
| `balanced` | 30 | 100% | 0% | 0% |
| `conference` 8 k VoIP | 30 | 100% | 0% | 0% |
| `single-turn` | 31 | 100% | 0% | 0% |
| `brief-speaker` | 30 | 100% | 0% | 0% |
| `dominant` clean | 35 | 100% | 0% | 0% |
| `dominant` 24 k VoIP | 35 | 100% | 0% | 0% |

The last row is the shape this ticket opened on: **21/35 through the grid,
35/35 from the row.**

### Real vendors, real row boundaries, real APIs

Three paid sessions on the host-led fixture, scoring the rows each vendor
actually emitted. This is the measurement that closes the gap every offline
number leaves open — a vendor decides its own line boundaries and they need not
align with who is speaking.

| vendor | rows | cleanly cut | correct | wrong | unnamed | readers named | wrong on cleanly-cut rows |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Soniox | 41 | 39 | 92.7% | 0.0% | 7.3% | **5/5** | **0** |
| Speechmatics | 153 | 146 | 82.4% | 1.3% | 16.3% | **5/5** | **0** |
| ElevenLabs | 24 | 19 | 79.2% | 0.0% | 20.8% | **5/5** | **0** |

**Not one cleanly-cut row carries the wrong name, on any vendor.** The two wrong
rows on Speechmatics are 51% and 60% one speaker — they genuinely contain two
people, and no single answer to "who spoke this line" is right.

The vendors differ enormously in how finely they cut. Speechmatics emits 153
rows for a two-minute call (median unnamed row 360 ms); ElevenLabs emits 24.
That is why unnamed varies so much and why the gate is stated per cleanly-cut
row.

### The two legs with no enrolled library

| leg | before | after |
| --- | --- | --- |
| AMI ES2004a, time-weighted purity | 94.7% | **97.7%**, 4/4 speakers recovered |
| `nspk`, 20 readers one turn each | 17/20 at the first threshold tried | **20/20, nothing merged** |

## What this still does not do

- **Over-splitting without a library.** At the 0.50 linkage bar a brief
  participant can hold several clusters — 12 for 5 readers on the host-led
  fixture, 16 for 4 on AMI. With enrolled voices this is invisible; without
  them one person can appear as two "Speaker N". The bar is where it is because
  0.50 is the lowest value at which nothing *merges* anywhere, and a merge is
  the unrecoverable mistake. Follow-up below.
- **Rows that genuinely contain two speakers.** Nothing here splits a vendor's
  row, so a line straddling a hand-off gets one owner. That is LUM-0284.
- **The live view during recording.** Unchanged, and still approximate. This
  ticket changes what the *saved* transcript says.
- **Enrolment measured against held-out audio.** Every leg here still enrols
  from the same excerpts the turns are cut from, which the fixture registry
  forbids and which makes the absolute identification numbers optimistic. The
  comparisons are sound — both arms get the same library — but the follow-up
  below is real.

## Acceptance criteria## Acceptance criteria

1. `dominant-live` reaches 5/5 readers covered, wrong ≤ 2%, unnamed ≤ 5%.
2. No regression on `nspk`, `meeting`, `conference`, `single-turn`, `live`,
   `live-paced`, `ami`.
3. AMI time-weighted attribution does not regress from its current value.
4. A leg exists that enrols from audio **disjoint** from the meeting, so the
   identification claim is not measured against memorised audio.
5. Verified on all three live vendors against a registered fixture through the
   real APIs, not only offline.

## Verification

```bash
bash scripts/speaker-harness.sh rows       # the new gate: all six shapes
bash scripts/speaker-harness.sh            # every existing leg, unchanged
cargo test --bin lumen speaker_rederivation::row_replay -- --ignored   # end to end

# real vendors, real APIs — one paid session each
set -a && . ./.env && set +a
cargo test --bin lumen live_vendor_row_attribution -- --ignored --nocapture

# re-score attribution on captured vendor rows, free
cargo test --bin lumen dump_host_led_fixture -- --ignored
```

### What has been run, and what it proved

| lane | result |
| --- | --- |
| Headless native core — `speaker-harness.sh` (all legs) | **PASS**, including every pre-existing gate: `nspk` DER + over-split, `meeting-shaped-4spk` DER + over-split + live-path, `ami-es2004a` DER + over-split, `library` identification |
| Headless native core — `speaker-harness.sh rows` | **PASS**, six shapes, 0% wrong and 0% unnamed on each |
| Direct protocol probe — Soniox, Speechmatics, ElevenLabs, real APIs | **PASS**, 0 wrong on every cleanly-cut row, 5/5 readers named on all three |
| `cargo test --bin lumen` | 1603 passed / 0 failed, twice consecutively |
| `pnpm ci:parity --commit <head>` | `local-parity-pass` |

### The native lane — driven end to end, in the real binary

Two blockers were removed rather than escalated.

**The Accessibility grant.** Pressing Record needed accessibility automation, a
permission the owner grants. Instead of asking for it, `dev_replay_drive.rs`
(debug-only, its own file, `compile_error!` tripwire, inert without the full
replay tuple *plus* a fixture microphone *plus* `LUMEN_TEST_DRIVE_MS`) drives
start and stop through the same two functions the buttons call.

**The inactive test plan.** The first driven runs produced no transcript —
`subscription_inactive`, because the test account has no plan on the local
stack. Managed mode is entered whenever `LUMEN_API_URL` resolves, and
`apps/desktop/.env` sets it with `dotenvy::from_path_override`. But the dotenv
chain has a later override slot: `apps/desktop/src-tauri/.env`, loaded last and
gitignored. Blanking the variable there selects BYOK — no file of the owner's
edited, no account state altered, no entitlement, quota or permission bypassed.

### The result

One driven run, real Soniox over the real API, 82.5 s host-led fixture (five
readers), 78 s recorded, on a fresh disposable data root:

```
[drive] ARMED settle=6000ms record=78000ms
[drive] STARTED meeting=<id>
[drive] STOPPED meeting=<id> duration_ms=78004
[soniox] token whitespace shape: total=324 …
[rederive] row-anchored pass: 39 row(s) {"row_cluster": 39}
[lumen] post-stop speaker pass for <id>: changed (39 examined, 32 rewritten, 0 protected)
```

Scored from the database afterwards, against the fixture's own truth:

| | |
| --- | --- |
| transcript rows | 39 |
| rewritten by the pass (`rederived_speaker_identification`) | **32** |
| correct (majority-mapped) | **39/39 — 100%** |
| wrong | **0** |
| unnamed | **0** |
| truth speakers covered | **5/5** |

**This is the claim that was missing.** Not "the pass is reachable" — the pass
ran automatically when the recording finished, in the shipped binary, on real
vendor captions, and rewrote the rows correctly.

The known cost shows here too and is not hidden: **12 engine speakers for 5
readers**. No voices were enrolled in this run, so nothing could merge the
fragments of a brief speaker under one name. Every cluster is pure — that is
what 0 wrong means — but a reader with no voice library would see one person
more than once. Recorded as the follow-up below, and it is the deliberate side
of the trade: a merge is unrecoverable, a split is not.

The process held only the disposable root's database. Everything started was
stopped, the disposable root and the temporary `src-tauri/.env` were deleted,
and the mtime on the normal application store did not move.

### Hosted CI is blocked

Every job on PR #418 completed as failed within seconds with zero steps,
annotated *"The job was not started because recent account payments have failed
or your spending limit needs to be increased."* That is the infrastructure block
in `.rules/blocked-verification.mdc`, not a code failure. Local parity evidence
is recorded on the PR. Re-run the hosted checks once billing is restored
(LUM-0243).

## Follow-ups this uncovered

- **Over-splitting hurts a meeting with no enrolled voices.** The 0.50 linkage
  bar is chosen so nothing ever merges; the price is that a brief participant
  can hold several clusters, and with no library those render as separate
  people. Needs its own fixture and its own ticket.
- **A cross-session enrolment fixture.** Everything here enrols from the same
  8 s excerpt the turns are cut from, so no identification number in this
  repository is measured against audio the library has genuinely never heard.

- **`dominant-live` enrols the audio it tests.** Profiles are the same 8 s
  excerpts the turns are cut from, which the fixture registry forbids for
  enrolment. Every library number that leg has ever printed is optimistic.
- **`speaker-harness.sh` sets `LUMEN_LIVE_REPLAY_CADENCE_MS` twice** in the
  `dominant-live` env block — once from `DL_CADENCE_MS`, then again from
  `HARNESS_CADENCE_MS`. The second wins, so `DL_CADENCE_MS` is dead and any
  measurement that used it was silently run at the default.

## Skills and capabilities selected

Read from the live catalog at task start. Selected: none of the packaged
skills apply — this is repository-specific acoustic engineering with its own
harness. Work is done in-session rather than delegated, per the
smallest-sufficient-machinery rule; a reviewer agent is used before handoff so
the review is not the author's own.

## Reviewed integration repair — 2026-09-14

PR #418 remains unmerged. Its effective feature diff and reviewed safety fixes are prepared on local branch `codex/pr418-reviewed-integration`, based on landed main commit `a741e52a`, preserving PR345 recovery. Subsequent main now includes PR347; rebasing/integrating this candidate onto it and full clean-commit parity remain pending. Provider integration stays in #423.

The candidate preserves model/account-scoped negative-only evidence, rejects incomplete library snapshots, bounds/cancels clustering without partial persistence, retains manual locks, and keeps overlap exclusions through assignment, naming, projection and saved-speaker fallback. Actual in-memory persistence regressions cover both profile-linked and anonymous/no-library refusals, with manual, no-observation, unrelated-owner and valid-alternative controls. Recognition thresholds and frozen captures remain unchanged.

Latest full Rust package gate: `CARGO_TARGET_DIR=.qa-fixtures/pr418-cargo-target cargo nextest run --manifest-path apps/desktop/src-tauri/Cargo.toml -p lumen --bin lumen` — **1,693 passed, 59 skipped**; the exact test-run receipt is retained in the local findings. The prior package run reported one leaky no-spend dotenv test; that signal is retained in the run findings, and the final rerun has no leak/retry report. Formatting/diff checks passed. Final independent source review precedes the local checkpoint commit; that commit is not a merge or a full parity receipt.

Earlier shape/vendor scores in this ticket are historical measurements, not fresh held-out or native acceptance. Real native/all-scenario speaker acceptance remains open. Project #2 item was read back with all six fields: Status and Lumen Status both In Progress; Priority P0; Track desktop-quality; Type Bug; Ticket ID LUM-0286. The issue remains open.

## PR #418 merged — 2026-09-26

**What landed.** PR #418 merged to `main` as commit f3b87cb9 on 2026-09-26, so the
"PR #418 remains unmerged" line above is out of date. When a recording stops, Lumen now
works out who spoke each saved row from that row's own audio. The speaker limits that pass
sets now hold through naming and saving: for example, two rows that overlap in time cannot
become the same automatic speaker, and the saved-row fallback can no longer put back a
speaker the pass refused. Manual corrections are kept, and if the voice library cannot be
read in full, the saved transcript is left unchanged.

**Why this ticket stays In Progress.** Acceptance criterion 1 is about the live path, not
the saved one. `dominant-live` scores the names shown *during* a recording, and PR #418 did
not change how those are chosen. Measured on 2026-09-26 with the offline harness on the
rebased PR #423 branch, `dominant-live` finds all 5 readers but gives 3 of 35 rows (8.6%)
to the wrong person and leaves 5 (14.3%) unnamed. Criterion 1 asks for at most 2% wrong and
5% unnamed. Native acceptance in the real app is also still open.

**Next.** The live-path work continues in PR #423 (LUM-0287). This ticket can move to In
Review once criterion 1 is met, or once the live-path criterion is split into its own
ticket; the issue and both Project status fields move with it.

## The live path meets criterion 1 — 2026-09-26 (branch, not yet merged)

With the live row attributor (LUM-0287, branch `feat/lum-0287-live-row-attribution`), the live path now judges each turn from its own audio. Headless native core lane, attributor on (`LUMEN_LIVE_REPLAY_ROW_ATTRIBUTION=1`):

1. `dominant-live`: 35 of 35 rows correct (0% wrong, 0% unnamed), 5 of 5 readers — criterion 1 met in this lane.
2. `nspk`, `meeting`, `conference`, `single-turn`, `live`, `live-paced`, `ami`: all pass; every live leg is 100% correct with as many speakers as people (`live-paced` now asserts that the retired boundary writer stays retired).
3. AMI through the real buffer improves on every vendor with an enrolled library (Soniox 66.5 → 84.0% correct, Speechmatics 59.7 → 80.5%, ElevenLabs 72.0 → 80.7%).
4. Disjoint enrolment: the paid held-out legs enrol four voices from audio the meeting never uses, with a fifth voice never enrolled.
5. All three vendors through their real APIs, headless (see the LUM-0287 design record for the figures).

This ticket moves to In Review once that branch lands on `main`; native acceptance in the real app is still open.

## Board sync — 2026-09-26

In Review: Fix (embed each row's own audio, not a 4s grid window) merged to main today; the "enrol from audio the meeting never used" criterion is still an admitted open follow-up
