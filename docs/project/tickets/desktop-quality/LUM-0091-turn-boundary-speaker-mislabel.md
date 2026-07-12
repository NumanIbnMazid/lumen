# LUM-0091 — New speaker's first seconds get attributed to the previous speaker

**Status:** Todo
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
- [ ] Boundary-detection latency measured on a labelled 2-speaker clip (LUM-0088 / der_eval).
- [ ] Turn-transition mislabel window materially reduced without increasing over-split (DER-gated).
- [ ] Owner live verify.
