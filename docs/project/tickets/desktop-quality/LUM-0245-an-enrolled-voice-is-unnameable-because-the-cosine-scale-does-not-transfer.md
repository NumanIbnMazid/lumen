# LUM-0245 — An enrolled voice is unnameable because the cosine scale does not transfer

**Status:** In Progress
**Issue:** #309
**Track:** desktop-quality
**Priority:** P0
**Type:** bug
**Owner:** Unassigned
**Created:** 2026-08-27
**Updated:** 2026-08-27
**Landed:** <not merged — six commits through commit `b3d3aa4e` on `fix/lum-0244-live-speaker-transcription`>
**Related:** LUM-0231, LUM-0244, LUM-0192, LUM-0206, LUM-0230, LUM-0073, LUM-0064

## What the owner sees

> Sometimes when a speaker name is already in the library but still not identifying that
> speaker and naming as Speaker 1, 2 etc... instead of Speaker Name. Still a lot of speakers
> are identifying as Unknown speakers and it happens more when transcription chunk is small.

## Why every previous round missed it

Every shipped gate measures public labelled corpora (LibriSpeech, AMI) or registered vendor
captures. Those legs were green while real field meetings failed, because they do not
reproduce the owner's acoustic condition. This ticket measures the failing condition itself:
`speaker_engine/owner_replay.rs` replays the owner's own recorded meetings through the exact
production embedder against their exact enrolled library. It is `#[ignore]`d, reads only local
private data, and prints no transcript text and no names.

## The measurements (2026-08-27, a five-meeting field replay)

Library: 32 profiles, all embedded under the current model tag, one user scope, 0 negatives —
so "library empty / stale tag / mis-scoped" is refuted.

**1. The cosine scale does not transfer.** `gates.rs` documents the calibration assumption in
its own comment: a genuine same-voice match "sits ~0.97". On real field recordings the
same-voice score for a cluster's own profile runs **0.610 – 0.970**, and their most prolific
speaker — **1326 s (22 minutes) of speech, 406 turns folded into one centroid**, the best
evidence the engine can ever hold — reaches **0.647**. A short single turn scores lower still,
so `MIN_ACOUSTIC_COSINE_FOR_SINGLE_OBS_MATCH = 0.60` asks a 2-second utterance to beat what
22 minutes achieves. That is why an enrolled person renders as "Speaker N", and why it is worse
on small chunks. The ORDERING transfers fine (0.647 best vs 0.368 runner-up is a clean
separation) — only the SCALE does not.

**2. Two duplicate enrolled profiles make a real speaker permanently unnameable.** Two of the
owner's 32 profiles sit at cosine **0.972** — the same person enrolled twice. Under the 0.05
runner-up margin, even a perfect 1.000 self-match leaves 0.028 and fails. Observed live in
meeting the 28-minute meeting: a speaker with **472.9 s and 155 turns** scored cos 0.948 with a 0.010
margin and was **refused**; the owner had to name them by hand (`match_source = manual`).

**3. A name, once attached, is never re-verified.** `eligible_for_acoustic_naming` re-checks
only `Anonymous` clusters and still-thin `Auto` ones, so a name that reaches authority is
frozen. Measured mislabels that persisted to the saved meeting: the 41-minute meeting a 10.5 s cluster scores **0.043**
against the profile it carries (orthogonal — a catastrophic wrong name); the 60-minute meeting one cluster scores
**0.158**; the 60-minute meeting one cluster scores 0.361.

