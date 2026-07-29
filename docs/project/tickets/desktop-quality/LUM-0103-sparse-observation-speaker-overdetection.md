# LUM-0103 — Sparse-observation speaker over-detection under live lag

**Status:** In Progress
**Track:** desktop-quality  
**Priority:** P0  
**Owner:** Unassigned  
**Created:** 2026-07-14  
**Updated:** 2026-07-28
**Issue:** #138
**Related:** LUM-0089, LUM-0090, LUM-0091, LUM-0095, `speaker_engine/gates.rs`, `speaker_engine/mod.rs`, `live_transcript_buffer.rs`

## Problem

Owner live session on 2026-07-13 still showed far more detected speakers than were present, alongside severe live-caption lag:

- Acoustic diagnostics: `16 embedded`, `42.3s lag · peak 48.8s`, `8 voices loaded`.
- Logs show tap time advancing normally while vendor-final timestamps stalled behind: e.g. `tap 145140ms vs vendor final 102000ms`, then a long ~42s plateau.
- Logs also show several clusters created or recognized for different enrolled voices in a session where that many speakers were not present.

Prior LUM-0090 work exonerated on-device inference throughput. The new issue in the speaker engine is a sparse-observation consolidation dead zone: when a vendor over-diarizes or re-labels one physical voice into two fresh clusters, and each cluster receives only one turn embedding (common when vendor finals arrive sparsely/late), neither existing acoustic consolidation path can heal it:

- both-authority consolidation requires both clusters to have at least two observations;
- the confident single-observation heal requires one side to already be authority-grade;
- therefore two same-voice one-observation clusters can persist as multiple phantom speakers.

A second local-first bug compounds this: engine merges reassigned transcript rows but did not canonicalize `LiveTranscriptBuffer.local_timeline`, so later local-first attribution could point future finals back to a merged-away orphan cluster id.

### Native labelled-corpus reproduction (2026-07-14)

The dev-only file-as-microphone path replayed VoxConverse `fuzfh.wav` (CC-BY-4.0,
expert RTTM, 26.048 s, 3 speakers, English + Spanish content) through the real desktop
record button and live managed transcription path. Lumen finalized **5 speakers for 3
ground-truth speakers** (+2 / 66.7% count inflation). The five stored transcript rows
were each attached to a different anonymous cluster. Commit-side caption lag was
consistently **4.9–5.0 s**.

The exact same WAV + RTTM, cut at its expert turn boundaries, scored **3 clusters,
B3-F1 1.000, purity 1.000** through the on-device ResNet34 clustering pipeline at
the shipping 0.45 floor. This isolates the
regression to live orchestration rather than the acoustic model:

- `push_final_segment` still creates provisional clusters from vendor labels while the
  runtime log says local-first ignores them;
- the embedding worker passes the vendor label into `observe_turn_embedding_for_label`,
  so vendor fragmentation still seeds local cluster identity;
- vendor-final fragments shorter than 1.2 s are never embedded; and
- later local evidence only reassigns the current job, not earlier provisional rows
  covered by the newly available acoustic timeline.

The fix must therefore make local clustering label-independent, process a rolling
acoustic context when late/bursty vendor finals are drained, and backfill every
overlapping provisional transcript row as local evidence lands.

## Goals

- Heal same-voice 1-observation-vs-1-observation cluster splits without lowering the calibrated match threshold.
- Preserve no-compromise over-merge safety for distinct speakers, manual identities, and the 0.30–0.60 unsure band.
- Keep high managed `acousticMatchThreshold` values authoritative.
- Canonicalize the local-first speaker timeline after merges so merged-away cluster ids cannot be resurrected by future attribution.
- Add focused regression tests for all boundaries.

## Non-goals

- This does not claim to fix the vendor/relay finalization lag itself. The lag still needs LUM-0090 per-hop/live instrumentation and vendor-path fixes.
- This does not loosen fork hysteresis or short-turn embedding floors; those were measured and rejected in LUM-0091.
- This does not change vendor routing/dashboard configuration.

## User stories

- As a user in a live meeting, I want one actual speaker to remain one speaker in the UI even if the vendor emits multiple fresh labels, so that the transcript is usable.
- As a user, I want speaker correction/heal events to stay stable after a merge, so that labels do not flicker back to old phantom identities.

## Scope

### In scope

- `apps/desktop/src-tauri/src/speaker_engine/gates.rs` — add a pure sparse single-observation same-voice gate at the effective single-observation floor.
- `apps/desktop/src-tauri/src/speaker_engine/mod.rs` — use the new gate in acoustic consolidation for the both-1-observation dead-zone only.
- `apps/desktop/src-tauri/src/live_transcript_buffer.rs` — rewrite local timeline segments from orphan to canonical cluster when applying merge effects.
- Rust regression tests for same-voice sparse heal, distinct-voice no-merge, unsure-band wait, pure gate behavior, and local timeline canonicalization.
- Local-first rolling acoustic context independent of vendor-final fragmentation.
- Dense provider-final wake-ups coalesced to a bounded local rolling-context
  cadence, so a window is only embedded after fresh audio advances.
- Backfill of all transcript rows overlapped by newly recorded local timeline evidence.

### Out of scope

- Per-hop relay/Soniox latency instrumentation and fixes (LUM-0090).
- Live vendor harness automation and labelled-audio end-to-end replay (LUM-0088/LUM-0094 follow-up).

## Implementation plan

- `speaker_engine/gates.rs` — add `sparse_single_obs_same_voice(cosine, count_a, count_b, floor)`.
- `speaker_engine/mod.rs` — in `find_consolidation_candidate`, after computing centroid cosine, allow consolidation when both counts are exactly 1 and cosine clears `merge_threshold.max(MIN_ACOUSTIC_COSINE_FOR_SINGLE_OBS_MATCH)`.
- `live_transcript_buffer.rs` — extend `apply_merge_effect` to rewrite local timeline orphan ids to canonical ids.
- `live_transcript_buffer.rs` — gate local-first embedding-job enqueue by audio
  progression; retain every vendor final as text while avoiding duplicate acoustic windows.
- Add tests around the new boundary.

## Data model / migrations

None.

## Acceptance criteria

- [x] Same-voice one-observation clusters consolidate into one speaker.
- [x] Distinct one-observation speakers do not merge.
- [x] Single-observation pairs in the unsure band below 0.60 do not merge.
- [x] High managed acoustic thresholds are honored by using the effective floor.
- [x] Local-first timeline spans are canonicalized after engine merges.
- [x] Full isolated desktop replay of the owner call no longer shows runaway phantom speakers: the rail stayed at exactly three through the 568.7 s recording and the stopped meeting persisted exactly three.

- [x] Native VoxConverse `fuzfh` replay settles at exactly 3 speakers (not 5) with no vendor-only phantom rows.
- [ ] Native VoxConverse `cqfmj` 4-speaker stress replay detects both brief interjection speakers without reintroducing phantom speakers.
- [x] LUM-0090 remains open for the separate vendor-finalization latency work.
- [x] Dense-final high-cardinality replay does not repeatedly embed unchanged
  rolling local context or collapse sequential distinct speakers.

## Update 2026-07-17 — high-cardinality and short-repeat evidence

The debug desktop replays now keep the control-plane speaker ceiling at 20
instead of silently applying the legacy 6/8 plan cap. Speechmatics retained
17/20 distinct labelled readers at the measured 4 s local-context cadence;
the 2 s A/B retained only 16/20 and was rejected. Soniox retained 13/15 in the
full run without an excess-speaker cascade. A separate 34 s Soniox repeat
(`1987e6e3-…`) produced exactly two local speakers over the first two reader
turns (16 persisted rows, zero unresolved) and no provider-label ghosts.

These runs improve clean sequential precision but do not close the ticket:
both full high-cardinality fixtures miss late/tail identities, and the
expert-labelled overlapping `cqfmj` gate remains 2/4. The delayed vendor-final
path and cold-start loss are tracked in LUM-0090; no threshold is being lowered
to create a misleading lower speaker count.

## Update 2026-07-17 — acoustic-floor A/B rejected

The exact LibriSpeech 15-reader offline score reaches its first 15-cluster
count at a 0.60 acoustic floor, so this was tested live instead of being made a
blind default. It did not over-detect speakers, but the managed Soniox replay
remained 13/15 and the 20-reader Speechmatics replay fell from the 0.45
baseline's 17/20 to 16/20 with four unresolved rows (session `54449ee2-…`).
The temporary override was removed; the dashboard default stays 0.45. This
keeps the documented precision-first policy and records that offline cluster
count alone is not an acceptable tuning gate.

## Verification

