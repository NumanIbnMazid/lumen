# LUM-0091 — New speaker's first seconds get attributed to the previous speaker

**Status:** In Review
**Track:** desktop-quality
**Priority:** P1
**Owner:** Unassigned
**Created:** 2026-07-12
**Related:** LUM-0068 (pyannote segmentation), LUM-0069 (fork over-split hysteresis), LUM-0070
(consolidation/heal), LUM-0088 (live harness), `speaker_engine/segmentation.rs`,
`speaker_engine/embedding_worker.rs`, `live_transcript_buffer.rs`

## Symptom (owner report, 2026-07-12, live)

Speaker 1 talks and is labelled. Speaker 2 starts — but their first words are initially attributed to
**Speaker 1**, then after some seconds the engine corrects the label to Speaker 2. So there is a
lag/latency in the turn-boundary detection, and the transcript is briefly wrong before it heals.

## Fresh owner-session reproduction — 2026-07-14

The 11m42s Speechmatics session `cf5d3938-61da-4351-9c04-d47823f1cfed` confirms a second,
independent boundary defect in local-first mode. `attribute_segments_to_local_speakers_in_range`
accepted the first overlapping acoustic window and then skipped every already-attributed row.
Consequently, later rolling windows with stronger boundary evidence could not correct the first
words of a new turn (or words incorrectly pulled into the following turn). The fix in progress is
a bounded, evidence-aggregating re-evaluation of automatic local assignments; manual corrections
remain immutable.

## Analysis (from code; confirm on LUM-0088)

