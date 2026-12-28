# LUM-0069 — Acoustic fork over-splitting: one voice became Speaker 3 + Speaker 4 live

**Status:** Blocked (needs owner on-device verification — see the GitHub issue comment)
**Track:** desktop-quality
**Priority:** P0
**Owner:** Unassigned
**Created:** 2026-07-11
**Updated:** 2026-07-11
**Issue:** #109
**Related:** LUM-0068 (live segmentation wiring — introduced the regression surface), LUM-0067 (ResNet34 embedder), LUM-0066 (acoustic clustering), LUM-0055 (speaker identity core)

## Problem

Owner live test (2026-07-10, LUM-0068's outstanding "on-device live verify"): a real
2-speaker meeting produced **4 speaker identities**. "Gitlab Host" (named, recognized,
speaking 00:00–00:48) was re-pointed mid-meeting to a fresh anonymous "Speaker 3", then
"Speaker 4" — the same physical voice fragmented instead of matching back. Bare
"Speaker" rows containing only "." also appeared.

## Root cause (code-confirmed)

Two compounding defects in the LUM-0068 live wiring (f42674c):

1. **Every sub-turn fed the label** — `embedding_worker.rs` pushed *all* pyannote
   sub-turn embeddings of a labelled vendor turn into `observe_turn_embedding` under
   that one label. When segmentation correctly detected an interjection (another
   voice) inside the vendor turn, that other-voice embedding arrived under the host's
   label and tripped the fork gate. Segmentation working as designed *guaranteed* the
   fork misfire.
2. **Single-turn fork authority** — `should_fork_on_embedding` fired on ONE divergent
   turn (cosine < `MAX_ACOUSTIC_COSINE_FOR_DISTINCT` = 0.45 — a floor tuned before the
   ResNet34 swap and before short sub-turns existed) and irreversibly re-pointed the
   label alias (`alias_index`) to a fresh `S{n}` cluster. All later turns followed the
   fork; a second misfire produced Speaker 4.

Secondary: punctuation-only Speechmatics finals (no `type=="word"` results) carry no
diarization label → speaker-less "." rows.

## Fix (landed 2026-07-11, commits 901c555 + d89fcf8)

- **Dominant-only feeding**: a labelled vendor turn is represented by its dominant
  (longest) sub-turn only; non-dominant sub-turns (interjections/noise) never refine
  or fork the label. Label-less vendors keep per-sub-turn acoustic clustering.
- **Fork hysteresis**: a label forks only after **2 consecutive** confidently-divergent
  turns (`MIN_CONSECUTIVE_DIVERGENT_TURNS_FOR_FORK`); a withheld divergent turn is NOT
  folded into the centroid (named centroids stay pure); any same-voice turn resets the
  streak. The true D-SPK-1 defense still fires, at most one turn later.
- **Punctuation-only finals dropped** in `emit_segment` (no word results → no row).

Regression tests: `single_divergent_turn_never_steals_a_label` (the exact field
shape: interjection → no fork, no ghost row, centroid pure, streak reset),
updated `d_spk_1_live_two_voices_under_one_label_fork_acoustically` (fork on 2nd
consecutive divergent), `dominant_range` unit tests. speaker_engine 102 green,
speechmatics 61 green.

## Remaining

- Owner on-device live re-verify (same meeting shape: 2 speakers + interjections).
- If fragmentation persists: revisit `MAX_ACOUSTIC_COSINE_FOR_DISTINCT` (0.45) against
  ResNet34 same-voice cosine distribution on 1.2–3 s sub-turns (der_eval harness).