- [x] `cargo test speaker_engine::gates::tests::sparse_single_obs_heal_is_precision_first -- --nocapture`
- [x] `cargo test speaker_engine::tests::sparse_single_obs -- --nocapture`
- [x] `cargo test live_transcript_buffer::tests::local_timeline_rewrites_orphan_after_speaker_merge -- --nocapture`
- [x] `cargo test speaker_engine::tests -- --nocapture`
- [x] `cargo test live_transcript_buffer::tests -- --nocapture`
- [x] `cargo check`
- [x] `cargo test audio_clock_schedules_contexts_before_a_late_cross_speaker_final -- --test-threads=1` — a 13.2 s late first final now has independent 4/8/12 s local contexts instead of collapsing two rapid turns into one first observation.
- [x] `cargo test live_transcript_buffer::tests` — 19 passed, including rolling-window backfill of five vendor fragments onto three local owners.
- [x] `cargo test speaker_engine::embedding_worker::worker_tests` — 6 passed after removing the ineffective provider-boundary experiment.
- [x] `cargo test -p lumen speaker_engine::der_eval::gate_tests -- --nocapture` — 7 passed after adding ignored-eval turn tracing.
- [x] `cargo test -p lumen speaker_engine::embedding_worker::worker_tests -- --nocapture` — 6 passed; confirms no live worker regression while the overlap spike remains unwired.
- [x] `cargo fmt --check`
- [x] `cargo check -p lumen`
- [x] Captured owner-session replay drives the production `TurnAudioTap` → embedding worker → live buffer seam with the encrypted WAV and all 42 final timestamps; baseline reproduced **9 UI speakers for 3 reported speakers** with 42/42 turns embedded and zero extraction misses.
- [x] Local-first no longer originates provisional provider clusters. The captured replay dropped from **9 to 4** speakers, proving five visible identities came from unioning provider and local namespaces.
- [x] Provider timestamps slightly ahead of captured PCM are clamped to available audio. VoxConverse `fuzfh` no longer drops its final speaker for a 12 ms end-clock skew and passes **3/3**, 5/5 turns embedded, zero misses.
- [x] Live partials without explicit speaker evidence remain pending and render **Identifying…** instead of inheriting the previous finalized speaker. Focused frontend suites: 80 passed; desktop TypeScript check passed.
- [ ] Captured owner-session replay remains red at **4/3** after removing provider phantoms; the residual four acoustic clusters have transcript durations 91.80 s, 10.08 s, 4.26 s, and 2.70 s and mutually distinct centroids (maximum pair cosine 0.225), so threshold relaxation is unsafe.
- [x] `scripts/der-real-benchmark.sh` — exact 2-speaker real-audio DER stayed perfect (best pipeline B3-F1 1.000).
- [x] `scripts/der-nspeaker-benchmark.sh scripts/der-manifest-real12.txt` — exact 12-speaker real-audio DER stayed strong (best pipeline B3-F1 0.969).
- [x] `scripts/der-shortturn-benchmark.sh` — short-turn baseline unchanged (best pipeline B3-F1 0.800), confirming no hidden segmentation/floor change.
- [x] `cargo test --bin lumen` attempted: all touched speaker/Soniox/live-buffer tests pass; full binary suite still has unrelated pre-existing timing-sensitive failures (`audio::mixer::timeline_tests::mixer_keeps_sample_count_aligned_with_realtime_feed`, and an order-dependent DB visibility flake seen once then passed isolated).

## Risks / edge cases

- Risk: merging two real one-turn speakers. Mitigation: the sparse heal requires the higher single-observation floor, never the 0.45 two-observation match floor, and only applies to both-1-observation pairs; the 0.30–0.60 unsure band waits for more evidence.
- Risk: admin raised the managed threshold to split more aggressively. Mitigation: the heal floor is `managed_threshold.max(0.60)`.
- Risk: manual/user-corrected speakers get merged. Mitigation: existing consolidation guards remain unchanged and still skip manual/manual, different names/profiles, and correction-detached clusters.

## Adversarial identity-guard audit (2026-07-14)

The new sparse 1-obs/1-obs merge path was adversarially audited for the owner-critical over-merge / manual-override defect (the standing NEXT ACTION), because it opens a merge cell where the D-SPK-1 `acoustic_veto_on_merge` cannot fire (that veto needs authority-grade centroids on BOTH sides).

- **Distinct voices cannot merge here:** the sole guard at 1-obs is the `max(managed, 0.60)` cosine floor. ResNet34 different-voice cosine is ~0.17, far below 0.60; the same 0.60 bar already gates 1-obs enrolled-name attachment (`confident_single_observation_names_immediately`), so it is an established precision threshold.
- **Manual identities are never eaten:** the name-mismatch, profile-mismatch, and two-manual guards all `continue` before the acoustic block, and rank(Manual) > rank(Auto) > rank(Anonymous) forces a manual cluster to be the CANONICAL side (an anonymous same-voice fragment folds INTO it, keeping the name).
- **General, not pair-only:** after a 1+1 heal `merge_inner` sums counts, so the canonical becomes authority-grade and any further same-voice fragments cascade-heal through the existing 2-obs path WITH the distinct-voice veto active.

Added engine-level regression tests locking these invariants at the new cell: `sparse_single_obs_never_overrides_a_manual_identity` (same-voice folds anonymous into manual, name kept) and `sparse_single_obs_distinct_voice_never_touches_a_manual_identity` (different voice never merges into a manual identity). Full `speaker_engine` (127) + `live_transcript_buffer` (17) + `transcription::soniox` (2) suites green; `cargo fmt --check`, `cargo check`, API `tsc`/relay tests/biome all clean.

## Notes / updates

- 2026-07-22 — Implemented the precision-first fix against the exact incident
  recording. Anonymous local acoustic hypotheses now remain provisional until
  they own more than 5.0 s of attributed transcript speech. This uses speech
  duration rather than embedding/row count because overlapping 4 s acoustic
  contexts can observe the same mixed handoff repeatedly without constituting
  independent evidence. Provisional hypotheses keep their words and embeddings
  for later healing, render as `Identifying…`, reserve no speaker number, and
  are removed from the durable transcript projection. Named, manually assigned,
  and voice-profile-linked identities bypass the floor. A regression also locks
  the opposite case: fifteen distinct 8 s readers must still persist as fifteen
  people.

  The full 568.7 s WAV was then replayed through the production 16→48 kHz
  streaming resampler, native 10 ms file-as-mic framing, audio-clock scheduler,
  pyannote segmentation, ResNet34 embeddings, live buffer, and durable document
  projection, using all 232 original finals and the shipping 4 s cadence / 0.55
  threshold. Result: 31 local hypotheses, **3 durable UI speakers, 3 persisted
  speakers, truth 3**.

  A second full pass routed the actual live session through Speechmatics and
  captured all 957 vendor finals. Replaying that exact capture through the
  current code found 34 acoustic hypotheses. At the initial 4.0 s floor it
  retained 11 people; inspection showed every false identity owned at most
  4.88 s while the three real identities owned 29.04 s, 268.88 s, and 60.08 s.
  Raising the floor to 5.0 s produced **3 durable UI speakers, 3 persisted
  speakers, truth 3** for Speechmatics while the Soniox capture remained 3/3.
  The 15-reader × 8 s high-cardinality regression remains durable, preventing
  the fix from imposing a three-person cap. No private fixture was added to the
  repo.

  The durable-evidence rule was then generalized so the measured 5.0 s floor
  is not a meeting-specific magic cutoff. It counts the union of attributed
  speech spans, preventing overlapping/revised finals from multiplying the
  apparent evidence. An anonymous hypothesis is promoted only after more than
  5.0 s across at least three non-overlapping finalized observations, or after
  one contiguous 8.0 s span. Named, manual, and voice-profile identities still
  bypass this gate. A
  two-context correction watermark keeps the newest live evidence provisional
  while attribution can still change; the final stop-time acoustic drain then
  evaluates the complete settled meeting. This preserves the 15-reader × 8 s
  high-cardinality gate without turning two mixed handoff fragments into a
  numbered person.

  A first fresh current-route desktop run proved why duration alone was not a
  permanent fix: it persisted seven speakers, including three false identities
  supported by only one or two finalized rows. After adding repeated-final and
  settled-evidence requirements, a second isolated current-build run recorded
  and transcribed the full 568.7 s WAV through the real Record/Stop path. The
  live speaker rail was 2 while the first two people spoke, reached exactly 3
  when the third person entered, stayed at 3 through 09:53, and showed 3 after
  stop. SQLite stored 230 finals through 565.56 s and exactly three speaker
  rows. Sixty-one fine-grained boundary finals remained deliberately
  unattributed instead of manufacturing extra people; their text was retained.

  The exact saved Soniox capture (232 finals) and the independently captured
  Speechmatics session (957 finals) both replay as **3 durable speakers for 3
  physical people**. Speechmatics commit latency measured 894 ms median and
  1.116 s p95. Pulse's initial-mount path was also hardened: transcript-only
  hypothesis ids now show `Identifying…` until the authoritative speaker list
  promotes them, so opening Pulse late cannot briefly flash Speaker 4/5 while
  the rail correctly shows three. Provisional identities are ranked behind
  confirmed people when applying a speaker budget and are excluded from live
  Assistant labels, so neither persistence limits nor chat can resurrect a
  phantom identity.

  Unit/regression verification: 137 speaker-engine tests, 40 live-buffer tests,
  focused frontend speaker tests, transcript-document test, Rust check,
  frontend typecheck, formatting, and diff checks pass. Status stays In
  Progress only because the broader brief/overlapping-speaker recall fixture
  (`cqfmj`, currently 2/4) is a separate upstream segmentation gap tracked with
  LUM-0068/LUM-0091; no unsafe threshold relaxation is included here.

- 2026-07-21 — Fresh owner/client call `Sentrana 07/21` reproduced the open P0
  at much higher severity: **3 physical speakers became 15 durable speaker rows**
  during a 568.7 s Soniox/local-first session. The local engine originated 39
  acoustic clusters at the managed 0.55 floor; the retained phantoms are mostly
  tiny transcript fragments (10 retained identities own only 0.12–3.54 s each).
  The production-model offline replay of the same WAV still yields 7 clusters
  (sizes 57/19/15/1/1/1/1) at 0.45, confirming three coherent voices plus
  boundary/singleton artifacts rather than 15 people. The existing captured-live
  harness is now pointed at the exact meeting through an explicit meeting-id
  filter and is the red/green acceptance gate. Work resumed; owner verification
  is no longer the blocker because the original audio, finals, DB, and logs are
  all available locally.

- 2026-07-17 — A clean isolated 20-reader Speechmatics replay retained 16
  durable speakers with only one 560 ms explicitly unattributed gap and no
  phantom excess. It also exposed the remaining initial-boundary mechanism:
  the first vendor final spanned 0–13.2 s across the intended 8 s speaker
  change. Local diarization previously woke only when that final arrived, so
  its first 8 s acoustic context began after the outgoing voice had already
  been partly lost. The live path now advances 4 s local contexts directly
  from the audio clock, while provider finals remain text events and only fill
  a scheduler gap. The focused regression, buffer suite, and `cargo check`
  pass; the next native replay is the acceptance test.

- 2026-07-17 — Database inspection of the post-budget 20-reader Speechmatics
  replay isolates the remaining tail defect: the last source turn has valid
  transcript rows through 158.72 s but the final 3.76 s are unassigned. Its
  stop-time local context was queued behind historical rolling contexts, so a
  bounded finalization could persist before it was embedded. The worker now
  receives that final local context on a one-slot priority lane, then keeps the
  normal queue's FIFO drain with the remaining timeout. This is a targeted tail
  coverage hypothesis; the labelled live replay remains required before marking
  the high-card gate passed.