This is a diarization turn-boundary latency: the acoustic engine needs enough of speaker 2's audio to
(a) segment a new turn (pyannote) and (b) get an embedding confident enough to fork a new cluster
rather than extend the current one. Until then the incoming words ride the previous cluster. The
LUM-0069 hysteresis (2-consecutive-divergent before forking) deliberately trades boundary latency for
fewer spurious over-splits — so this is the expected tail of that tradeoff, but 8-9s-scale correction
(if it co-occurs with LUM-0090's latency) is too slow.

Likely levers: the segmentation window / hop size, the fork hysteresis count, and whether partial
(pre-final) words are attributed optimistically to the active cluster and only re-labelled on the
final. A late heal that rewrites already-shown words is jarring; attributing ambiguous leading words
to a provisional/"…" state until the fork resolves may read better than showing a confident wrong name.

## Partial fix landed (loopdriver iter 4) — confident single-observation heal

Reproduced the "briefly a separate/previous speaker, then corrects" behavior on the LUM-0094 headless
harness (`headless_cross_vendor_relabel_heals`): a voice under a new label / vendor stayed a **separate
identity for its first turn** because acoustic consolidation required **both** clusters at 2-observation
authority — so the heal only fired on the voice's *second* turn.

Fix (`speaker_engine::mod.rs` `find_consolidation_candidate`): allow the merge when one side is
authority-grade and the other is a fresh **1-observation** cluster, provided the cosine clears the
higher **single-obs floor (0.60)**. Same-voice cosine is ~0.69 and different-voice ~0.17, so 0.60
cleanly separates them; the 2-obs path is unchanged and the D-SPK-1 distinct-voice veto still applies.
The relabel now heals on the **first** turn. Verified on the harness (heals first turn) + distinct
voices still never merge + all 10 engine consolidation unit tests green. Cuts the mislabel window; the
residual boundary latency (segmentation/embedding turn granularity) is the remaining tail.

## Quantified with real DER on short turns (loopdriver iter 27)

Built an exact-ground-truth file from two genuinely single-speaker public-domain speeches (A = jfk.wav,
B = an archive.org inaugural — same method as `scripts/der-real-benchmark.sh`) but with **10 short 2-second
turns** alternating A/B, vs the earlier 5–15s turns. Result through the shippable pipeline (seg=pyannote +
ResNet34-LM), scored by `der_eval` RTTM mode:

- Long turns (5–15s): full-pipeline **B-cubed F1 = 1.000** (2 speakers, perfect — iter 26).
- **Short turns (2s): full-pipeline B-cubed F1 = 0.800**, and only **6 of the 10 reference turns survived
  segmentation** (pyannote merged/dropped the short ones; the embedder also needs a minimum window).
  The embedder GIVEN the clean reference segments still scored 1.000 — so the loss is in **segmentation +
  short-window embedding granularity**, not the embedder/threshold.

⇒ This is the quantitative root of this ticket: the engine is accurate for normal turns and degrades
specifically on very short / leading turns — exactly the "new speaker's first seconds" symptom. The fix
lever is **segmentation hop/window + short-turn handling** (LUM-0068), NOT the acoustic threshold. Repro:
build a 2s-turn file (jfk + a cached single-speaker clip) and run `LUMEN_EVAL_WAV=… LUMEN_EVAL_RTTM=…
LUMEN_EVAL_SEG=pyannote cargo test threshold_eval -- --ignored --nocapture`.

## Committed reproducible guard (loopdriver iter 58) — `scripts/der-shortturn-benchmark.sh`

The one-off 2s-turn repro is now a committed, parameterised script (`scripts/der-shortturn-benchmark.sh [TURN_S] [N_TURNS]`,
default 2.0s × 10) that builds the alternating single-speaker file + exact RTTM from jfk + the cached
inaugural (same sources/pattern as `der-real-benchmark.sh`) and scores it through the shippable pipeline.
**Baseline confirmed at the current shipping config (seg=pyannote, ResNet34-LM):**
- clean-reference embedder (given exact segments): **B3-F1 1.000** → embedder/threshold are NOT the problem.
- full pipeline: **6 of 10 turns survive segmentation, pipeline B3-F1 0.800** — reproduces the iter-27 number.

**Identified lever (root, `speaker_engine/segmentation.rs`):** `MIN_TURN_SAMPLES = 19_200` (1.2 s) drops any
segmented run shorter than 1.2 s, and windows are **non-overlapping** (10 s) so a short turn straddling a
window edge splits into two sub-1.2 s halves and is dropped entirely. Both cost short/leading turns.
**NEXT (delicate — measure, don't guess):** try lowering `MIN_TURN_SAMPLES` (e.g. 1.2 s → 0.8 s) and/or
overlapping windows; after EACH change re-run this guard (short-turn B3-F1 should rise) AND
`der-real-benchmark.sh` (normal-turn must STAY 1.000) AND `diarization-benchmark.sh 900`
(clean-cluster counts must not regress — the embedder is unreliable on very short windows, so lowering the
floor can trade dropped-turns for mis-embedded fragments; only keep a change that improves short-turn
WITHOUT regressing the clean cases).

## Lever measured + REJECTED (loopdriver iter 59) — the 1.2 s floor is correctly calibrated

Tested the `MIN_TURN_SAMPLES` / `MIN_EMBED_SAMPLES` floor against the guard (measured, not guessed):
1. **Lower `MIN_TURN_SAMPLES` only (1.2 s → 0.8 s):** segmentation emitted **9** turns (up from 6), but the
   embedder still embedded **6** — its own `MIN_EMBED_SAMPLES` gate re-dropped the 3 extra 0.8-1.2 s turns.
   Pipeline B3-F1 **unchanged at 0.800**. ⇒ the segmentation floor is slaved to the embedder floor; lowering
   it alone is a NO-OP.
2. **Lower BOTH floors (→ 0.8 s):** all 9 short turns now embedded, but short-turn B3-F1 **REGRESSED
   0.800 → 0.723**, AND normal-turn `der-real-benchmark.sh` **REGRESSED 1.000 → 0.919** (more short
   segmentation fragments survive on normal audio too, and they embed unreliably → misclustering). ⇒ the
   1.2 s floor is PRINCIPLED — sub-1.2 s turns genuinely can't be embedded reliably by ResNet34-LM; lowering
   it actively harms both regimes. **Reverted; left an in-code warning at `embedder.rs` MIN_EMBED_SAMPLES.**

**Conclusion.** The short-turn loss is a FUNDAMENTAL limit of the pyannote-seg + ResNet34-LM pipeline (the
embedder needs ≥1.2 s of a voice), NOT a tunable threshold. The acoustic-threshold lever was already ruled
out (LUM-0071), and now the segmentation/embedder floor is too. The owner-facing symptom is instead
**mitigated** by the heal chain already shipped: single-observation acoustic consolidation (iter 4) heals the
mislabel on the FIRST turn, G1 live-heal (LUM-0101, 6328fb3) applies it during recording, and the G2
"✓ corrected" marker (f0ae6a0) makes the brief swap legible. **G1 gap fixed (iter 62, adversarial review):** the
`speaker-heal` event was wired ONLY into the acoustic-embedding path (`embedding_worker.rs`); the Speechmatics
`SpeakersResult` vendor-print path (`speechmatics.rs` — WireEcho/PrintOverlap recognition + `consolidate_speaker_clusters`)
performs the same committed-row merges but emitted only `speaker-updated` (a no-op while live), so a
vendor-print-driven heal deterministically stayed wrong until stop (the cursor race means the 400 ms safety
poll can't recover it). Now `apply_speakers_result_to_live_buffer` returns a `healed` flag and
`persist_speakers_result` (+ the `emit_segment` wire-label path) fire `speaker-heal` on a merge, mirroring
`embedding_worker`. +test (`m-cross-session` asserts `outcome.healed`); 66 speechmatics tests green.
Eliminating the residual at the segmentation
level would require a **finer/overlapping-window segmentation or a different seg model** (a large,
roadmap-level change — the embedder floor can't move) — scope that separately if the healed-mislabel UX is
still insufficient after B1 live verification. `scripts/der-shortturn-benchmark.sh` remains the guard for any
such future attempt.

## Fork direction reproduced + measured (loopdriver iter 10, LUM-0094 harness)

`der_eval::headless_turn_boundary_mislabel_forks` scripts the exact symptom: speaker A talks (→ authority
under label S1), then a NEW voice B starts but the vendor keeps labelling B's turns S1 (the mislabel).
Result through the real engine:
- B-turn 1 → still cluster A. B-turn 2 → still cluster A. **B-turn 3 → forks to its own identity.**

So a mislabelled new speaker rides the previous speaker for **~2 turns** before the acoustic engine
forks it out — precisely "speaker 2 named under speaker 1, corrects after seconds." This is the
deliberate LUM-0069 fork hysteresis (2-consecutive-divergent before forking), which exists to stop
**over-splitting** — the owner's *worst original* defect (2 speakers → 4 identities). Committed as a
regression test (asserts B eventually forks + A stays one identity; prints the fork turn).

**Why NOT loosened here (no-compromise):** the iter-4 heal-latency cut was safe (merging at a high 0.60
cosine — different voices at ~0.17 never qualify). The fork direction is the opposite — loosening it to
fork on turn 1 risks re-multiplying identities on a single voice that momentarily dips. A confident
single-turn fork (only when cosine is far below the 0.30 distinct bar AND the turn is authority-length,
not a cough) *could* cut the window, but it needs a real single-voice-with-acoustic-variation
over-split guard before it's safe to ship. Deferred as a careful, separately-verified change.

## Immediate-fork by acoustic orthogonality — TRIED and REVERTED (iter 39, owner re-report)

Owner re-reported the exact symptom on **live Soniox**: speaker 2 starts, is labelled speaker 1 for a
couple seconds, flickers 3/4, then settles on 2 — plus an over-merge ("two speakers under one").

Attempted a targeted latency cut: fork on the FIRST divergent turn (skip the 2-turn streak) when the turn
is **near-orthogonal** to the cluster centroid (new `MAX_ACOUSTIC_COSINE_FOR_IMMEDIATE_FORK = 0.15`, well
below the 0.30 distinct floor), keeping the streak for the ambiguous 0.15–0.30 band.

**The regression suite correctly rejected it — reverted.** `single_divergent_turn_never_steals_a_label`
uses a near-orthogonal `voice_b()` to model a **one-word interjection** (host resumes after). An
interjection is *also* near-orthogonal, so **acoustic orthogonality cannot distinguish a real speaker
takeover from a brief interjection — only PERSISTENCE (consecutive turns) can.** Immediate-forking on
orthogonality reintroduces the LUM-0069 multi-identity regression (an interjection instantly steals the
host's named label). The 2-turn hysteresis is a principled tradeoff, not an oversight. Engine reverted to
baseline (120 speaker_engine tests green); no change shipped.

**⇒ The turn-boundary latency is INHERENT to the interjection-vs-takeover ambiguity.** The only safe levers:
1. **Segmentation (LUM-0068)** — cleaner/earlier turn boundaries so speaker 2's turn is embedded sooner
   (the #1 lever per all DER findings; the streak then advances in wall-clock faster).
2. **A turn-DURATION guard** — an interjection is SHORT, a takeover is a full turn. An immediate fork gated
   on `near-orthogonal AND turn lasts > ~2s` would distinguish them — but `observe_turn_embedding` has no
   duration today (needs threading the turn length through) AND still needs LIVE Soniox verification.
3. **UI mitigation (frontend, safe)** — show a new turn's LEADING words as provisional ("identifying
   speaker…") until the fork resolves, instead of a confident wrong name. Exercisable via `__lumenLiveSim`.

**Live over-merge + exact latency → owner-gated (needs a live Soniox session / credentials — LUM-0088/0090).**
Offline the engine keeps distinct speakers separate (12-speaker purity 1.000, re-verified iter 39), so the
over-merge does not reproduce offline; it needs the live vendor path to diagnose. Escalated to NEEDS_OWNER.

## Provisional-leading-word UI — TRIED and REVERTED (iter 40)

Attempted the safe, no-live-vendor mitigation: render the in-flight PARTIAL's speaker provisionally
("Identifying speaker…") when it differs from the last finalized speaker (a turn boundary). Built the full
threading — new `speakerTentative` prop on `TranscriptSentenceRow` → `LiveTranscriptPartialTail` →
`LiveTranscriptPartialLayer` → `LiveTranscript` (computed from `livePartialSpeakerId` vs a
`lastFinalSpeakerIdRef`). tsc-clean.

**Reverted — verification against `__lumenLiveSim` revealed the wrong surface.** DOM instrumentation over
6s of streaming found **NO `.transcript-partial-tail-wrapper` and NO `.transcript-cursor`** in the session
Transcript ("Echo") tab: this view renders **finalized rows only** (finals + poll), not a live partial-tail
line. So the mislabel the owner sees here is on **finalized rows that later HEAL** (`speaker_update_reason =
"acoustic_relabel_heal"`), not on a partial. The partial-tentative treatment targets a surface this view
doesn't render, and couldn't be shown to render → not shipped (same discipline as the iter-39 revert).

**Correct next attempt (scoped):**
1. **Model the heal in `__lumenLiveSim` first** (the enabler): emit a segment as speaker-1, then re-point it
   to speaker-2 via the **`speaker-updated` event** (NOT a same-id `transcript-segment` re-emit —
   `useTranscript.applyFinal` dedups by `seenIds`, so a re-emit is ignored). Need the `speaker-updated`
   payload shape + handler. This makes the mislabel-then-heal reproducible in-browser.
2. **Target the finalized-row heal surface:** when a row's speaker was just healed (recent `speakerUpdatedAt`
   + `acoustic_relabel_heal` reason), soften the correction (brief highlight / "corrected to X"), and/or
   render a freshly-attributed row's speaker tentatively for a short grace window until stable.
3. The Pulse/overlay view DOES render a live partial tail — the partial-tentative treatment likely applies
   there; verify separately.

## 12-speaker scale verification (loopdriver iter 32, owner ask)

Owner asked to verify with **10–12 speaker labelled audio**. Built an exact-ground-truth **12-speaker**
file from twelve genuinely single-speaker **real-human public-domain** speeches (Wikimedia Commons:
JFK, Nixon, Truman, Coolidge, Booker T. Washington, Marcus Garvey, Corinne Roosevelt Robinson, Lansbury,
Ramsay MacDonald, Harding, Bryan, Reagan — US/Jamaican/English/Scottish accents, 2 female) via the new
`scripts/der-nspeaker-benchmark.sh` (+ committed `scripts/der-manifest-real12.txt`). Full report:
`docs/audits/speaker-diarization-12speaker-verification-2026-07-12.md`. Result:

- Clean segments: **B-cubed F1 = 1.000, purity 1.000** at thresh ≥ 0.55 (all 12 kept distinct).
- Full pipeline (seg=pyannote + ResNet34-LM): **B3-F1 = 0.969 best / 0.932 at the shipped default 0.45**,
  and **purity = 1.000 across the ENTIRE threshold sweep** → the engine never confuses two of the twelve
  speakers. The only error at scale is **mild over-split** (16 identities for 12 speakers at default;
  45 pipeline turns for 12 speakers) — the *same* short-turn segmentation lever this ticket tracks.

⇒ At 12-speaker scale, over-**merge** (D-SPK-1) does not reproduce (purity 1.000); the residual is the
over-**split** tail owned here. Confirms segmentation hop/window (LUM-0068) as the lever, not the
threshold. No threshold change made (owner-gated calibration; 0.45 is inside the known-good band).

## Fix direction (once reproduced via LUM-0088)

Measure boundary-detection latency (turn start → correct label) on a 2-speaker clip. Tune the
segmentation hop + fork hysteresis for faster boundary response without reintroducing LUM-0069's
over-split, and consider holding a new turn's leading words as provisional until the cluster forks
instead of committing them to the prior speaker.

## Acceptance
- [x] Boundary-detection latency measured on a labelled 2-speaker clip (LUM-0088 / der_eval). —
      `scripts/der-shortturn-benchmark.sh` (iter 58): 6/10 short (2s) turns survive segmentation,
      pipeline B3-F1 0.800 vs 1.000 on normal-length turns; the 1.2s embedder floor was then
      measured and confirmed principled, not a tunable regression (iter 59).
- [x] Turn-transition mislabel window materially reduced without increasing over-split (DER-gated).
      — Single-observation acoustic consolidation (iter 4) cut the heal window from the *second*
      turn to the *first* turn (`headless_cross_vendor_relabel_heals`); distinct voices still never
      merge (0.60 single-obs floor vs ~0.17 different-voice cosine). No over-split regression across
      any DER guard (`der-real-benchmark.sh`, `der-nspeaker-benchmark.sh`, `der-shortturn-benchmark.sh`
      all held).
- [x] The live-heal UX itself verified end-to-end in-browser (loopdriver, 2026-07-14): started
      `apps/desktop` frontend (`vite --port 1465`), drove `/sessions/live-sim/echo` via `/browse`,
      called `window.__lumenLiveSim.start()`, let 3 rows finalize, called `.heal()`, and confirmed
      `document.querySelector('.lumen-transcript-corrected-slot[data-visible="true"]')` renders the
      "Speaker auto-corrected" checkmark on the healed row immediately, live, with no layout shift.
      Screenshot evidence captured. This is the first automated/scripted confirmation that the G1
      (6328fb3) + G2 (f0ae6a0) fix actually renders correctly, not just that its unit tests pass.
- [ ] Owner live verify (remains open — see `.loopdriver/NEEDS_OWNER.md` "Live Soniox speaker-ID
      verification (LUM-0091)"; needs a real live Soniox/Speechmatics session with vendor
      credentials, which cannot run headless here).

## Notes / updates (continued)

- 2026-07-14 (loopdriver) — Re-audited this ticket after the `cqfmj` overlap-recall research thread
  (LUM-0103) concluded further progress there needs a product/licensing decision on adding a source-
  separation model (see `docs/project/research/overlap-aware-real-time-diarization-architecture-2026-07-14.md`).
  This ticket's remaining AI-actionable levers were all already exhausted and shipped or rejected with
  evidence (see history above); the two previously-unchecked acceptance boxes were verifiable from
  existing evidence and are now checked. Moved In Progress → In Review: everything AI-completable is
  done; only the owner live-verify item remains, and it's already tracked in NEEDS_OWNER.md.