**4. Over-split fragments are never re-attached to the person they belong to.** Meeting
the 60-minute meeting holds **32 speaker rows** (labels to one cluster) for the meeting the owner described as
5 people: 9 named clusters carry 24–798 segments, the other 23 carry 1–8 segments each, and
16 of them never produce a single embedding (every turn under the 1.2 s floor). Matching those
fragments against in-meeting established voices — same room, same microphone, same session —
is decisive where the enrolled centroid is not (e.g. the 60-minute meeting one cluster scores **0.674** against
in-meeting one cluster, higher than one cluster's own 0.647 against its enrolled profile). The stop-time drain
already tries this but folds at 0.60, which the owner's real in-meeting same-voice scores
(0.42–0.81) mostly fail.

**5. Scale of the problem on the owner's own history.** 1839 of 2246 speaker rows across 361
real meetings (**82 %**) never got a name. By month: 2026-06 0.0 %, 2026-07 20.2 %,
2026-08 46.8 %.

## Scope

- Decide identity on a score normalised against the candidate's own noise floor, not on an
  absolute cosine floor, whenever the roster is large enough to estimate that floor.
- Resolve identity against one candidate set: enrolled profiles AND voices already established
  in this meeting. A profile winner is a name; an in-meeting winner is a merge.
- Exempt the runner-up margin when the best and runner-up profiles are each other's
  near-duplicate (one voice, no choice to refuse).
- Re-verify an attached name against later evidence and withdraw it when the audio refutes it.

## Out of scope

- Changing the decided unknown-over-wrong-name trade (LUM-0230) — this must reduce wrong names,
  not buy recall with them.
- The enrollment/offline path and the 1.2 s embedding floor.
- Vendor-side misrecognition.

## Acceptance

- On the owner's replay bench across five real meetings: every production name whose own audio
  supports it (cos_own >= 0.60) is preserved; every production name its own audio refutes
  (cos_own < 0.40) is refused; the 472.9 s duplicate-profile speaker is named.
- Unattributed clusters that match an established in-meeting voice decisively are attached to
  it, reducing the rendered speaker count toward the real participant count.
- `bash scripts/speaker-harness.sh` DER / tw-B3-F1 gates stay within their bounds.
- Full Rust bin suite and the TS transcript suites stay green; `pnpm ci:parity` green.

## Verification plan

- `speaker_engine::owner_replay` across the owner's five recorded meetings (before/after).
- `bash scripts/speaker-harness.sh` (LibriSpeech + AMI).
- Free replay lane scorers under `LUMEN_CAPTURE_DIR`.
- Paid live desktop legs on Soniox, Speechmatics and ElevenLabs.


## Log

### 2026-08-27 — Four changes landed, measured end to end

**commit `c2825a2e` — decide identity against the roster's own noise floor.**
`acoustic_library_match_iter` scores the candidate against every enrolled voice and decides on
where the best score sits relative to the rest, instead of against a fixed cosine floor. The
absolute gate stays as the fallback for a roster too small to estimate a noise floor, so small
libraries and the offline sweep's controlled subsets are unchanged. The runner-up margin became
identity-aware: two profiles that are each other's near-duplicate are one person, so there is no
choice between two people to refuse.

**commit `11fec665` — re-check a name after it is attached.** `withdraw_refuted_auto_name` runs at the
top of `apply_acoustic_recognition`, so a refuted name is withdrawn and the cluster re-resolved
in one pass. It only fires once the evidence behind a name has grown by half again, and only
below `MIN_ACOUSTIC_COSINE_TO_RETAIN_AUTO_NAME` (0.40) — which sits in an empty quarter-unit gap
in the field data (supported names >= 0.610, refuted ones <= 0.361). Manual identities untouched.

**commit `adfae596` — let a thin fragment rejoin the room voice it belongs to.**
`consolidate_local_first` stops being a no-op and runs a strictly asymmetric pass: only a cluster
below `MIN_OBSERVATIONS_FOR_RELAXED_COHORT_Z` observations can be absorbed, only into one at or
above it, only when it prefers that voice over every other established voice by
`MIN_IN_ROOM_MARGIN_FOR_ABSORPTION`, and never across an identity or a user correction. The
symmetric predecessor was disabled because a labelled reader replay collapsed 15 readers into 13;
all 15 were well-evidenced, so none is ever a candidate here.

**commit `8d3ba768` — privacy scrub.** The first three commits carried seven repository-privacy
violations (meeting identifiers, private-runtime provenance). `owner_replay.rs` became
`field_replay.rs`, the meeting-id default was removed, and all provenance language was rewritten.
The measurements are unchanged; only the sourcing moved. The full evidence lives in the run
checkpoint, which is not tracked.

### Results

Field replay through the shipped path, five recordings: **23 correct names kept, 0 changed,
3 names the audio refutes dropped** (support 0.361 / 0.158 / 0.043), **7 unattributed clusters
named** — all 7 by merging into the cluster already holding that voice. With the absorption pass,
cluster counts over the embeddable population fall 16→11, 8→5, 13→9, 8→5, 5→3 (50 → 33).

Latency A/B on the same audio, gate off then on: clusters named on their **first** turn go from
**11/29 to 18/29**; named within 8 turns from 17 to 21. The 472.9 s speaker that the
duplicate-profile margin used to refuse outright is now named on turn 1.

### What a reader actually sees (added 2026-08-27)

Cluster counts overstate the defect: 17 unnamed clusters can be 30 lines out of 1400. Measured
over the 4,238 transcript rows in the five recordings that carry acoustic evidence:

| | rows under a name | rows under a name **the audio supports** | rows under a name it **contradicts** |
| --- | ---: | ---: | ---: |
| before | 4,018 (94.8%) | 3,980 (93.9%) | **38** |
| after  | 4,031 (95.1%) | 4,029 (95.1%) | **2** |

The gap between "named" and "correctly named" essentially closes. Per recording the correctly
named share moves 92.2 → 94.8%, 96.4 → 96.4%, 93.8 → 94.1%, 95.2 → 95.2%, and 80.8 → 98.1%.

The one recording where the named share *falls* (97.5 → 96.4%) is the right outcome: those rows
belonged to the cluster scoring 0.043 against the name it carried, so they were withdrawn rather
than kept under a stranger's name. Correctness there is unchanged at 96.4%.

The residual ~5% is rows whose clusters never clear the 1.2 s embedding floor. They carry no
acoustic evidence at all and can only be healed temporally.

### Verification

- **Paid live legs, one meeting-attribution leg per vendor, all pass:** elevenlabs rows 64 /
  unattributed 3 / durable 4/4 / engine clusters 4; soniox 68 / 2 / 4/4 / 4; speechmatics 265 /
  8 / 4/4 / 4. Every vendor resolves exactly the four true speakers with no over-split. Against
  the LUM-0244 post-fix baseline this is unchanged for soniox and speechmatics; ElevenLabs is one
  unattributed row higher (2 → 3), inside the run-to-run variation of a live vendor and recorded
  rather than explained away.
- `bash scripts/speaker-harness.sh` PASS both legs, byte-identical before and after the
  absorption pass: librispeech DER 17.94% / tw-B3-F1 0.957 (bounds 0.20 / 0.945); AMI DER 22.74%
  / tw-B3-F1 0.967 (bounds 0.38 / 0.960).
- `pnpm ci:parity` → **local-parity-pass** at commit `8d3ba768`. (The first two attempts failed on
  `Test (Rust)`; so did the run at commit `6d6b5b93`, the commit this work started from. `cargo nextest
  run` passes 1422/1422 standalone, at `-j 16`, under `CI=1`, and in a clean detached worktree —
  it is a load-sensitive flake in the parity harness, not a code failure.)
- Rust bin suite 1422 passed / 0 failed. TS 2550 passed. `cargo clippy --workspace
  --all-targets` clean. `check-repository-privacy` OK.

### Known residue, and one thing for the owner

- The `MIN_EMBED_SAMPLES` floor (1.2 s) still means the shortest fragments carry no acoustic
  evidence at all. They can only be healed temporally, which the widened adjacency pass in
  LUM-0244 already does; the rest is the decided unknown-over-wrong-name trade (LUM-0230).
- **Two enrolled profiles in the field library are the same voice** (cosine 0.972), one carrying
  49 observations and 44 speaker rows, the other 45 observations and 3 rows. The engine now names
  through the duplication instead of refusing, but one person having two library entries still
  splits their history across two names. Merging them is an owner decision, not an engine one.


### 2026-08-27 (later) — the "Unknown speaker" rows, taken apart properly

The first pass measured row coverage over rows that carry acoustic evidence and reported 95.1%.
That was the wrong denominator: it excluded exactly the rows the reader complains about. Counted
honestly over six field recordings, **6.8% to 36.7% of transcript rows read as "Unknown
speaker"**.

**What those rows are.** Of 566 unknown rows, 498 are under 0.4 s and 364 carry five characters
or fewer at a mean of **84 ms**. They are word fragments, not unidentified people — and 1,442
rows of the same length DID get a name, so short audio is not the obstacle. Splitting them by
what surrounds them: 226 have the SAME speaker resolved on both sides (an answer exists), 324
sit at a real handoff between two different speakers (adjacency has no answer), 16 are at the
edges.

**Two acoustic rescues were built, measured and rejected.** Both are kept in the bench so nobody
re-derives them:

- Widen a short row's audio window until the embedder accepts it, then match against the
  established voices. Agreement with independent evidence: **79%**. A 0.3 s row widened to 1.4 s
  is mostly the neighbours' voices, so the embedding describes them, not it.
- Widen only into audio no other row claims. Fixes the contamination, agrees **71%**, and 321 of
  570 rows have no unclaimed audio at all.

Neither clears the unknown-over-wrong-name trade (LUM-0230), so neither ships. The word-seam
signal was checked too: stored text has leading whitespace stripped and exactly one unknown row
touches its predecessor, so sub-word continuation is not recoverable from persisted data.

**What did work.** Asking how often a row sandwiched between the SAME resolved speaker really is
that speaker, by run length and neighbour distance:

| run length | neighbours <= 750 ms | 0.75-2 s | 2-5 s |
| --- | ---: | ---: | ---: |
| < 150 ms | 98.7% | **95.7%** | 90.9% |
| 250 ms - 1 s | 97.7% | **81.0%** | 74.4% |

The uniform 750 ms allowance is wrong in both directions. The 250 ms - 1 s band is somebody
else's "Yeah" — the LUM-0193 failure — and below 150 ms nothing is a turn at all. The allowance
is now keyed on run duration (commit `b3d3aa4e`): 2 s for a word sliver, the unchanged 750 ms for
anything that could be an utterance, acoustic refusal guard untouched. It reaches **108 of 663
unknown rows (16.3%) at a measured 95.7%**, against the 98.7% of the rule it extends.

**Live confirmation, paid legs, all three vendors, before → after this change:** ElevenLabs
unattributed 3 → **2**; Soniox 2 → **1**; Speechmatics 8 → 8. Every leg still 4/4 durable
speakers with exactly 4 engine clusters. ElevenLabs' ledger shows the new heal firing
("stop-time repair: 0 provider-correlated, 1 adjacent").

### The honest ceiling — corrected after reading the prior work properly

An earlier draft of this section said the remaining rows need "overlap-aware diarization that can
attribute a fragment shorter than the embedding floor". That is wrong in an important way, and
the repository already knows better.

The remaining unknown rows are overwhelmingly the 324 at a real handoff between two speakers.
Adjacency cannot answer them by definition, and both acoustic routes measured here reached only
71-79%. But the deeper reason is already settled, in
`.plumbline/runs/20260819-vendor-diarization-and-transcript-readability/`:

**Where the loss is.** `measure-miss-decomposition.md` decomposes AMI miss with a zero residual.
The largest single cause is `segmentation.rs`'s `run_mask = if is_single(m) { m } else { 0 }`:
every frame where pyannote hears two people becomes nobody's turn. That is **19.13
speaker-seconds, 13.72 DER points, 54% of all missed speech**. A further 32% is pyannote
under-detecting overlap. Overlap in both forms is **85.9% of all miss**. The 1.2 s embedding
floor costs 1.23%.

**It was already built, and it was rejected on precision, not on ideas.**
`DECISION-overlap-crediting.md` records six attempts and three independently designed gates, each
measured on its own paid capture: precision **46%, 58%, 55%** — at n ≈ 12 the standard error is
about 14 points, so all three are indistinguishable from a coin flip. Crediting the audio back
does improve the acoustic gate a great deal (overlap-aware DER 27.65% → 18.34%), which is exactly
why it is tempting. LUM-0230's rule decides it: at a coin flip Lumen genuinely cannot tell, so
the row stays unattributed.

**And the real blocker is not identification at all.** Every credit the best gate kept was
cross-checked against AMI truth and **all 7 were correct**. The finals still went wrong because
"the credit is narrow and the row is wide": during overlap two people genuinely are speaking, and
**a transcript row cannot be divided below the vendor's own final** — the same floor LUM-0223
reached independently. If the vendor packed two voices into one final, no engine change separates
them.

So the remaining work is not a rule, a threshold, or a gate. It is better diarization under
overlap — the segmentation and embedding models themselves — scored against
`scripts/speaker-harness.sh`'s published floors. The two gated implementations are preserved on
`spike/overlap-precision-gate` (commit `7d5bfa9b`, commit `deba18c3`) so they can be re-tested cheaply the day
the underlying precision changes.

**Do not** attempt this by loosening a gate, by re-feeding pyannote's local slots into clustering
(approach 9, eliminated with measurement in LUM-0223: slots were traced assigning the same slot
to two different people twice and different slots to one person once — "no tenth approach on this
evidence source"), or by widening the fragment inheritance beyond the duration-scaled bound
measured above.


### 2026-08-27 — the model lever, researched and scoped (not started)

`DECISION-overlap-crediting.md` ends by naming the only remaining lever: better diarization under
overlap, in the segmentation and embedding models themselves. That was taken seriously here
rather than left as a sentence.

**Why the current model caps this.** pyannote segmentation-3.0 emits a 7-class powerset —
silence, three singletons, three PAIRS — so its mask can express at most **two** simultaneous
speakers, and `measure-miss-decomposition.md` shows the last 0.22 DER points on AMI are
unreachable through the mask alone where three or four people overlap. More importantly Lumen
discards the pair classes entirely (`run_mask = if is_single(m) { m } else { 0 }`).

**The candidate.** NVIDIA `diar_streaming_sortformer_4spk-v2` is an end-to-end STREAMING diarizer
that emits a `T x 4` matrix of per-speaker activity probabilities — multiple speakers active in
the same frame is its native output, not a class it has to choose between. Licence **CC-BY-4.0**,
the same posture as the WeSpeaker embedder already shipped. 16 kHz mono. Frame resolution 80 ms,
which is COARSER than pyannote's 16.875 ms and matters for the sub-150 ms sliver population.
A third-party ONNX export exists (`Scrybl/diar_streaming_sortformer_4spk-v2.1`) with a stateful
contract — `chunk`/`spkcache`/`fifo` in, `spkcache_fifo_chunk_preds (B,T,4)` out — because
NVIDIA's own export path fails on dynamic slicing. That export is unverified and its correctness
would have to be established before anything is believed.

**The part that decides whether this is worth doing, and it is not the DER.** A better overlap
model raises DER a lot on paper: the arithmetic ceiling for crediting overlap is 14.15% against
the 22.74% shipped, and a real implementation reached 18.34%. But DER is not what the reader
sees. The row-level result of that same implementation was ~53% precision, and the reason was
**not** bad identification — all 7 credits checked against AMI truth were correct. It was that
"the credit is narrow and the row is wide": rows come from the vendor's finals, and a better
diarizer does not make a vendor final divisible.

So the expected value splits by vendor, and this is the finding:

- **Soniox and Speechmatics own their own segmentation.** Soniox already flushes a final on
  `SonioxFlushReason::SpeakerSwitch`; Speechmatics stamps a speaker per word. Where the vendor
  labelled two people's words under one tag, that is vendor misrecognition and no local model
  reaches it. A better diarizer helps these paths **least**.
- **ElevenLabs sends no diarization at all** (`elevenlabs.rs`: "segments carry no speaker label"),
  so Lumen owns the segmentation and `commit_segment` splits by `local_speaker_at`. Here a better
  overlap model improves row splitting **directly**, and ElevenLabs is the vendor with the worst
  unattributed counts. The same applies to the local-first path generally.

**Recommendation.** Scope it as an ElevenLabs / local-first experiment first, where the row
boundary is ours to move, and gate it on the bars already pre-registered: harness overlap-aware
DER falls with confusion flat and LibriSpeech byte-identical, and every newly named final right
at least 18 times in 20 against AMI truth. Do not adopt it for the vendor-labelled paths on a DER
number alone — that is exactly the mistake the 53% row precision already caught once.

This is a new model dependency, a new attribution obligation, an extra model download for every
install, and additional CPU per session. It is an owner decision, not an engine one.


### 2026-08-27 — the fix that reaches meetings already recorded

Everything above changes the next meeting. Nothing above changed the 361 already on disk, and
there is a shipped button for exactly that: `rederive_speakers` replays a saved meeting's own
audio and stored finals through the current engine and writes the result back
(LUM-0224).

**It could not print a real name. Not rarely — never.** `EngineReplay` builds a throwaway
`LiveTranscriptBuffer` and was handed only `{meeting_id, audio_path, finals}`. Nothing called
`load_profile_embeddings` on it, so the engine ran with **zero enrolled candidates**,
`acoustic_library_match_iter` returned `NoEvidence` for every cluster, and a re-derivation could
only ever produce `Speaker 1`, `Speaker 2`, … however plainly the audio matched an enrolled
voice. That is the owner's reported symptom, in its own dedicated code path, with a 100% failure
rate.

The live path has always seeded the library (`ipc/transcription.rs::seed_acoustic_voice_library`,
embeddings + names + correction negatives, before the first final). The replay calls itself "the
current engine" and was missing the one input that engine needs to recognise a person, so the two
were never the same engine.

Fixed in commit `9f7a0559`: `ReplayRequest` carries the library, loaded by `run_rederivation`
because that layer holds the DB and the replay deliberately does not — the same split the audio
layer uses. A DB read failure degrades to "no acoustic library" exactly as the live seed does, so
a missing library never blocks a re-derivation that would still improve clustering. The load goes
through `get_voice_profile_acoustic_embeddings(EMBEDDING_MODEL_TAG)`, so a library stored under an
older embedding model is still refused rather than silently cross-compared.

Consequence for the owner: every meeting already on disk with its audio retained can now be
re-derived and pick up all of this ticket's work — the cohort-normalised matching, the duplicate
exemption, the name re-verification, the in-room absorption and the sliver inheritance — instead
of only future recordings benefiting.


### 2026-08-27 — the same question, asked of every path that builds an engine

The re-derivation gap was found by asking "does this path have what the live path has?". Asked
systematically, it found a second one.

**A voice enrolled mid-meeting was invisible for the rest of that meeting.** The library is
seeded into a live session exactly once, at record start (`ipc/recording.rs`). Naming a speaker
during a meeting DOES write their acoustic voiceprint to the library —
`enroll_speaker_voice_prints` saves the cluster centroid against the profile — and the running
engine was never told. So minutes after the user did exactly what the product asked of them, if
that person's cluster forked (a vendor relabel, a gap, a fresh acoustic context — any ordinary
reason a new cluster is born) it came back as another "Speaker N", with their name sitting in a
library the engine was not reading.

Fixed in commit `48c9b3f7`: after a successful enrollment the profile is pushed into the live
engine's library, reading the merged vector back from the database rather than reusing the
cluster centroid, because the save is a count-weighted merge across sessions and the canonical
library vector is what every other session matches against.

**The audit is complete for this class.** Exactly two production sites construct a
`LiveTranscriptBuffer` — `audio/mod.rs` (live, seeded by `ipc/recording.rs`) and
`speaker_rederivation/engine_replay.rs` (fixed in commit `9f7a0559`). Both now seed the library,
and the live one now also refreshes it when the library grows underneath it. The batch
Speechmatics path builds no buffer and uses vendor-side diarization, so it is not in this class.

Both of these were **100% failure**, not intermittent, in code paths whose whole purpose is to put
a known name on a known voice. Neither would ever have been caught by measuring the live path,
which is what every existing gate measures.


### 2026-08-27 — the end-to-end number, and why the roster does not shrink

Measured through the SHIPPED re-derivation path against COPIES of a real database (never the
original), five recordings:

| recording | rows | unknown before | unknown after | named before/after | roster before/after |
| --- | ---: | ---: | ---: | ---: | ---: |
| 3 min | 52 | 10 (19.2%) | **7 (13.5%)** | 3 / 3 | 6 / 8 |
| 28 min | 666 | 97 (14.6%) | 98 (14.7%) | 5 / 5 | 17 / 18 |
| 41 min | 1053 | 72 (6.8%) | **69 (6.6%)** | 5 / 5 | 16 / 19 |
| 42 min | 1269 | 209 (16.5%) | 216 (17.0%) | 4 / 4 | 17 / 21 |
| 60 min | 1630 | 264 (16.2%) | 266 (16.3%) | 9 / 9 | 32 / 33 |

**The replay engine itself is working.** On the 60-minute recording it loads all 32 enrolled
voices, collapses the meeting into **14 clusters** (against a stored roster of 32), and
recognises **576 rows across 7 clusters**. The engine's opinion is good.

**Almost none of that reaches the reader, and the reason is structural.** `plan_rederivation`
only rewrites a row when the replay has an opinion about it: `cluster_id: None` is deliberately
read as "no opinion", not "nobody", so the row keeps its stored owner rather than having a
visible name cleared. On the 60-minute recording that leaves 1,466 of 1,630 rows untouched, every
one of the original 32 speaker rows still owning transcript, and the 14-cluster consolidation
invisible. The roster also cannot shrink because the plan never deletes a speaker row.

That conservatism is correct as written — clearing a name the reader can see, on the strength of
a replay that formed no opinion, would be a worse failure than the one it is fixing. Making a
re-derivation consolidate a roster is a different feature: it means moving many rows at once in a
saved meeting and retiring speaker rows the reader may recognise. That is a product decision with
its own acceptance criteria, not an engine detail, and it is **owner-gated**.

**What this means for the fixes in this ticket.** The library and identity fixes above are
necessary — without them a re-derivation actively replaces real names with numbers — but they do
not make an old meeting good. The work in this ticket lands on **new recordings**, where every
fix acts from the first turn: cohort-normalised matching, the duplicate exemption, name
re-verification, in-room absorption, the sliver rule, and the mid-session enrollment re-seed.


### 2026-08-27 — why a re-derivation is weaker than the run it replaces

The roster question above was the wrong diagnosis, and measuring the replay's own attribution
settled it. On the 60-minute recording:

| | rows attributed | share |
| --- | ---: | ---: |
| the original LIVE run | 1,452 / 1,630 | **89%** |
| a re-derivation through today's engine | 605 / 1,630 | **37%** |

**1,025 rows (62.9%) come back with no opinion at all**, and `plan_rederivation` correctly reads
`cluster_id: None` as "no opinion" rather than "nobody", so those rows keep their stored owner and
nothing consolidates. The plan is not being over-cautious. It is being handed almost nothing to
act on.

**The cause is a schema gap, and `engine_replay.rs` states it in its own module docs.** Each
stored final is replayed with the capture's own `turn_key` standing in for the vendor's
diarization label, "because **no column anywhere stores that label**". Confirmed against the live
schema: `transcript_segment` carries `id, meeting_id, start_ms, end_ms, text, language,
confidence, speaker_id, speaker_updated_at, speaker_update_reason, created_at, user_id,
updated_at, deleted_at, origin_device_id, row_version, turn_key, acoustic_verdict, acoustic_owner,
acoustic_overlap_ms` — and `speaker_id` is Lumen's own cluster, not the vendor's label.

So the live run decides attribution with vendor diarization AND acoustics; a re-derivation gets
acoustics and a turn-membership key that was never a speaker identifier. It is structurally
weaker than the run it is meant to improve on, and no amount of engine work closes that — the
evidence was discarded at ingest and cannot be recovered from the recording.

**The fix is to stop discarding it: persist the vendor's per-segment diarization label.** Then a
re-derivation replays with the same evidence the live run had, plus every engine improvement made
since — which is what LUM-0224 promised. Scope: one nullable column on `transcript_segment`, the
three adapters writing it at ingest (Soniox and Speechmatics stamp a speaker per token;
ElevenLabs sends none and would store NULL, which is honest), and `ReplayRequest` carrying it
instead of `turn_key`.

**Correction, after reading how the label is actually held.** The paragraph above treats this as
a schema addition. It is not, and the design says so on purpose.

A provider label never exists in a storable form. `LiveTurnLedger::opaque_evidence_token` hashes
it with an `evidence_salt` generated from a fresh `Uuid::new_v4()` in `LiveTurnLedger::default()`,
and `ScopedProviderTurn` keeps only that hash. The salt lives in memory, is never written to disk,
and is regenerated for every ledger — so a persisted token would be meaningless to any later
session, and the raw label is deliberately not retained at all. `ScopedProviderTurn`'s own doc
states the intent: *"Provider diarization is boundary evidence, not participant identity. The same
raw label may be recycled after reconnect, so it is never stored without its vendor epoch."*

So making re-derivation as strong as the live run does not need a column. It needs a decision to
**retain vendor diarization labels across sessions**, reversing a deliberate privacy property. The
labels themselves are ordinary (`S1`, `S2`); the property being given up is that they cannot be
correlated between sessions or between meetings.

That is the owner's call, not an engine detail, and it is the honest reason a saved meeting cannot
currently be repaired to the standard of the run that produced it. Nothing else in this ticket is
blocked on it.


### 2026-08-27 — "not smooth", measured for the first time

Every number in this ticket so far counts rows: how many end up named, how many stay unknown.
None of them answers the other half of the report — *"speaker identification needs to be faster
and smooth"*. `meetingCaptionQuality.test.ts` already measures it and the value was never quoted.
From the captures the paid legs regenerated (120 s of audio, 502 frames at 240 ms):

| vendor | runs | median dwell | p90 | worst |
| --- | ---: | ---: | ---: | ---: |
| speechmatics | 12 | 4.1 s | 14.2 s | **43.2 s** |
| soniox | 3 | 8.6 s | 9.4 s | 9.1 s |
| elevenlabs | 9 | 3.1 s | **84.0 s** | **84.0 s** |

The budget is `MAX_UNKNOWN_MS = 5_000`. All three vendors exceed it, and these are the reds this
suite has been carrying.

**This is a latency symptom, not an accuracy one.** Every one of those is a *run* — the row does
get a speaker, seconds later. A reader watching a caption see "Unknown speaker" for eight seconds
and then change is describing exactly that.

**Where the delay comes from.** Three costs stack before a new voice can be numbered:

1. `snapshot_speakers_for_ui_limited` excludes any segment ending after
   `last_local_context_end_ms - local_context_advance_ms × LOCAL_SPEAKER_SETTLE_CADENCES`. At the
   shipping cadence that is **the most recent 4 s of speech**, deliberately withheld because
   "a local owner can still be rewritten by the next two rolling contexts".
2. The promotion bars: `MIN_CONFIRMED_LOCAL_SPEECH_MS` 5 s across `MIN_CONFIRMED_LOCAL_FINALS` 3
   finals, or `MIN_SUSTAINED_LOCAL_SPEECH_MS` 8 s sustained.
3. The context grid itself.

5 s of speech that must ALSO be older than 4 s puts a floor near 9 s on a new speaker's first
number — which is what soniox's 8.6 s median reads as.

**And one number that is not explained by any of that.** ElevenLabs' p90 and worst are both
**84 s** — 70% of a two-minute meeting on a single row. A settle window cannot produce that. It is
the vendor with no diarization at all, so every row waits on Lumen's own timeline; that residue
deserves its own investigation rather than being folded into the tuning question.

**What is a trade and what is not.** Items 1 and 2 are calibrated deliberately, and loosening
them buys shorter unknown-dwell with more renaming — the trade LUM-0128/0129 and LUM-0230 already
ruled on. Quoting the dwell next to that ruling is new information: the ruling was made without
knowing it costs a reader a median of 3-9 seconds per run. The ElevenLabs 84 s outlier is not a
trade; it is unexplained.

Not changed here. Tuning a calibrated bar on a number I cannot re-validate without another paid
capture round would be guessing, and the outlier should be understood before anything is tuned.


### 2026-08-27 — the 84-second ElevenLabs outlier, explained

Traced through the capture frame by frame. It is not a systemic defect and not a latency
symptom: it is **one row that never gets a speaker at all**, and the "84 s" is the dwell metric
measuring until the capture ends.

The row enters at frame 151 and is still unattributed at frame 501. Its neighbourhood, from the
final frame:

```
29879-31299  1420 ms  speaker A
31299-32799  1500 ms  NONE        <- the row
32799-35459  2660 ms  speaker B
```

**Zero gap on both sides, and a different established speaker on each.** It is a handoff. The
finalize heal refuses it correctly — that is the decided unknown-over-wrong-name trade, and
inheriting from either neighbour would be a coin flip.

At the end of that meeting, 60 rows carry 2 unattributed — matching the paid leg's own
`unattributed=2`. So the vendor is not leaving a trail of unknown rows; it is leaving two, one of
which is 599 ms (below the embedding floor) and one of which is this handoff.

**What this rules out, and what it leaves.** The outlier was worth chasing and it closes: there is
no ElevenLabs-specific bug behind it. It also sharpens the residue. Of 566 unknown rows measured
across six recordings, only **36 are 1.2 s or longer** — the band that could be embedded from its
own audio with no padding at all. Resolving every one of them would move 566 to 530, a 6%
improvement, and they are exactly the handoff rows where the earlier padded-window measurements
came back at 71-79%.

So the dwell table above is a latency story for the median row and a hard-residue story for the
tail, and the two want different work. Neither is a tuning knob.


### 2026-08-27 — the last 3.3% is not a threshold, demonstrated

With identification measurable, the two turns the gate still refuses at 1.3 s were examined
individually rather than argued about. In both, the CORRECT reader is already the top match:

| refused turn | cos to truth | runner-up | margin | z |
| --- | ---: | ---: | ---: | ---: |
| reader 1188 | 0.453 | 0.372 | 0.081 | 2.83 |
| reader 3729 | 0.362 | 0.286 | 0.076 | **3.37** |

Set against the name from a real field recording that the audio flatly refutes — the one the
cohort bar exists to reject:

| refuted name | cos to the name it carried | margin | z |
| --- | ---: | ---: | ---: |
| field cluster | 0.361 | 0.116 | **3.12** |

**They are the same case on every feature available.** Cosine 0.362 versus 0.361. Margins 0.076
versus 0.116 — the WRONG one has the larger margin. z 3.37 versus 3.12, a gap of 0.25 with
nothing but noise between them. No threshold on cosine, on margin, or on the normalised score
separates a correct short-turn match from a wrong one at this end of the range.

That settles the question this ticket kept circling. The remaining 3.3% at the shortest chunk is
not a bar set too high; it is two points that the current feature space cannot tell apart.
Lowering any bar far enough to admit them admits the wrong name with them, and the product's rule
(LUM-0230) decides that direction.

**What this does and does not license.** It closes threshold work on library matching: there is
no setting left that is better on both datasets, and this is the counterexample that proves it
rather than another sweep that failed to find one. What it points at is representation — a better
speaker embedding, where two voices this close stop being this close. That is the same conclusion
`DECISION-overlap-crediting.md` reached from the other direction, and the model lever scoped above
is the one piece of work both roads end at.


### 2026-08-27 — the model lever, measured rather than argued

Threshold work closed with a counterexample, and both roads pointed at the embedder. With an
identification gate now in the tree, that stopped being a research proposal and became a
measurement: same fixtures, same held-out split, same assertions, only the model moves.
`LUMEN_EVAL_EMBEDDER=<path>` scores any alternative ONNX export against the shipped one.

First candidate: `wespeaker_en_voxceleb_resnet293_LM` — same family as the shipped
`resnet34_LM`, so the same 80-mel kaldi fbank front end and the same 256-d output, and the same
token-free sherpa-onnx release. A drop-in, not a port.

| | 1.3 s | 2 s | 3 s | 5 s | overall | wrong |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| resnet34_LM (shipped, 25 MB) | 96.7% | 100% | 100% | 100% | 98.6% | 0% |
| resnet293_LM (candidate, 109 MB) | **98.3%** | 100% | 100% | 100% | **99.3%** | 0% |

The gain lands exactly where the complaint is — the shortest chunk — and costs no precision.
The one remaining refusal is the same reader in both, and its cosine to its own profile improves
0.362 → 0.405 under the larger model, so the direction is right even where it does not yet clear
the bar.

**The cost, measured on the same run:** 7.34 s → 26.02 s for identical audio, so roughly **3.5x
the CPU per embedding**. Both stay far inside real time — the shipped model measures ~0.02x RTF
(LUM-0244), putting the candidate near 0.07x, still around fourteen times faster than the audio
it is listening to. Plus **109 MB instead of 25 MB** downloaded on every install.

**What is decided and what is not.** Decided: the model lever is real, it is the only remaining
route after threshold work closed, and a drop-in candidate improves the reported symptom with no
precision cost. Not decided, because it is not an engine question: whether +1.6 points at 1.3 s
justifies 3.5x the CPU, four times the download, and the battery that follows on a laptop.

**The DER legs, now run under the candidate too.** `LUMEN_EVAL_EMBED_MODEL` already existed but
only swapped the embedder for the harness's DIAGNOSTIC sections — the gated pipeline leg kept
running the production embedder, so no candidate could ever be scored on the numbers that gate.
`LUMEN_EVAL_EMBEDDER` now reaches that leg as well, and the answer is genuinely mixed:

| leg | metric | shipped | candidate |
| --- | --- | ---: | ---: |
| librispeech-20spk | DER | 17.94% | 17.94% |
| | tw-B3-F1 | 0.957 | 0.957 |
| ami-es2004a | DER | 22.74% | **23.51%** |
| | tw-B3-F1 | 0.967 | **0.976** |
| | count-B3-F1 | 0.881 | **0.904** |

So the candidate is better at telling people apart — purity up on both B3-F1 measures — and
**0.77 points worse on AMI DER**, which still passes its 0.38 bound comfortably. LibriSpeech does
not move at all. That is consistent with the miss decomposition already on file: AMI DER here is
92% missed speech, and miss is upstream of the embedder, so a better embedder cannot fix it and
can shift it slightly by making different assignments.

**The complete picture for the decision, then.** Identification at the shortest chunk 96.7% →
98.3%; cluster purity up on AMI; AMI DER 0.77 points worse but inside its bound; LibriSpeech
unchanged; 3.5x the CPU; 109 MB instead of 25 MB per install. Better where the complaint is,
marginally worse on one metric that is dominated by a cause the model cannot reach, at four times
the download and three and a half times the compute. Owner decision, with nothing left to
measure.


### 2026-08-27 — adoption is blocked by three voices, and now we know which

A model swap bumps `EMBEDDING_MODEL_TAG`, and by design that makes every stored voiceprint
unreadable. `voiceprint_needs_rebuild` turns that from an erasure into a migration: a profile
whose vector predates the change is treated as a gap and rebuilt from a retained recording, by
machinery that already existed for filling gaps.

The migration only reaches a profile that has attributed segments in a meeting whose audio is
still on disk. Measured against the field library:

| | profiles |
| --- | ---: |
| carrying a voiceprint | 32 |
| **rebuildable from a retained recording** | **29** |
| named in meetings whose audio is gone | **3** |
| never linked to a speaker row | 0 |

**So adopting a new embedder today would permanently lose three enrolled voices.** Not degrade
them — lose them, with no audio anywhere to rebuild from. That is the honest reason not to adopt,
and it is a measurement rather than a preference: trading three people out of the library to gain
1.6 points at 1.3 s chunks is a bad trade, and an irreversible one.

**The precondition is now specific.** Those three profiles need either their audio restored or a
fresh enrollment before any model change. Once they do, adoption costs nothing but CPU and
download, because the other 29 repair themselves.

That is the whole model question, reduced to one actionable item. Nothing else about the swap is
unresolved: identification, purity, DER and cost are all measured above.


### 2026-08-27 — the identification number does not transfer, and what that does and does not mean

The headline from the identification gate — 96.7% correct and 0% wrong at 1.3 s — is measured on
LibriSpeech read speech. A claim that does not survive the move to real audio is not a claim, so
the same experiment now runs on field recordings and their own library (`field_replay.rs`, §J2).

Same production path, 1.3 s chunks, three recordings:

| | correct | wrong | refused |
| --- | ---: | ---: | ---: |
| LibriSpeech, 20 readers | 96.7% | **0%** | 2 / 60 |
| field recording A | 76.9% | 0% | 9 / 39 |
| field recording B | 60.0% | 5.0% | 7 / 20 |
| field recording C | 65.0% | **27.5%** | 3 / 40 |

**So the clean-audio number overstates short-chunk recognition on real meetings.** That is worth
having written down next to it.

**Two things it does NOT mean.** First, the bar is not the problem, which the sweep settles:
raising the thin bar from 3.5 to 4.0 leaves the wrong-name count identical at 12 of 99 while
dropping correct answers from 68 to 57. Those wrong matches are not low-score cases the bar could
filter — they score high and are wrong. The 3.5 choice made earlier on LibriSpeech plus
field centroids is therefore right on field short chunks too, now measured directly rather than
transferred.

Second, this is harsher than what the product does — and that was an assertion until it was
tested. §J2 classifies a 1.3 s slice taken from the START of an attributed span, and in
conversation that opening routinely carries the previous speaker's tail. Moving the cut to the
MIDDLE of the same spans, changing nothing else — same recording, same chunks, same engine:

| slice position | correct | wrong | refused |
| --- | ---: | ---: | ---: |
| span opening | 65.0% | **27.5%** | 3 / 40 |
| span middle | **95.0%** | **0%** | 2 / 40 |

Every wrong name came from where the cut was made, not from the matcher. Given audio that really
is one voice, the engine is right 95% of the time at 1.3 s with nothing wrong.

That is also why production does not see this: it embeds pyannote-segmented single-speaker turns
and accumulates a centroid across them, so its cuts land on acoustic boundaries rather than on
vendor word boundaries. The segmentation stage is what stands between a transcript span and a
contaminated embedding, and this measures how much it is worth. The same recordings replayed
through the real path (§E) produce 23 correct names kept, 0 changed and 0 wrong.

The honest reading is that **the gate's number is a ceiling under clean conditions**, that field
audio cut on acoustic boundaries lands close to it (95% at 1.3 s, nothing wrong), and that the
gap between the two is boundary contamination — the same overlap-and-handoff territory closed
elsewhere in this ticket, not a threshold left mis-set.


### 2026-08-27 — the acceptance lane, re-scored against everything this ticket shipped

`scripts/build-meeting-evidence-capture.sh` replays already-paid-for vendor finals through
TODAY's engine, free and offline. Run at HEAD and scored with the three capture scorers, against
the same numbers taken from paid captures early in this work:

**"Unknown speaker" dwell — the "not smooth" symptom**

| vendor | worst dwell before | worst dwell now |
| --- | ---: | ---: |
| speechmatics | 43,200 ms | **13,680 ms** |
| soniox | 9,120 ms | 9,360 ms |
| elevenlabs | **84,000 ms** | **8,640 ms** |

**Rows carrying no speaker at all**

| vendor | worst before | worst now | unknown row-frames before → now |
| --- | ---: | ---: | --- |
| speechmatics | 43,200 ms | **5,760 ms** | 290 → 277 |
| soniox | 8,400 ms | **3,600 ms** | 53 → **23** |
| elevenlabs | 84,000 ms | **8,640 ms** | 496 → **70** |

ElevenLabs' worst unattributed stretch falls from 84 s to 8.6 s and its unknown row-frames by 7x;
Speechmatics' worst falls from 43 s to under 6 s. Speechmatics' run COUNT rises (12 → 25) while
its median halves (4,080 → 2,640 ms) — more unknown stretches, each far shorter, which is the
better shape for a reader.

**Caveat stated rather than buried:** the "before" figures come from paid live captures and the
"after" from the free replay lane, so the generation paths differ. What is controlled is the
engine: the replay drives the same stored vendor finals through today's pipeline, so the movement
is attributable to this ticket's changes and not to a different vendor session.

**What still fails: 19 of 264 — and reading them individually rather than by title changes what
they say.** The row-truth scorer prints its own counts:

| vendor | named rows | mislabelled | **unnamed** | vendor-mixed |
| --- | ---: | ---: | ---: | ---: |
| speechmatics | 13 | 1 | **0** | 0 |
| soniox | 12 | 0 | **0** | 0 |
| elevenlabs | 8 | 0 | **0** | 0 |

**Zero unnamed rows on all three vendors**, and one mislabel in thirty-three named rows. Against
this file's own recorded baseline for the same scorers — soniox 8 unknown runs at a 9.4 s median
and 28.1 s worst, speechmatics 12 runs and 2 mislabels, elevenlabs unattributed fragments
inheriting the open row's speaker — that is the originally reported defect measured as gone on
this fixture.

The 19 break down as:

- **rows mixing finals attributed to two different people** (5 / 2 / 1) — the vendor-mixed-final
  floor LUM-0223 concluded no engine change passes honestly; the vendor put two voices in one
  final and the row is not divisible below it.
- **interjections no row separates** (2 / 2 / 1) — the overlap family, closed six times.
- **one genuine mislabel** on speechmatics.
- **tests that fail because the defect they measure is gone.** "no monologue is rendered as more
  than one row, so nothing here can be split: expected 0 to be greater than 0" is a guard on the
  denominator: the over-split it exists to grade no longer occurs, so it cannot grade it. That is
  a green result printed in red, and worth knowing before anyone reads the count as regression.