- 2026-07-17 — The post-budget-fix Speechmatics replay retained **17/20**
  labelled LibriSpeech readers rather than eight and did not attach an unrelated
  voice-library name. This closes the hidden eight-speaker persistence-cap
  regression, but it is not an acceptance pass: eight tail fragments remained
  unassigned and three reader identities were not durable. The Soniox-supported
  15-reader replay likewise retained **13/15** with no extra people but a 3.66 s
  unassigned tail. A controlled 2,000 ms A/B then retained only 16/20 readers
  versus 17/20 at 4,000 ms, so the dashboard recommendation remains 4,000 ms.
  No acoustic threshold was loosened, since that would risk over-merging
  distinct people.

- 2026-07-17 — A corrected 20-reader LibriSpeech live replay (160 s, 20 exact
  sequential ground-truth speakers, file-as-mic, system capture disabled) made
  the remaining high-card fault deterministic. Speechmatics persisted only
  **8/20** local speakers. Database inspection showed entire valid 8 s reader
  spans with `speaker_id = NULL`, not merely a Pulse rendering error. The
  worker was draining its queue to the newest job while local-first attribution
  uses 8 s rolling windows; under inference load that discarded time windows
  permanently. One unrelated enrolled-library profile also falsely matched a
  source reader, so lowering the acoustic threshold is explicitly rejected.
  The in-progress fix preserves chronological local contexts at a measured
  4,000 ms cadence (overlapping 8 s windows) and exposes that value through
  signed dashboard configuration (LUM-0110). Acceptance remains red until a
  repeat reaches complete speaker coverage and library-match precision is
  separately verified.
- 2026-07-16 — Controlled three-reader Speechmatics replay reproduced a rolling-diarization
  boundary blip: a single outgoing word was labelled as the new speaker before a 1.3 s pause.
  Mixed provider messages are now split into contiguous word spans, and a precision guard moves
  only a one/two-word early label back to the outgoing row when the same incoming label resumes
  after at least 750 ms of silence. Regression tests cover both a real mixed handoff and this
  isolated-boundary shape. A rebuilt bundle replay remains required before closing the ticket.

- 2026-07-14 — Fresh owner Speechmatics session
  `cf5d3938-61da-4351-9c04-d47823f1cfed` reproduced **7 visible acoustic identities for 4
  reported speakers**. The engine created 23 raw acoustic clusters and consolidated many, but seven
  retained transcript evidence. One retained identity owned only two word fragments / 1.04 seconds
  in the middle of “does anybody have…”, proving that the startup-only provisional gate is too
  narrow. A precision-first general single-turn gate is in progress: short anonymous local
  hypotheses remain unnumbered until independent transcript-turn evidence confirms them. This does
  not lower the calibrated acoustic threshold or merge distinct confirmed speakers.

- 2026-07-14 — Exact YouTube A/B isolated Soniox's fifth visible speaker to a
  single 2.7-second startup cluster (`A1`, one persisted segment); the other
  four clusters align with the four working-reference voices. The existing
  precision-first startup-hypothesis projection covered only ≤2.0 s, so this
  measured warm-up fragment escaped as a numbered person. A one-turn local
  acoustic startup hypothesis through 3.0 s now remains provisional even when
  overlapping embedding windows repeatedly observe that same turn; a second
  transcript turn is required for confirmation. Provisional startup people are
  omitted from the durable transcript document and their line becomes
  unresolved so the saved UI can attach it to the next confirmed turn. Rebuilt
  Soniox smoke `54e9d897-1fa2-4773-a28c-6f7256971489` rendered one continuous
  Speaker 1 and persisted one person through 00:40. Focused live-buffer and DB
  persistence regressions pass.

- 2026-07-14 — Native labelled 20-reader replay was repeated through both
  dashboard routes using the same 160-second public LibriSpeech stress fixture.
  Speechmatics session `7e21df2b-524f-4eb0-9808-fa3a8b99c029` and Soniox session
  `3643a41e-8c8b-4018-bb33-637d88190460` did not create a cascade of persisted
  phantom identities during the observed first minute. Soniox ended with four
  confirmed active voices and one 0.4-second unassigned fragment; the fragment
  remains deliberately unassigned rather than being guessed as the preceding
  speaker. The dashboard route was restored to Speechmatics (policy v25) after
  the A/B test. This is a precision observation, not a 20-speaker recall pass.
- 2026-07-14 — Fixed a local-first attribution race in which equally-overlapping
  rolling acoustic windows could select older evidence, and prevented a later
  local window from overwriting an already-attributed final. Focused live-buffer
  suite: 24/24 green. The 20-reader offline gate remains 20/20, B3-F1 1.000.

- 2026-07-14 — High-cardinality live replay added to the release evidence. An
  official CC-BY LibriSpeech `test-clean` fixture was generated from 20 distinct
  reader IDs (8 s sequential turns, 160 s total); the exact local acoustic gate
  is 20/20 and B3-F1 1.000 at the shipping 0.45 floor. The real desktop
  Speechmatics run `95415aca-c48d-4764-a1e8-3e3278fa69cd` did **not** create
  extra speakers, but persisted only 8 acoustic clusters and incorrectly
  attached one cluster to an existing `QA Speaker Y` voice-library profile. This
  is a failed recall/identity-precision result, not a pass. The
  discrepancy isolates the live rolling-context/segmentation and library
  candidate paths from the offline clustering gate. Next: make the high-cardinality
  fixture a repeatable live gate, trace window-to-cluster coverage, and require
  a clean-profile vendor comparison before adjusting any recognition threshold.
- 2026-07-14 — First cadence build replay
  `a50fb6c5-8a6a-460a-8d7d-6447a410b49b`: coalescing local windows at 800 ms
  removed the repeated-window amplification and Pulse advanced through 19 live
  labels with no library-name match. However the finalized SQLite projection
  still retained 8 clusters. This isolates the remaining fault to selection of
  overlapping local-timeline spans during transcript attribution/persistence;
  do not call either the live UI or final speaker count a pass until the two
  projections agree against ground truth.

- 2026-07-14 — Implemented sparse single-observation acoustic consolidation and local timeline canonicalization. Focused Rust tests green. The runtime lag analysis from the owner logs still points to vendor/relay finalization (tap advances at ~1.0x; vendor-final timestamps temporarily advance at ~0.25–0.38x and plateau ~42s behind), so LUM-0090 remains the live-path latency ticket.
- 2026-07-14 — Paid, public labelled-audio vendor check: the exact 40-second, 2-speaker fixture returned
  **3 Soniox diarization speakers** (11 turns, 8.214 s batch turnaround) but **2 Speechmatics speakers**
  (4 turns, 6.034 s turnaround). This reproduces the owner-reported over-detection at the vendor layer;
  it does not invalidate the local sparse-heal regression proof. It raises the acceptance bar: run the
  result through the native file-as-mic path and demonstrate that local acoustic consolidation renders 2,
  not Soniox's 3, before returning the ticket to In Review. Until then, do not make Soniox vendor labels
  authoritative for speaker count.
- 2026-07-14 — The local-first authority fix is now the compiled/managed default under LUM-0075,
  with explicit vendor rollback retained. Post-change DER rerun stayed **1.000** locally versus Soniox
  **0.826** and Speechmatics **1.000**. This removes raw Soniox speaker count as the default UI authority;
  the remaining acceptance item is a native file-as-mic render proving the live UI settles at 2 voices.
- 2026-07-14 — Native file-as-microphone verification completed with public expert-labelled
  VoxConverse audio. `fuzfh` now settles at the correct **3/3 speakers** after rolling 8-second local
  acoustic context and backfilling every overlapping provisional row; 250 ms-collar DER was
  **0.1342** (450 ms speaker confusion; the remainder was coverage error). This closes the concrete
  5→3 phantom-speaker reproduction.
- 2026-07-14 — A harder `cqfmj` stress case (114.944 s, expert RTTM, **4 speakers**) exposed the
  precision/recall boundary: both dashboard-routed vendors finalized only **2 local speakers**.
  Soniox session `a5383799-3c2a-43b5-9398-cc3b51edf099` scored 250 ms-collar DER **0.0391**;
  Speechmatics session `1e0c62d6-32b1-47e8-aecd-54051c2b136c` scored **0.0917**. The two missed
  identities speak only 5.06 s and 2.34 s total, mostly as 0.65–1.60 s interjections. Count recall,
  not dominant-speaker assignment, is now the open defect.
- 2026-07-14 — Two vendor-boundary assists were tested and rejected: a single short-label hint made
  a false third cluster before the real interjection, while a two-span/2-second evidence accumulator
  remained at 2/4 on both vendors. The accumulator was removed. Provider labels remain completely
  outside local identity; the retained implementation is the vendor-independent rolling window +
  acoustic backfill. Next implementation must add a local brief-change detector or continuous
  diarization path with a 4-speaker regression gate, rather than trusting vendor labels.
- 2026-07-14 — Root cause pinned upstream of clustering. On `cqfmj`, the shipped pyannote turn
  projection produced 20 embeddable turns but their expert midpoints covered only **2/4 speakers**.
  The 1.60 s `spk03` interjection was reduced to a 0.658 s clear run and rejected by the calibrated
  1.2 s embedding floor; the 3.28 s `spk02` interjection at 103.25 s was absorbed into one 7.54 s
  dominant-speaker run with no change boundary. Threshold tuning cannot recover evidence that never
  reaches the embedder.
- 2026-07-14 — TDD architecture spike rejected five mixed-window variants. Offline 1.6 s / 400 ms
  sliding embeddings could form four clusters, but the real online pipeline oscillated between
  **2/4** (legacy consolidation), **5/4** (no consolidation), **3/4** (VAD-gated), and **6/4**
  (temporal forced-change); the hybrid precise+sliding path regressed `fuzfh` from 3/3 to 2/3 while
  leaving `cqfmj` at 5/4. All spike code was removed. Retained baseline is green: live-buffer 19/19,
  worker 6/6, `cargo check`, and formatting.
