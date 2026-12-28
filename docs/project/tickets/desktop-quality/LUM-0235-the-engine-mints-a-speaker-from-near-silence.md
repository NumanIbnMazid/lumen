# LUM-0235 — The engine mints a speaker from near-silence

**Status:** Done
**Landed:** commit `4ce24bef` (merged to `main` via merge commit `156a1fa5`, PR #242)
**Track:** desktop-quality
**Priority:** P2
**Type:** bug
**Owner:** Unassigned
**Created:** 2026-08-19
**Updated:** 2026-08-26
**Issue:** #296
**Related:** LUM-0193, LUM-0206, LUM-0231, LUM-0192, LUM-0204

## What happens

All three vendors' Leg A condition tests fail identically on 30 s of near-silence:

```
[live soniox near-silence] rows=0 characters=0 unattributed=0 durable_speakers=0/0 engine_speakers=1
[live-speakers Soniox] engine=1 projected_durable=0
Soniox originated 1 speaker cluster(s) from near-silence — the engine invented a participant
nobody spoke as
```

Identical on Speechmatics and ElevenLabs. The input is measured and above the floor:
`peak=192 rms_dbfs=-49.4 silence_floor_dbfs=-54.9 saturated=0 nonzero=478818` — low-level dither,
not digital silence.

Every leg proved it was measurable first: `worker_started=true`, `embedder_loaded=true`,
`acoustic_settled=true`, and Soniox additionally `uplink_wire_audio_ms=30000`.

## Confirmed pre-existing

Verified by running the same paid leg in a detached worktree at commit `65c4531b`, immediately
before this session's work: **identical `engine_speakers=1` and the same assertion failure.** Nothing in
LUM-0227, LUM-0231, LUM-0232 or LUM-0233 causes it.

## Why it matters even though the user sees nobody

`projected_durable=0`, so on this session a reader sees no participant. The test gates on the
engine's own cluster count deliberately, and says why
(`live_vendor_conditions.rs:628-634`):

> The projection drops every cluster that owns no committed row, so on a session that commits
> nothing it reads zero however many participants the local acoustic path minted from the dither —
> it cannot observe this defect.

A cluster born from noise is only invisible while it owns no row. In a real meeting the same
dither arrives *between* turns, and a cluster minted there can then absorb speech and become a
phantom participant — which is the "Speaker N nobody recognises" class of report.

## Scope

The local acoustic path should not originate a cluster from audio that never crosses a speech
threshold. Look at the VAD gate and `degenerate_audio.rs` — a degenerate or near-floor window
should be rejected before it can seed a cluster, not merely fail to become durable.

## Out of scope

- The UI projection. It is already correct; making the engine honest is the fix.
- Weakening the assertion. The test is right and its reasoning is recorded in the file.

## Acceptance

- `{soniox,speechmatics,elevenlabs}_near_silence_invents_no_speakers` pass with `engine=0`.
- No regression in the other six condition legs, which currently pass.
- Speaker gates (`bash scripts/speaker-harness.sh`) hold their published DER/F1 floors.

## Investigation

Two questions gated the design, both answered before any code changed:

1. **Where does origination actually happen?** `SpeakerEngine::assign_turn_acoustically`
   (`mod.rs`) is the acoustic-first path (no vendor label — ElevenLabs, and any label-less
   sub-turn) and originates unconditionally on the first sighting: the `padded_window`
   distinctness/corroboration gate that protects `attribute_turn_to_known_voice` only runs
   `if padded_window`, and `assign_turn_acoustically` always passes `padded_window = false`.
   That is deliberate for real speech (a genuine first utterance must originate without
   waiting for a second sighting) — the bug is that dither reaches this path with a usable
   embedding at all, not that the path exists.
2. **Does pyannote's segmenter mark the dither as speech?** No. Reproduced the exact
   condition-leg generator (`near_silence`, `DITHER_PEAK=192`, same LCG) and ran it through
   the real `PyannoteSegmenter`: **zero turns** over the full 30 s
   (`degenerate_audio::near_silence_dither_finds_no_speech_in_the_segmenter_either`). The
   segmentation model is not the false positive. Production still embeds this audio because
   nothing between the segmenter and the embedder's own RMS floor ever asks whether the
   *shape* of the loudness over time looks like speech — only whether it exists and how loud
   it is. `EMBED_SILENCE_FLOOR_RMS` (≈ -55 dBFS) is level-only, and the dither's -49.4 dBFS
   clears it by design (the condition leg is built 5.5 dB above the floor specifically so a
   vendor's own VAD sees a real signal — see `DITHER_PEAK`'s doc comment in
   `live_vendor_conditions.rs`).

## Fix

`SpeakerEmbedder::embed_turn_16k` (`embedder.rs`) gates on a second, shape-based check right
after the existing RMS floor: `has_speech_envelope`, gated by a new
`MIN_SPEECH_ENVELOPE_CV` constant. The feature is the coefficient of variation (stddev /
mean) of per-frame RMS over 100 ms frames — real speech alternates vowels, consonants, and
inter-word gaps, so its loudness envelope swings well above its own mean; stationary dither
(or a tone, or hum) does not. The measure is scale-invariant, so a quiet-but-real voice reads
the same as a loud one.

This gates inside the embedder rather than threading a new flag through
`assign_turn_acoustically`'s call sites, for two reasons: the feature needs the raw PCM
samples (`embed_turn_16k` is the only place in the acoustic path that still has them —
everything downstream, including `assign_turn_acoustically`, only ever sees the finished
embedding vector), and it is the one choke point every acoustic path already reads its
evidence from, whichever vendor labelled the turn or however its span was decided (including
the label-less-turn segmentation fallback). A turn that fails this check now produces no
embedding at all — origination and recognition are both refused for it, which is a stricter
guarantee than "recognise but never originate" would have been, and correct here: nothing
downstream should ever treat degenerate audio as evidence for *any* voice, established or new.
The LUM-0192 padded-turn asymmetry (recognise but never originate) does not apply — that
mechanism protects audio that is undisputedly real speech, just not all of it this turn's own;
dither is not real speech at all.

### Measurement (not a guess)

`degenerate_audio.rs` measured both distributions before picking `MIN_SPEECH_ENVELOPE_CV =
0.15`:

- **The condition leg's dither** (exact generator, `DITHER_PEAK=192`, -49.4 dBFS): CV at
  100 ms frames never exceeded **0.017** across the exact 12 s window `embed_turn_16k`
  truncates a 30 s turn to, 100 more 1.2 s windows spanning the full 30 s buffer, 500
  independently-seeded 1.2 s draws, and 30 independently-seeded 12 s draws of the same
  generator.
- **21 real-speech sources** — `spikes/whisper_rs_metal/jfk.wav` plus all 20 registered
  LibriSpeech readers (`fixtures/audio/librispeech/`) — sliced at both the 1.2 s embedding
  floor and out to the 12 s ceiling, at gains from 1.0 down to 0.1 (so a quiet-but-real voice
  is on the record, not only a full-volume one): CV never measured **below 0.57**.

The two distributions did not overlap. `0.15` sits roughly 9x above the measured dither
ceiling and roughly 4x below the measured real-speech floor — margin on both sides, not a
line drawn through overlapping data.

## Verification

- **Unit tests** (`speaker_engine::degenerate_audio`, all passing):
  - `near_silence_dither_matches_the_published_condition_leg_level` — anchors the local
    generator to the ticket's own published numbers (peak 192, -49.4 dBFS).
  - `near_silence_dither_never_clears_the_speech_envelope_bar` — the condition leg's dither,
    on the exact truncated window and seven spread-out 1.2 s windows, always fails the bar
    (no ONNX model needed — pure feature test).
  - `committed_speech_fixtures_always_clear_the_speech_envelope_bar` — all 21 real-speech
    sources, both slice lengths, all four gains (168 combinations), always clear the bar (no
    ONNX model needed).
  - `near_silence_dither_finds_no_speech_in_the_segmenter_either` (`--ignored`, real
    segmentation model) — confirms the investigation finding above as a permanent regression
    guard.
  - `near_silence_dither_no_longer_originates_a_cluster` (`--ignored`, real embedding model)
    — end-to-end: the dither still clears the level floor alone, but `embed_turn_16k` now
    refuses it outright.
  - `real_speech_still_originates_a_cluster_full_volume_and_quiet` (`--ignored`, real
    embedding model) — real speech, at full volume and attenuated to just 10% above the level
    floor, still embeds and still originates via `assign_turn_acoustically` — the acceptance
    criterion phrased as a regression guard.
- **`bash scripts/speaker-harness.sh`** (both legs): ran once with the fix stashed out
  (baseline) and once with it restored, on the identical working tree otherwise. `diff` of
  the two full logs is **empty** — every DER/B3-F1/cluster-count number is byte-identical:
  `librispeech-20spk` DER 17.94% / B3-F1(tw) 0.957 / 18 clusters vs roster 20; `ami-es2004a`
  DER 22.74% / B3-F1(tw) 0.967 / 6 clusters vs roster 4. Real speech is unaffected.
- **Full bin suite, single-threaded:** `cargo test --bin lumen -- --test-threads=1` → **1401
  passed, 0 failed, 44 ignored**, 130.51 s.
- **`cargo fmt --check`** and **`cargo clippy --workspace --all-targets`**: both clean on the
  two changed files (`embedder.rs`, `degenerate_audio.rs`); clippy's pre-existing warnings
  elsewhere in the crate are unrelated to this change.
- **Acceptance — the three paid near-silence legs**
  (`LUMEN_LIVE_VENDOR_LEGS=1`, `transcription::live_vendor_conditions`, filtered to
  `near_silence_invents_no_speakers`, `--test-threads=1`), run once the offline proof above
  was green:

  ```
  [live elevenlabs near-silence] rows=0 characters=0 unattributed=0 durable_speakers=0/0 engine_speakers=0 sent_audio_ms=30000
  [live-speakers ElevenLabs] engine=0 projected_durable=0
  [live soniox near-silence] rows=0 characters=0 unattributed=0 durable_speakers=0/0 engine_speakers=0 sent_audio_ms=30000
  [live-speakers Soniox] engine=0 projected_durable=0
  [live speechmatics near-silence] rows=0 characters=0 unattributed=0 durable_speakers=0/0 engine_speakers=0 sent_audio_ms=30000
  [live-speakers Speechmatics] engine=0 projected_durable=0

  test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 1442 filtered out; finished in 97.51s
  ```

  Same input profile as originally reported (`peak=192 rms_dbfs=-49.4
  silence_floor_dbfs=-54.9 saturated=0 nonzero=478818`) and the same measurability
  pre-conditions (`worker_started=true embedder_loaded=true acoustic_settled=true`), so this
  is the defect closing, not a leg that stopped exercising its condition.

**Not re-run as a paid check (out of the authorized spend):** the other six condition legs
(Leg B, quiet + clipped, three vendors). Reasoned, not verified, for why they are unaffected:
the quiet variant's RMS (-60.4 dBFS, per the module doc) is already below
`EMBED_SILENCE_FLOOR_RMS` and short-circuits before the new check ever runs; the clipped
variant is the real four-reader fixture (genuine speech dynamics survive ~93% of samples
being unclipped), and the harness's AMI leg — a real, unscripted multi-party recording, not a
synthetic fixture — already exercised real speech at natural volume variation through the new
gate byte-identically. If this reasoning is wrong, the six legs are the way to find out; they
were not spent here because the brief scoped the paid acceptance to the three near-silence
legs specifically.

## Files changed

- `apps/desktop/src-tauri/src/speaker_engine/embedder.rs` — `SPEECH_ENVELOPE_FRAME_SAMPLES`,
  `MIN_SPEECH_ENVELOPE_CV`, `has_speech_envelope`; wired into `embed_turn_16k` after the
  existing RMS floor.
- `apps/desktop/src-tauri/src/speaker_engine/degenerate_audio.rs` — the measurement and
  regression tests above.

## 2026-08-26 — landed

The fix commit `4ce24bef` is now reachable from `main` (merge commit `156a1fa5`, PR #242),
so the landed-code guard that held this at In Progress is satisfied and the status moves to
Done. Re-verified at the merge commit rather than assumed: `bash scripts/speaker-harness.sh`
passes both legs with the published floors — `librispeech-20spk` DER 17.94% (bound 0.20),
B3-F1 time-weighted 0.957 (bound 0.945); `ami-es2004a-720-840` DER 22.74% (bound 0.38),
B3-F1 time-weighted 0.967 (bound 0.960). Byte-identical to the pre-change baseline recorded
above, which is the acceptance criterion "speaker gates hold their published DER/F1 floors".
