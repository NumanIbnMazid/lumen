# LUM-0103 — Sparse-observation speaker over-detection under live lag

**Status:** In Progress
**Track:** desktop-quality  
**Priority:** P0  
**Owner:** Unassigned  
**Created:** 2026-07-14  
**Updated:** 2026-07-22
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