- 2026-07-14 — Architecture pivot: keep pyannote's local speaker streams and overlap information
  instead of flattening them into mixed fixed windows. The next slice must evaluate overlapping
  powerset windows, stitch local speaker permutations across windows, accumulate short same-local
  spans until the 1.2 s embedding reliability floor, then cluster those single-speaker embeddings.
  It must pass both native gates simultaneously: `fuzfh` exactly 3/3 and `cqfmj` exactly 4/4, with
  no vendor label input and no product patch retained until both are green.
- 2026-07-14 — Exact VoxConverse fixtures recovered locally from the Hugging Face `dia-voxconverse-test`
  mirror (`fuzfh.wav` 26.048 s / 3 speakers, `cqfmj.wav` 114.944 s / 4 speakers) and converted from
  RTTM to the harness JSON format under `.loopdriver/fixtures/voxconverse/`. The offline
  `pyannote-overlap` powerset-stitch spike was measured and **rejected**: at the default 5 s hop,
  `fuzfh` produced 3 clusters but only 2 reference speakers by midpoint (B3-F1 0.800), while `cqfmj`
  stayed at 2/4. Denser hops (2 s, 1 s, 500 ms, 250 ms) either collapsed `fuzfh` to 1-2 ref speakers
  or produced duplicate same-speaker turns; `cqfmj` remained 2 ref speakers at every hop. The rejected
  overlap source seam was removed; the only retained code change is a diagnostic
  `LUMEN_EVAL_TRACE_TURNS=1` turn/range/ref-label print in the ignored DER harness. This confirms the
  next lever must be a different evidence source (for example direct low-threshold change-point
  candidate extraction scored acoustically), not temporal stitching of pyannote local ids.
- 2026-07-14 — Real desktop Speechmatics replay exposed a provider-namespace leak even after
  local-first finals were fixed: `AddPartialTranscript` created an unused `S2/S3` row before the
  acoustic `A2` cluster. Local-first now refuses provider labels on both partial and
  `SpeakersResult` paths. A clean single-process replay stored only `A1/A2` (100 rows, two attributed
  speakers, no `S*` ghosts); focused regressions cover both paths.
- 2026-07-14 — Post-relay-fix Soniox replay ran 129 s on `cqfmj` and persisted exactly two local
  rows (`A1/A2`) with no provider ghosts or late count inflation. This passes the priority precision
  gate (no 4→6/8 overcount) but remains intentionally red on truth recall: the two brief expert
  interjection speakers are still missed (2/4). Do not loosen the acoustic threshold to force 4/4.
- 2026-07-14 — Follow-up offline evidence spike tried two non-overlap alternatives. A dense
  energy/voiced-window candidate mode (`change-candidates`, 1.6 s / 400 ms) still covered only **2/4**
  speakers on `cqfmj` and **2/3** on `fuzfh`, so raw energy windows are not sufficient. A narrower
  pyannote short-run-padding spike recovered `cqfmj`'s `spk03` interjection (3/4) while keeping
  `fuzfh` at 3/3, but still missed `spk02`. Adding dense subwindows inside long pyannote runs exposed
  the hidden `spk02` region acoustically (trace shows 103.2–106.8 s windows with up to ~1.2 s `spk02`
  overlap), but it over-split `fuzfh` (**4 clusters at 0.45**, B3-F1 0.979) and `cqfmj` still scored
  only **3 covered reference speakers**. Kept this as ignored-harness-only (`pyannote-padded` /
  `pyannote-padded-dense`) evidence; no product wiring. Next lever: select sparse candidate windows by
  acoustic novelty/change confidence rather than emitting every dense subwindow.
- 2026-07-14 — Acoustic novelty/change selection was measured and rejected rather than promoted: it
  preserved `fuzfh` at 3/3 but remained 3/4 on `cqfmj`. Primary-source review showed why: powerset
  activity masks do not separate simultaneous voices in the same mono samples. Official NVIDIA
  Streaming Sortformer v2.1 was then run locally (RTF 0.015–0.019) and passed `fuzfh` 3/3, but its raw
  probabilities stayed near zero for `cqfmj`'s hidden `spk02`; default output was 3 with a tail phantom.
  Offline Sortformer v1 also failed at 2/4. Both are rejected for product wiring.
- 2026-07-14 — Selective separation proved the missing evidence is recoverable. SpeechBrain SepFormer
  WHAMR-16k separated the 99–112 s unresolved region at RTF 0.352 CPU / 0.336 MPS. Lumen's production
  ResNet34 embedder measured the separated sources at cosine **0.215** (distinct); one source matched a
  clean `spk01` span at **0.592**, while the other formed the new identity, yielding exactly two
  clusters `[2,1]` at the locked 0.45 floor. This is an asynchronous oracle, not a live fix: 13 s takes
  about 4.5 s to process and broader windows over-split separation artifacts. Next: prototype a
  precision-gated unresolved-overlap trigger plus provisional UI state and bounded async separation;
  require paired 3/3 + 4/4 live gates before product integration. Architecture and citations:
  `docs/project/research/overlap-aware-real-time-diarization-architecture-2026-07-14.md`.
- 2026-07-14 — Owner regression reopened the release gate. The latest 154.72 s, owner-labelled
  3-speaker recording persisted six speakers; a new deterministic replay of its encrypted WAV plus
  42 captured final timestamps reproduced **9 visible identities** at the public live-worker/UI seam.
  Five were uncovered provisional provider clusters and disappeared after enforcing true local-first
  authority; the replay is still intentionally red at **4/3**. Separately, `fuzfh` exposed a 12 ms
  provider/audio tail skew that discarded its last speaker window; clamping to available PCM restores
  the labelled gate to **3/3**. `cqfmj` remains **2/4**, so no precision-only visibility heuristic is
  accepted as a complete solution. Live unassigned partials now show `Identifying…` instead of the
  previous speaker, eliminating the known-wrong 4–5 s label while evidence is pending.
- 2026-07-14 — Exact native vendor A/B exposed and closed a narrower startup split without weakening
  identity gates. Speechmatics policy v23 initially finalized `fuzfh` at **4/3**: A1 was a 1.72 s
  first-speech fragment and A2 was the following 12.76 s from the same truth speaker; A3/A4 aligned
  with truth speakers 2/3. A first-speech, one-segment, one-embedding anonymous hypothesis of at most
  2.0 s is now projected as `provisional` / **Identifying…** until a second local observation arrives.
  It is preserved internally and never force-merged. The gate anchors to first actual speech rather
  than recording time, so pre-roll silence cannot bypass it; later brief speakers remain visible.
  Rebuilt exact-app replay `8498a97d-56f1-4a95-b4c6-ac90cef2799f` passed **3/3** with clean
  Speaker 1/2/3 numbering. Soniox replay `7b20e579-4c0a-4280-b361-4d48ca774cb2` persisted only the two
  dominant recognised rows and left the unresolved 1.2 s closing tag unassigned rather than inventing
  a third person. `cqfmj` recall remains **2/4**, so the ticket stays In Progress.
- 2026-07-14 — The final precision gate is evidence-based rather than duration-only:
  a general anonymous hypothesis with one acoustic embedding and no independent
  transcript-turn support remains provisional. A first assignment is immediate,
  but changing an already-rendered first-window assignment requires two supporting
  rolling windows. The same multilingual expert-labelled `fuzfh` fixture completed
  at exactly **3/3** through both Soniox (`e7bd1b07…`) and Speechmatics
  (`23bc2440…`), without relaxing the acoustic match threshold. This directly
  covers the one-embedding phantom shape from the owner's 4→7 session; the hard
  four-speaker overlap fixture remains a separate recall failure at 2/4.

## Update 2026-07-19 — clean high-cardinality native regression passes

Fresh isolated 15-reader desktop replays exercised the full UI, vendor route,
local acoustic engine, and saved Transcript after the signed-config repair.
Speechmatics session `682d92ec-bf19-4284-99c1-1fb39c188878` and Soniox session
`6db8dbd0-a90c-4d1a-a349-a8f380847e94` each persisted **exactly 15 speakers**.
Pulse and the saved Transcript showed 15 rows/chips with no excess identity;
Soniox had zero unattributed final segments. The measured shipping controls are
0.55 acoustic match threshold and a 4,000 ms local-context cadence.

This closes the clean sequential high-cardinality regression only. The
expert-labelled overlapping/brief-speaker `cqfmj` gate and an owner noisy-meeting
run still decide whether the general no-phantom claim can be closed.

## Update 2026-07-26 — severe one-reader all-vendor native evidence

The registered severe low-SNR/echo/dropout fixture was replayed through the
fresh isolated native product path under all three managed live vendors.
Speechmatics' first pre-fix session persisted two durable anonymous owners plus
one provisional fragment for the single truth reader; those two durable owners
each had substantial time, so the exactly-one-substantial-owner convergence
gate correctly refused an unsafe merge. This remains a real acoustic
over-detection miss under this ticket, not a reason to weaken the merge veto.

After terminal projection/correlation work, the final Speechmatics session and
both Soniox/ElevenLabs sessions rendered one end-user-visible speaker, but
storage retained honest provisional fragments where evidence was insufficient.
ElevenLabs, which supplies no provider labels, formed `A1`–`A4` (three
provisional, one durable) while the header counted only the one durable speaker.
This is preferable to presenting four people, but it does not close sparse/noisy
acoustic fragmentation. Exact meetings and WER/CER are recorded in
`docs/project/audits/core-feature-all-vendor-hardening-run-2026-07-26.md`.

## Update 2026-07-25 — honest DER and bad-data audit

The full-pipeline harness was giving a false perfect result: B3-F1 scored only
turns that segmentation found and successfully embedded, so both missed
`cqfmj` interjection speakers vanished from the denominator. The harness now
computes zero-collar, overlap-aware, time-weighted DER with optimal global
speaker mapping and separate miss/false-alarm/confusion components.

At the shipping 0.45 clustering threshold:

- `cqfmj`: 4 reference speakers, 2 clusters, B3-F1 1.000 but honest DER 12.34%
  (11.12% missed speaker time);
- `fuzfh`: 3/3 clusters, DER 12.81%;
- exact-boundary 20-reader LibriSpeech mixture: 19/20 clusters, DER 17.05%.

Short-turn padding improved `cqfmj` to 11.57% DER but did not recover all four
speakers. Dense padding reached a best 9.12% on `cqfmj` yet regressed `fuzfh`
to 17.52%, so both remain harness-only. Threshold 0.60 recovered exactly 20
LibriSpeech speakers but worsened `cqfmj`; no global threshold change is
retained.

Deterministic `cqfmj` corruptions measured 13.24% DER under hard clipping,
15.46% narrowband, and 30.05% at 0 dB SNR white noise. A separate read-only
open-set test compared 20 public LibriSpeech speakers against all 18 device
profiles, clean and at 0 dB SNR: zero false accepts at both the one-observation
and authority gates. This shifts the open defect from “known names accepted
for arbitrary outsiders” to short-turn/overlap coverage and noisy
within-meeting confusion. Results:
`docs/project/audits/2026-07-25-speaker-identification-live-transcription-labelled-audit.md`.

- 2026-07-26 — **[SUPERSEDED — see the CORRECTION section below.]** ~~Vendor-independence proven.~~ The offline
  reproduction below is still valid; the counts in this note are not. The registered natural-meeting fixture (AMI `ES2002a`, 21.2
  min, four speakers — see the fixture registry) was replayed through both Soniox
  and Speechmatics. ~~Both produced exactly 20 durable clusters for four real
  speakers~~, with 198/631 (31%) and 273/1,869 (14.6%) segments left unattributed
  respectively. Soniox supplies no usable diarization and Speechmatics' labels are
  ignored in local-first mode, so an identical cluster count isolates the defect
  to Lumen's own acoustic engine. ~~This is a five-fold over-detection~~ on ordinary
  four-person meeting audio, far worse than anything the read-speech fixtures
  showed, and it needs no vendor credential or quota to reproduce. Evidence:
  `/tmp/lumen-natural-meeting-evidence/`, tracked alongside LUM-0137.

## CORRECTION (2026-07-26) — the natural-meeting over-detection figure was overstated

Earlier notes in this ticket reported "exactly 20 clusters for four speakers" and
called it a vendor-independent five-fold over-detection. **That was wrong on both
counts** and is corrected here.

- **20 is `maxSpeakers`, the configured cap**, not an observation. The engine
  created 41–44 clusters during a run and pruned to the cap, so every run landing
  on 20 was the ceiling, not a coincidence.
- **Raw `speaker` rows are not the user-facing count.** 14–16 of the 20 carry
  `match_source = 'provisional'`, which `meeting_visible_speaker_count_sql`
  deliberately excludes — the behaviour LUM-0128/LUM-0129 established on purpose.

Actual **product-visible** speaker counts against a truth of four:

| Meeting | Soniox | Speechmatics | ElevenLabs |
| --- | ---: | ---: | ---: |
| ES2002a | 6 | 6 | 8 |
| ES2004a | **4** | 9 | 6 |

The real defect is mild-to-moderate over-detection (4–9 visible against 4 true
speakers, one run exactly correct) — not five-fold. It is also **not**
vendor-independent: visible counts vary by both vendor and meeting, even though
the capped raw count did not. The earlier "identical across all vendors"
conclusion was an artifact of reading a clamped number.

The useful remaining signals: durable clusters carrying ≥30 s of speech numbered
2–4 per run, close to the true speaker count, so speech-duration is a promising
durability discriminator; and the provisional tail is large but correctly hidden.

## Offline durability sweep (2026-07-26) — a duration threshold is the WRONG fix

A model-free sweep was run over all six natural-meeting runs, asking: if a
durable-anonymous speaker additionally had to carry at least T seconds of
transcript speech to become visible, how would the count track the known truth of
four? Harness and dataset: `speaker-durability-sweep.mjs` and
`lum0103-runs.json` in `/tmp/lumen-natural-meeting-evidence/`.

| Min speech | ES2002a sx / sm / el | ES2004a sx / sm / el | Σ abs error | exact | undercount |
| ---: | --- | --- | ---: | ---: | ---: |
| 0 s (today) | 6 / 6 / 8 | 4 / 9 / 6 | 15 | 1 | 0 |
| 10 s | 5 / 6 / 8 | 4 / 4 / 5 | 8 | 2 | 0 |
| 15 s | 3 / 6 / 8 | 4 / 4 / 5 | 8 | 2 | **1** |
| 30 s | 2 / 3 / 3 | 4 / 4 / 4 | 4 | 3 | **3** |

10 s looks attractive — it nearly halves the count error with no undercount. **It
should not be shipped**, because the speech distribution shows why the count is
wrong, and it is not a noise-tail problem:

| Run | Visible | Per-cluster speech seconds |
| --- | ---: | --- |
| ES2002a / soniox | 6 | **266, 217**, 19, 15, 11, 7 |
| ES2002a / speechmatics | 6 | **446, 289**, 43, 26, 22, 18 |
| ES2002a / elevenlabs | 8 | **332, 236**, 53, 29, 22, 21, 20, 19 |
| ES2004a / soniox | 4 | 223, 121, 78, 39 |
| ES2004a / speechmatics | 9 | 334, 178, 127, 59, 9, 9, 9, 8, 6 |
| ES2004a / elevenlabs | 6 | 317, 174, 98, 48, 23, 9 |

On **ES2002a every vendor produces only TWO large clusters** carrying 89–97% of
all attributed speech — against four real participants. The remaining visible
clusters are 7–53 second fragments. So on that meeting the engine is
simultaneously making two opposite errors:

- **false merge** — four real speakers collapsed into two dominant clusters;
- **over-split** — a tail of short fragments inflating the count.

The visible count of six is those two errors partially cancelling. A duration
threshold prunes the tail and leaves the merge untouched, which is why the sweep
undercounts from 15 s: it converges on two clusters for four people. It would
make the number look better and the product worse.

ES2004a behaves much better (Soniox lands exactly 4/4), so this is
content-dependent, not a constant.

**Consequence for this ticket:** the title "over-detection" is incomplete for
natural multi-party audio. There are two failure modes and the dominant one on
overlapping speech is under-merging. Do not tune a durability threshold.

**Correct next step:** AMI publishes word-level speaker annotations separately
from QMSum. Fetching those gives per-speaker timing truth, which is what is
needed to measure attribution and DER rather than count — and to tell a genuine
merge from a lucky count. Until then, no diarization change should be attempted;
count alone cannot distinguish "right number of speakers" from "right speakers".

## End-user UI inspection of a real meeting (2026-07-26)

The first seven natural-meeting ticks verified via SQLite only and never opened
the result in the product. Doing so surfaces a user-facing problem the row counts
did not.

Opening AMI `ES2002a` (21.2 min, four real participants, Soniox route):

- **Home lists it as "6 voices"** — the over-detection reaches the user directly
  on the session list, before they open anything.
- **The Transcript header shows chips `Speaker 1` … `Speaker 6`** and
  "6 speakers · 0 interruptions".
- **The opening stretch of the transcript is entirely `Unknown speaker`.** First
  transcript row is at 3.1 s; the first row with any durable speaker is at 7.3 s;
  and of the first ten rows, four have `speaker_id NULL` and the rest belong to
  **provisional** clusters (A3, A4), which correctly render as `Unknown speaker`
  per LUM-0128/0129.
- **204 lines** for 21 minutes, heavily fragmented into single-word utterances
  ("Um.", "Uh.", "Hmm.").

Attribution coverage across the meeting, by three-minute bucket — share of rows
with no speaker at all:

| 0–3 | 3–6 | 6–9 | 9–12 | 12–15 | 15–18 | 18–21 | 21+ |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 27% | 30% | 14% | 26% | 14% | 30% | **69%** | **100%** |

So a user opening a real meeting sees a legend promising six distinguishable
speakers above a transcript where roughly a fifth to a third of lines carry no
speaker, degrading sharply to 69% and then 100% unattributed in the final
minutes. The tail collapse is the most visible part and is where a reader looks
for conclusions and next steps.

**Precision note:** an earlier reading of the screenshot as "every row says
Unknown speaker while the chips claim six" was too strong. The visible rows
genuinely had no durable speaker, so the renderer was behaving correctly. The
defect is **sparse and end-loaded attribution coverage**, not mislabelling.

### Tail attribution collapse — real, reproducible, cause unresolved

Speaker attribution degrades sharply at the end of one meeting but not the
other. Share of transcript rows with **no speaker**, by decile of elapsed
meeting time:

| Run | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| ES2002a / soniox | 40% | 15% | 30% | 13% | 25% | 21% | 15% | 28% | 35% | **95%** |
| ES2002a / speechmatics | 10% | 15% | 7% | 7% | 10% | 8% | 8% | 9% | 15% | **91%** |
| ES2002a / elevenlabs | 32% | 55% | 28% | 14% | 20% | 19% | 11% | 14% | 4% | **63%** |
| ES2004a / soniox | 14% | 4% | 45% | 42% | 19% | 42% | 5% | 24% | 16% | 28% |
| ES2004a / speechmatics | 12% | 1% | 10% | 13% | 17% | 18% | 3% | 13% | 6% | 7% |
| ES2004a / elevenlabs | 33% | 36% | 28% | 34% | 11% | 15% | 13% | 24% | 15% | 9% |

All three vendors collapse on ES2002a; none does on ES2004a. So it is
vendor-independent (consistent with the engine being local) but
**content-dependent**. It matters disproportionately because the end of a
meeting is where decisions, owners and next steps are agreed.

Three hypotheses tested, two eliminated:

1. **Post-audio silence inflating the last decile** — ruled out. Only 0–4 rows
   in any run start after the audio ends; transcript segments stop with the
   audio. The final decile is real speech.
2. **Rapid short closing backchannels defeating the engine** — ruled out as a
   sufficient explanation. Both meetings end in the same way ("Okay." /
   "Mm-hmm." / "Yeah.") and both shorten similarly in the last decile
   (ES2002a 1053→655 ms, ES2004a 878→624 ms), yet only one collapses.
3. **The local acoustic embedder stops producing windows near the end** —
   **unresolved, and the current best lead.** On ES2002a the last logged
   embedder activity is at tap ≈1,064 s against 1,272.6 s of audio — roughly
   209 s of silence in the log covering exactly the collapsed region. On
   ES2004a logged activity continues to ≈1,035 s against 1,049.4 s of audio.
   **This is suggestive, not conclusive:** those log lines are caption-lag
   *warnings*, so their absence is equally consistent with the embedder simply
   catching up and having nothing to warn about.

**Blocked on instrumentation.** Distinguishing "the embedder stopped" from "the
embedder was healthy and quiet" requires a debug log of every
`record_local_speaker_segment` span with its time range. The LUM-0133
investigation independently asked for the same thing. Two separate lines of
enquiry now converge on it, which makes local-speaker-timeline instrumentation
the highest-leverage next change in this area — and it is a pure logging
addition, so it carries none of the regression risk that sank the earlier
attribution fix.

### SUPERSEDED — the tail collapse was drain time, not content

The "content-dependent tail collapse" analysis above is **superseded by
LUM-0139**. New instrumentation showed the local acoustic timeline simply trails
the transcript, and the variable separating the runs was the replay's post-audio
drain before Stop (129–155 s → 63–95% tail loss; 282–314 s → 7–28%), not the
meeting. Hypothesis 3 (the embedder not keeping up) was correct; hypotheses 1 and
2 remain correctly ruled out. The product defect is real — Stop waits for vendor
finalization but not for the local acoustic engine — and is now tracked in
LUM-0139.

### The "SUPERSEDED" note above is itself withdrawn (2026-07-26)

LUM-0139's drain-time explanation was refuted by a controlled test that held
meeting and vendor fixed and varied only drain (46.5 s vs 281.5 s): last-decile
attribution was 32% vs 28% — no collapse — and the acoustic timeline reached
within 1.4 s of the end of audio, so the engine was not behind.

The earlier six-run correlation was a **confound**: drain time and meeting
identity were perfectly collinear across those runs. The tail collapse is
therefore meeting-specific after all, exactly as first recorded, and its cause is
**still unknown**. Hypotheses eliminated so far: post-audio silence, closing
backchannel shortening, embedder lag, and missing stop-time drain.

Three successive hypotheses in this area have now been wrong. The lesson is to
stop hypothesising from aggregate counts and get **per-speaker timing truth**
(AMI word-level annotations) so attribution can be measured directly instead of
inferred.

### RESOLVED (2026-07-26) — the tail collapse was an unannotated-region artifact

Cause found, using AMI per-speaker timing truth rather than another inference.
**ES2002a's annotated speech ends at 1,109.5 s but its recording runs to
1,272.6 s.** My decile analysis therefore placed 163 seconds of unannotated
post-meeting chatter into the final decile. The vendors transcribed it correctly
(it is real speech), and the acoustic engine largely declined to attribute it —
off-mic, overlapping, people packing up.

Recomputed over the **annotated** meeting only, the last decile of actual speech
is 35% / 12% / 5% unattributed for Soniox / Speechmatics / ElevenLabs — in line
with each run's mid-meeting rate. **There is no tail collapse and no defect
here.** ES2004a never showed one because its recording has no post-meeting tail
(0.7 s).

That closes a thread which produced four wrong explanations (post-audio silence,
closing-backchannel shortening, embedder lag, missing stop-time drain) and one
retracted P1 ticket (LUM-0139). All four were inferred from aggregate counts; the
answer came in one step from ground truth. The AMI annotations are now registered
and should be the first tool reached for in this area, not the last.

## First real speaker-attribution measurement (2026-07-26)

With AMI per-speaker timing truth registered, attribution can finally be measured
instead of inferred from cluster counts. Harness:
`attribution-score.mjs` in `/tmp/lumen-natural-meeting-evidence/`.

Share of scored speech time, restricted to each meeting's annotated span:

| Meeting / vendor | Correct | Confused | Unattributed | Clusters mapped to a real speaker | Unmapped clusters |
| --- | ---: | ---: | ---: | ---: | ---: |
| ES2002a / soniox | **82.4%** | 11.8% | 5.8% | 4 | 13 |
| ES2002a / speechmatics | 71.2% | 19.1% | 9.8% | 4 | 12 |
| ES2002a / elevenlabs | 69.1% | 23.8% | 7.1% | 4 | 15 |
| ES2004a / soniox | **84.9%** | 9.4% | 5.7% | 4 | 16 |
| ES2004a / speechmatics | 72.9% | 16.5% | 10.6% | 4 | 16 |
| ES2004a / elevenlabs | 75.0% | 18.5% | 6.5% | 4 | 15 |

Three results, in order of how much they change the picture:

1. **Roughly one line in five is attributed to the wrong person** (confused
   9.4–23.8%), with a further 5.7–10.6% unattributed. Correct attribution is
   **69–85%**. This is the first hard number for the speaker feature and it is
   well below what the clean read-speech fixtures implied.
2. **The engine does find the right four people.** In all six runs exactly four
   clusters map onto the four annotated speakers. Over-detection is real — 12–16
   further clusters exist — but the dominant clusters are correct, so the fix
   direction is absorbing fragments into the right owner, not finding speakers.
3. **Attribution accuracy inverts the transcription ranking.** Soniox is the
   *least* accurate transcriber (0.208/0.211 WER) but the *best* attributor
   (82.4%/84.9%); ElevenLabs is the best transcriber (0.162/0.161) and among the
   worst attributors (69.1%/75.0%). Identity is local-first and vendor-agnostic,
   so the vendor is influencing attribution only through how it segments rows —
   **the mechanism is not established and is deliberately not asserted here.**
   Row counts alone do not explain it: on ES2002a Soniox emitted 631 rows,
   Speechmatics 1,869 and ElevenLabs 261, which is not monotonic with accuracy.

**Method boundary.** This is not DER. AMI annotates overlapping speech; this
scores each transcript row once against the truth speaker holding the most time
in its span, which is what a user sees but penalises a system that correctly
picks the quieter of two simultaneous talkers. Rows outside the annotated span
are excluded, since there is no truth there.

**Consequence for routing.** The vendor trade is now two-dimensional: ElevenLabs
buys ~22% relative transcription accuracy for +225% cost but appears to *lose*
10–15 points of attribution accuracy against the cheapest option. Any routing
decision should weigh both, and the mechanism behind the inversion should be
understood first.

### How much is a fragment-absorption fix actually worth?

The measurement above says the engine finds the right four speakers and the
excess clusters are fragments, so the obvious fix is absorbing fragments into
their true owner. Before building that, an oracle bound: let **every** cluster
join whichever truth speaker it shares most time with — something no runtime
system can do, since it peeks at the answer. That is the ceiling.

| Meeting / vendor | Measured | Oracle ceiling | Headroom | Residual confusion | Unattributed floor |
| --- | ---: | ---: | ---: | ---: | ---: |
| ES2002a / soniox | 82.4% | 87.6% | 5.2 pt | 6.6% | 5.8% |
| ES2002a / speechmatics | 71.2% | 77.6% | 6.4 pt | 12.6% | 9.8% |
| ES2002a / elevenlabs | 69.1% | 82.6% | **13.5 pt** | 10.3% | 7.1% |
| ES2004a / soniox | 84.9% | 87.5% | 2.6 pt | 6.8% | 5.7% |
| ES2004a / speechmatics | 72.9% | 79.8% | 6.9 pt | 9.6% | 10.6% |
| ES2004a / elevenlabs | 75.0% | 82.7% | 7.7 pt | 10.8% | 6.5% |

Three conclusions, all decision-relevant:

1. **Fragment absorption is worth 2.6–13.5 points, averaging about 7.** Real, but
   not transformative. A perfect implementation moves attribution from 69–85% to
   78–88%.
2. **The ceiling is ~88% and remarkably flat across vendors and meetings.** Even
   with a perfect merge, 6.6–12.6% stays confused and 5.7–10.6% stays
   unattributed. **About one line in eight would still be wrong.** Anyone
   planning this work should not expect it to make speaker attribution feel
   solved; that needs a change to segmentation or embedding, not merging.
3. **ElevenLabs has by far the most to gain** (13.5 pt and 7.7 pt versus 2.6–6.9
   elsewhere). Its weak attribution is disproportionately fragmentation rather
   than genuine confusion — which is a concrete, testable lead on the still-open
   question of why the transcription and attribution rankings invert.

Harness: `oracle-merge.mjs` in `/tmp/lumen-natural-meeting-evidence/`. The oracle
is deliberately unachievable; treat it strictly as an upper bound, not a target.

### Mechanism found — row granularity caps attainable attribution

The open question was why transcription and attribution rankings invert. Answer:
a transcript row receives exactly one speaker, so any row spanning a real speaker
change is **structurally unattributable**, and vendors differ enormously in how
often that happens.

| Meeting / vendor | Avg row | Rows spanning 2+ real speakers | Speech time in those rows | Attribution |
| --- | ---: | ---: | ---: | ---: |
| ES2002a / soniox | 1.09 s | 20% | 50% | 82.4% |
| ES2002a / speechmatics | 0.55 s | 17% | 19% | 71.2% |
| ES2002a / elevenlabs | 3.48 s | **52%** | **73%** | 69.1% |
| ES2004a / soniox | 0.84 s | 19% | 51% | 84.9% |
| ES2004a / speechmatics | 0.54 s | 22% | 25% | 72.9% |
| ES2004a / elevenlabs | 2.87 s | **48%** | **64%** | 75.0% |

**More than half of every ElevenLabs row contains two or more people**, covering
64–73% of its speech time. That is not a clustering failure and no amount of
better embedding or fragment merging can repair it: the row is the wrong unit.

This reframes three tickets at once:

- **LUM-0133** (turn-boundary word leakage) is not an occasional boundary slip.
  On ElevenLabs it affects roughly half of all rows. The earlier attempt to fix it
  by sub-splitting Speechmatics finals was aimed at the smaller instance of the
  problem, and its regression is less surprising in this light.
- **LUM-0103** cannot reach good attribution on ElevenLabs-class segmentation by
  improving clustering, which is what the ~88% oracle ceiling was already hinting
  at. Row-level attribution has a hard limit set by the vendor's segmentation.
- **LUM-0130's schema-v3 lexical evidence is the enabler for the real fix.** Every
  final now persists bounded per-word timings, so attribution can be resolved
  **below** the row — assigning each word to the acoustic owner at its own
  timestamp and splitting the row where ownership changes. That capability was
  built for reliability calibration; it turns out to also be the prerequisite for
  fixing attribution properly.

Caveat: Soniox spends ~50% of its speech time in multi-speaker rows yet still
attributes best, so row-spanning is clearly not the only factor — it bounds
accuracy without fully determining it. Do not treat this as a complete model.

## TS3004a live UX reproduction (2026-07-28)

The third natural-meeting baseline reproduces a more severe **live user-facing**
form of the defect before terminal convergence:

- fixture: official AMI `TS3004a`, four true speakers, Twente cohort;
- route/root: managed Soniox /
  `/tmp/lumen-ts3004a-soniox-PRCv6u`;
- at Pulse 20:30, expanded Captions exposed at least **55 distinct voice
  labels, `Voice A` through `Voice BC`**, alongside promoted `Speaker N` rows
  (the earlier checkpoints reached `Voice V` at 05:01, `Voice Z` at 07:22 and
  `Voice AJ` at 10:01 and `Voice AV` at 14:52);
- most rows were explicitly rendered `Unknown speaker`; this count comes from
  the real accessibility tree and visible Captions, not the `maxSpeakers`
  setting or a raw `speaker` table count;
- examples include one-utterance identities for `I do`, `Yeah`, `Come on`,
  `Help, help, help`, `Test, test`, and punctuation/fragment rows;
- the raw acoustic log had already created A1–A23 by roughly 03:00, while the
  product UI surfaced the corresponding provisional voice churn instead of
  coalescing it into four stable session people.

The first code-path audit isolates why the existing visibility budget does not
protect Captions:

- the signed managed configuration correctly says `maxSpeakers: 20`;
- `speakers_list` and transcript-document persistence already call
  `snapshot_speakers_for_ui_limited(max_visible)`;
- `useVoiceTagResolver`, however, derives an unlimited append-only order from
  every raw final-sentence `speakerId`, including ids the authoritative limited
  speaker projection has rejected;
- `voiceTagLabel` intentionally continues past Z (`AA`, `AB`, …), so the
  accessibility layer faithfully exposes the unbounded internal churn.
- the same live tree retroactively healed some early rows to `Speaker 3` and
  `Speaker 4` by 14:34, proving the authoritative projection is converging even
  while the append-only raw-id tag history continues spending new identities.

Any repair must preserve simultaneous unnamed-speaker differentiation and
stable tags for accepted clusters. The likely seam is to make the authoritative
evidence-ranked live speaker projection gate tag eligibility while retaining
append-only letters for ids that were actually admitted; do not merely hide
all unnamed speakers or silently recycle a letter onto a different person.

This does not supersede terminal attribution scoring: the full 22-minute run is
being preserved to measure how much Stop-time convergence repairs. It does show
that a user following the meeting live faces an identity list at least 13.75
times the truth, even if the saved session later prunes it. Release acceptance
therefore needs a separate **maximum live visible voices** gate, not only a
terminal speaker-count gate.

Terminal Stop did prune aggressively but did not reach truth:

- 64 raw acoustic clusters originated during the run;
- the signed 20-speaker persistence budget retained 20 used ids;
- five non-provisional speakers remained product-visible and the native session
  header reported **5 speakers for truth 4**;
- 243/638 transcript rows were null-speaker and another 62/638 were
  provisional; user-visible scored speech was 71.78% correctly attributed,
  17.25% confused and 10.97% unattributed.

Thus Stop-time convergence reduces 55+ live voice labels to five displayed
speakers, but it neither repairs cardinality nor makes the interim experience
acceptable. Both the live-label ceiling and terminal attribution gate fail.

The next unchanged-bundle vendor leg proves the live churn is not Soniox-only.
On the isolated Speechmatics route for the same four-speaker TS3004a truth,
expanded native Captions had spent Voice A–D by 00:24 and reached **Voice N by
01:27**, Voice X by 02:28, and **Voice AJ by 08:57** (with rows simultaneously
promoted to `Speaker 1`–`4`). Short fragments such as `I do`, `Yeah`,
`Help, help, help`, `Wow`, and `Okay` again consumed separate provisional
identities. Continue counting the maximum through terminal Stop, but this
36-label/four-truth checkpoint already reproduces and outpaces the equivalent
Soniox churn through a second live vendor.

At 10:46 the same uninterrupted Speechmatics run had reached **Voice AU** (47
spent voice tags) and had already promoted **Speaker 5** for the four-person
truth. The production log had created acoustic fallback clusters through
`A51` by 11:29. The saved native screenshot is
`/tmp/lumen-ts3004a-speechmatics-live-1046.jpeg`.

Every fallback creation log says `acoustic-first cluster ... created
(label-less vendor)`, but source audit shows this wording is **not evidence
that Speechmatics omitted diarization**. In local-first mode,
`push_final_segment_with_lexical_evidence` retains the provider label for
correlation while the embedding job deliberately passes `String::new()` so
vendor labels cannot seed local acoustic identity. The log therefore proves
the local-first clustering branch ran, not what arrived on the wire. The
shipped handshake/parser still match Speechmatics' documented
`results[*].alternatives[0].speaker` contract, but no provider-payload claim may
be made without separate bounded/redacted instrumentation.

### In-progress live-tag containment (not yet rebuilt/replayed)

The unchanged baseline bundle must finish first, but the source now contains a
test-first containment for the independently proven UI amplification:

- `mergeVoiceTagOrder` admits only ids present in the authoritative
  evidence-ranked `speakers_list` projection and never spends beyond the
  effective managed/local `maxSpeakers` budget;
- both live surfaces pass the same raw grouped finals, authoritative eligible
  id set and effective budget;
- an internal hypothesis rejected by that projection renders `?`, exposed to
  assistive technology as `Unresolved voice`, rather than manufacturing a new
  Voice AA/AB identity;
- admitted ids remain append-only and are never recycled when the ranked
  projection rotates; an id can progress from unresolved to a stable letter
  after backend admission.

Verification on the working tree: focused voice-tag suites **43/43**, complete
desktop Vitest **899 passed / 1 skipped**, desktop TypeScript check clean, and
Biome clean on the six touched files. This is deliberately still **In
Progress**: rebuild the desktop, replay a churn-heavy labelled fixture, assert
`max_distinct_stable_voice_tags <= effective maxSpeakers`, verify both Pulse
and main-window agreement across a Captions remount, and confirm that `?` is
understandable in all three themes before treating the containment as shipped.

### Speechmatics TS3004a terminal result

The unchanged baseline was stopped through the real Pulse control 18 seconds
after source exhaustion. It reached `A80` in the acoustic log and persisted a
far worse result than the earlier checkpoint suggested:

- `complete / speechmatics_end_of_transcript`, 1,365,280 ms sent, zero dropped
  audio and no degradation signal;
- 1,935 transcript rows, 20 used speaker ids, 411 null-speaker rows and 51
  provisional rows;
- **13 terminal-visible speakers for four truth speakers** (native header and
  extracted document agree), nine visible clusters beyond the four optimally
  mapped truth owners;
- user-visible attribution: **57.00% correct, 20.83% confused and 22.17%
  unattributed** across 808.19 s of scored speech;
- transcript coverage 14,080–1,331,640 ms; the source is 1,345,322.625 ms, so
  the terminal transcript ends about 13.68 s before source end even though the
  completion barrier is `complete`;
- reports:
  `/tmp/lumen-ts3004a-speechmatics-native.json`,
  `/tmp/lumen-ts3004a-speechmatics-score.json`,
  `/tmp/lumen-ts3004a-speechmatics-attribution.json`, and
  `/tmp/lumen-ts3004a-speechmatics-fragile.json`.

For comparison, the same fixture under Soniox ended with five visible speakers,
71.78% correct attribution and 10.97% unattributed. Speechmatics therefore adds
eight visible phantom identities, loses 14.78 points of correct attribution
and doubles unattributed speech on this run. The segmentation/local-attribution
interaction is release-blocking until explained and rerun; the local-first log
alone does not locate the fault upstream.

### ElevenLabs TS3004a live checkpoint

The unchanged baseline's third-vendor leg reproduced the frontend identity
amplification immediately. At 01:15, the expanded native Captions panel had
already spent **Voice A through Voice I** for four-person truth, interleaved
with `Speaker 1` and plain `Unknown speaker`. ElevenLabs realtime does not
supply diarization, so this lane depends entirely on the local acoustic
projection; the raw hypothesis stream is still being mistaken for nine
user-facing identities before authority converges. Screenshot:
`/tmp/lumen-ts3004a-elevenlabs-live-0115.jpeg`.

This is pre-terminal evidence only. Do not compare terminal speaker count or
attribution until the full fixture drains and the extracted database is scored.
It nevertheless independently validates the source-side tag containment's
vendor-agnostic requirement: a stable tag must be admitted by the
evidence-ranked speaker projection, not by merely appearing in raw finals.

## 2026-07-28 — Recurrence on two real owner meetings: turn structure is the driver

The owner reported many "Unknown Speaker" lines after two real meetings. Both had
four speakers, the same build, the same vendor (`live_soniox`), the same day, and
both seeded the same 23 enrolled voices with one engine init each. One meeting
named 4/4 speakers; the other named only 2/4 and had 2.1× the null rate.

**The discriminating variable is conversational turn structure, not the voice
library.** Convention stated per row; all figures from the persisted documents.

| metric | AI Demo Review (good) | Sentrana (bad) |
| --- | ---: | ---: |
| median persisted final span | 1800 ms | **1200 ms** |
| rows ≤3 whitespace words | 25.6% | **46.8%** |
| speech density (Σ seg dur ÷ wall) | 80.6% | **60.7%** |
| speaker changes per wall-minute | 2.4 | **4.4** |
| single-observation match verdicts (0.60 tier) | 24% | **53%** |
| median best-cosine of unnamed clusters | 0.416 | **0.352** |
| recognition events / retro-label heals | 23 / 19 | 4 / 1 |

The chain is mechanical and self-reinforcing: short turns → fewer spans clear
`MIN_TURN_SAMPLES` (`segmentation.rs:311` **discards** rather than pads) →
clusters stay at one observation → they face the **higher 0.60 single-observation
floor** with a noisier centroid → fail → a fresh cluster forms on the next turn.

**The unnamed clusters are mostly fragments of people already named in the same
meeting**, not unenrolled strangers: 57/92 (62%) of "no confident library match"
verdicts had their nearest library voice be one of the three profiles already
named in that meeting. Seven distinct clusters pointed at one profile at
0.568 / 0.556 / 0.519 / 0.496 / 0.493 / 0.492 / 0.491 — all just under the floor.
The Demo meeting's *successful* matches include 0.551, 0.553, 0.575, 0.577,
0.581, so **the true-match distribution sits right on the floor**. Any change to
`gates.rs:217` (0.45 compiled, 0.55 managed) or `gates.rs:234` (0.60 single-obs)
needs a DER/precision measurement first — do not simply lower it.

Counter-evidence not dismissed: a prior instance of the same meeting series
(`441b3c9a`, 07/21) carries 12 `unknown` rows never named, so at least one
recurring participant has never been enrolled. Cluster→human mapping is not
resolvable offline, so the answer is **both** — floor-adjacent fragmentation
*and* a genuinely unenrolled voice — and the fix is not either/or.

**Ruled out with evidence:** meeting length (the worse meeting is *half* as long —
anti-correlated); enrollment (both seeded 23); vendor/language/build; and caption
lag (Demo median 56.5 s vs Sentrana 4.9 s — strongly anti-correlated, so the
LUM-0090 latency defect is **not** the driver of null attribution).

**Also found, and split out as LUM-0146** because it is a different defect: 33 and
36 rows per meeting were attributed live and then **stripped to NULL at
persistence** by a UI display budget, accounting for 80–82% of all null audio.

**Retracted mid-investigation, recorded so it is not repeated:** a first pass
filtered the rotated log by time-of-day only and concluded "Sentrana restarted 3×
mid-meeting, library shrank 23→16". Those lines belong to Sentrana **07/21**.

**Gap worth its own work:** retro-labelling exists and works
(`apply_acoustic_recognition` → `merge_inner(..., "acoustic_relabel_heal", ...)`,
`mod.rs:1032`) but **only ever fires live**. There is no post-meeting recognition
sweep, so a cluster that never independently clears the floor stays anonymous
forever even though its pooled embeddings might match.

## 2026-07-29 — the acoustic timeline is now observable; the floor is a MINORITY cause

The recurring block in this area ("sub-row acoustic decisions are not
observable offline") is closed. `speaker_engine/subfloor_probe.rs` (new,
`#![cfg(test)]`, `#[ignore]`d, RTF ≈ 0.05) replays a 16 kHz WAV through the
exact production seam — the live worker's non-overlapping `[k·4s, (k+1)·4s)`
local-context schedule, the same `PyannoteSegmenter`, the same
`SpeakerEmbedder` — and dumps **every** run pyannote produces: single-speaker
(kept vs floor-discarded), overlap (`popcount ≥ 2`) and silence (`mask == 0`),
plus a padded-to-floor embedding for each discarded run. Supporting:
`segmentation.rs::mask_runs_unfiltered()` (`#[cfg(test)]`), verified
behaviour-preserving (identical single-speaker run counts).

**Harness validated before any conclusion:** the decrypted recording shares a
clock with the persisted transcript (best offset **0 ms** over a ±3 s sweep;
attributed-row coverage 90.9% / 89.8%), and the offline replay at the compiled
0.45 floor reproduces the persisted cluster-size distribution
(881.7/727.6/102.0/79.4 vs persisted 786.1/691.9/104.6/71.0; and
432.6/313.3/6.9/4.7 vs 403.9/250.8/6.7/1.9).

### What the floor actually costs

| meeting | pyannote single-speaker runs | kept | **discarded (<1.2 s)** | kept speech | **discarded speech** |
| --- | ---: | ---: | ---: | ---: | ---: |
| `a6ee2513` (2215.24 s) | 817 | 564 | **253 (31.0%)** | 1 860.30 s | **118.39 s (5.98%)** |
| `0e2e0bee` (1189.96 s) | 496 | 268 | **228 (46.0%)** | 795.07 s | **103.98 s (11.57%)** |

40% of discarded runs are under 300 ms. The meeting the owner complained about
more discards 2× the fraction — independent corroboration of the turn-structure
finding recorded above.

### Cause of every unattributed line (the four causes partition the audio)

| cause | `a6ee2513` (53 NULL lines) | `0e2e0bee` (64 NULL lines) |
| --- | ---: | ---: |
| a **kept** run existed — engine had an owner, row still NULL (**LUM-0146**) | **21 (40%)** | 16 (25%) |
| **sub-floor** discard (this ticket) | 8 (15%) | 17 (27%) |
| **overlap**, popcount ≥ 2 (LUM-0068) | 9 (17%) | 4 (6%) |
| pyannote **silence** | 15 (28%) | **27 (42%)** |

By NULL-row *time*: kept-covered 60.1% / 65.1%, sub-floor-only 15.1% / 21.0%.
All conventions agree: **the floor is a minority cause.**

### The dominant population is degenerate vendor timestamps — measured

Reading the PCM under the silence-bucket line spans: median span **60 ms**,
median RMS **≈0.0005 (−66 dBFS)**, **11/15 and 22/27 below the embedder's own
0.0018 RMS gate**, text 3–13 characters. Sized across all NULL rows:
**70/97 (72%) and 74/94 (79%) are ≤250 ms finals**, and **37/73 and 57/88**
rendered "Unknown speaker" lines are made *entirely* of such rows.

At the timestamp these rows carry, the recording is silent. The words are real;
the timestamps are degenerate. **No acoustic change can attribute them**, and
"Unknown speaker" is the correct rendering. The safe remedy is timestamp repair
upstream (LUM-0130 already persists per-word timings — widen a degenerate
final's span to its own words' extent before attributing), in
`transcription/**` / `live_transcript_buffer.rs`.

### Three candidate fixes, all measured. Tier 2 = AMI truth (control: 87.5–93.8%)

**(a) Pad the sub-floor run to the floor with real adjacent audio, embed,
attach.** Correct at the honest 0.60 single-observation gate: **94.8% / 89.2% /
86.8%** (max-overlap) and 98.1% / 97.2% / 95.5% (exclusive) on ES2002a /
ES2004a / TS3004a. Contamination is *not* dominant — median padded-window
overlap with the nearest kept run is 10.6% / 4.9% and median cosine to it is
0.394 / 0.331, below the same-voice p10 (≈0.52). **But tier-1 payoff is 1 and 2
lines of 73 and 88** at 0.60 (−7 / −9 even at the loosest 0.45/any setting).
And a padded turn that misses the gate would go on to *create a cluster*, so any
implementation needs a new **attribution-only** embedding mode (may join an
identity, may never originate one) or it re-opens this ticket's own
over-detection defect. **Not shipped.**

**(b) Attribute without embedding — same cluster owns the kept run before AND
after.** 100% / 100% / 63.6% correct at a ≤750 ms bracket, but fires on **2 and
1 rows** of the owner's meetings. Unbounded bracketing collapses to 57–89%.
Not worth building.

**(c) Widen the acoustic query around a degenerate final — CATEGORICALLY
REJECTED.** It is the biggest lever found (`a6ee2513` 73→54, `0e2e0bee` 88→54
at ±1000 ms, i.e. −26% / −39%) and it is **0–16% correct** against AMI truth at
every window (500/1000/1500/2500 ms) and every duration cut-off, while the
control scores 87.5–93.8%. Mechanism: a short utterance is a backchannel, and a
backchannel comes from a *listener*, not from the speaker holding the floor.
**This would have shipped on a line count and put the wrong name on ~9 of every
10 recovered lines**, propagating into the recap and the assistant. Any future
"infer a short row's speaker from its neighbours" proposal is refuted by this.

### W2 §7's fragment-merge idea is unavailable on this data

Fragment-cluster → dominant-centroid cosine (0.45 clustering): best values
0.679 … 0.104 (`a6ee2513`, 20 fragments) and 0.491 … 0.063 (`0e2e0bee`, 19).
**Only 2/20 and 0/19 clear the same-voice p10 (≈0.52); only 2/20 and 1/19 clear
0.45.** Reference distributions from the same data: same-voice p10/p50/p90
0.522/0.659/0.772 and 0.535/0.676/0.774; different-voice p10/p50/p90
0.024/0.194/0.356 and 0.031/0.157/0.297 — **the 0.45 compiled floor sits in the
valley**, an independent re-validation. Merging fragments would need ~0.35,
below the different-voice p90.

**Lead, flagged not asserted:** at the managed **0.55** the replica splits
`a6ee2513` into top-4 clusters with **two at cosine 0.796** with each other
(above the same-voice p50), where 0.45 keeps all four mutually ≤0.339. This is a
simplified greedy replica without the production consolidation/heal gates, so it
is a candidate for a controlled native A/B, not a claim about shipped behaviour.

### Gates

No product code path changed — the entire diff is `#[cfg(test)]`, so WER is
unchanged by construction rather than by measurement. `cargo check
--all-targets` clean with **no new dead-code warnings**; `cargo test -p lumen
speaker_engine` → `test result: ok. 144 passed; 0 failed; 10 ignored`;
`cargo test -p lumen` → `test result: ok. 900 passed; 0 failed; 13 ignored`;
`cargo fmt --check` clean. Owner `~/.lumen/lumen.db` mtime `1785256387` /
66 162 688 bytes unchanged. Full evidence, including what could NOT be measured:
`docs/project/handoffs/session5/W8-subfloor-turns.md`.

### Acceptance criteria touched

- The `cqfmj` 4-speaker recall gate is **unchanged** (still 2/4) — nothing here
  alters segmentation or thresholds.
- No criterion is newly ticked. The sub-floor line of enquiry is **measured and
  closed as not-worth-fixing-yet**; the ticket's remaining owner-visible defect
  is in LUM-0146 and in the degenerate-timestamp path, not in this floor.
