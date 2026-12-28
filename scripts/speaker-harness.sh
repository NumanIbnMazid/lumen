#!/usr/bin/env bash
# LUM-0119 — speaker-diarization regression harness, runnable from a clean clone.
#
# One command: clean clone → models → fixtures → machine-asserted DER gate.
#
#   scripts/speaker-harness.sh            # both legs (LibriSpeech + AMI)
#   scripts/speaker-harness.sh nspk       # committed-fixture N-speaker leg only
#   scripts/speaker-harness.sh meeting    # meeting-shaped committed fixture only
#   scripts/speaker-harness.sh live       # the LIVE row-binding path, no vendor
#   scripts/speaker-harness.sh live-paced # + the second relabel writer (~110 s)
#   scripts/speaker-harness.sh conference # the degraded VoIP condition (LUM-0276)
#   scripts/speaker-harness.sh dominant-conference # LUM-0285, offline scorer (FAILS on purpose)
#   scripts/speaker-harness.sh dominant-live       # LUM-0285, the LIVE path
#   scripts/speaker-harness.sh rows       # LUM-0286, row-anchored attribution
#   scripts/speaker-harness.sh single-turn # a participant who speaks once (LUM-0276)
#   scripts/speaker-harness.sh ami        # owner-hosted natural-meeting leg only
#   scripts/speaker-harness.sh library    # identification-only leg (no network)
#
# Legs:
#   nspk        — concatenates the 20 committed CC BY 4.0 LibriSpeech excerpts
#                 (fixtures/audio/librispeech/, exact synthetic ground truth) and
#                 asserts the sweep-best zero-collar DER / B3-F1 bounds.
#   meeting     — the LUM-0192 meeting-shaped fixture: four pinned readers cut
#                 into long explanations and one-second interjections, which is
#                 the shape the reported symptoms live in and neither other leg
#                 has. Reports miss% ("Unknown speaker") and conf% ("that was
#                 not me") and asserts no over-split.
#   ami         — the deterministic 720–840 s window of AMI ES2004a scored
#                 against truth derived from the official manual words layer.
#                 Audio and annotations come only from AMI owner endpoints.
#   conference  — the same meeting-shaped fixture rendered the way Lumen
#                 actually records a call: one reader as a clean local
#                 microphone, the rest band-limited and Opus-coded at 8 kbit/s
#                 as a far end, then summed as the mixer sums them. Every other
#                 leg is stitched single-channel studio speech, which cannot
#                 express the condition the owner reported — cosines compress
#                 upward on a degraded leg until the absolute match floor stops
#                 discriminating, one cluster absorbs the meeting, and a
#                 participant never appears at all. This leg is the only one
#                 that reproduces it (LUM-0276).
#
# Models: token-free downloads. The embedder comes from a fixed revision of the
# sherpa-onnx author's model repository (LUM-0360) and is fetched here if absent; the pyannote segmentation model is fetched by the test itself
# (`ensure_segmentation_model_available`). Everything caches under
# ~/.lumen/models and ${XDG_CACHE_HOME:-~/.cache}/lumen/eval — safe to re-run.
#
# Bounds (env-overridable) — recorded baselines + tolerance, see LUM-0119:
#   NSPK_DER_MAX / NSPK_TW_B3F1_MIN — committed-fixture leg
#     (baseline 2026-07-26: best zero-collar DER 15.95% @ thresh 0.60, miss-
#      dominated 10.62%; shipped-threshold time-weighted B3-F1 baseline 0.957)
#   AMI_DER_MAX / AMI_TW_B3F1_MIN   — AMI ES2004a natural-meeting leg
#     (baseline: DER 26.02%, shipped-threshold time-weighted B3-F1 0.969)
#
#   The B3-F1 floors gate the TIME-WEIGHTED score (`der_eval.rs`'s
#   `bcubed_weighted`), not the count-weighted one: the LUM-0192 gate-metric
#   audit (`findings/b3-scorer-audit.md`, run
#   20260819-vendor-diarization-and-transcript-readability) found the
#   count-weighted score is computed over the pipeline's own hypothesis
#   turns, so it is not comparable across segmentation changes — it rewards
#   chopping turns finer and punishes legitimate merges. The count-weighted
#   value is still computed and printed on every run (the `=> SHIPPED` line)
#   as a watched diagnostic; nothing in this harness asserts it.
#
# This script is both the CI entry (.github/workflows/speaker-harness.yml) and
# the release-checklist gate. Exit 0 = no regression.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TAURI="$ROOT/apps/desktop/src-tauri"
OUT="${TMPDIR:-/tmp}/lumen-speaker-harness"
MODELS="$HOME/.lumen/models"
EMB_FILE="$MODELS/speaker-embedding-wespeaker-resnet34-lm.onnx"
EMB_URL="https://huggingface.co/csukuangfj/speaker-embedding-models/resolve/a8055d6daef723a6a4ecf4de233708575bf4994f/wespeaker_en_voxceleb_resnet34_LM.onnx"
EMB_SHA256="e9848563da86f263117134dfd7ad63c92355b37de492b55e325400c9d9c39012"
LEG="${1:-all}"

NSPK_DER_MAX="${NSPK_DER_MAX:-0.20}"
NSPK_TW_B3F1_MIN="${NSPK_TW_B3F1_MIN:-0.945}"
AMI_DER_MAX="${AMI_DER_MAX:-0.38}"
AMI_TW_B3F1_MIN="${AMI_TW_B3F1_MIN:-0.960}"

command -v ffmpeg >/dev/null || { echo "ffmpeg required (brew install ffmpeg / apt-get install ffmpeg)"; exit 1; }
command -v unzip >/dev/null || { echo "unzip required"; exit 1; }
command -v node >/dev/null || { echo "node required"; exit 1; }
mkdir -p "$OUT" "$MODELS"

sha256() { if command -v sha256sum >/dev/null; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi; }

# ---------------------------------------------------------------------------
# 1. Embedding model (the segmentation model downloads inside the test).
# ---------------------------------------------------------------------------
if [ ! -f "$EMB_FILE" ]; then
  echo "== fetching embedding model (token-free sherpa-onnx release)"
  curl -fL --retry 3 -o "$EMB_FILE.part" "$EMB_URL"
  [ "$(sha256 "$EMB_FILE.part")" = "$EMB_SHA256" ] || {
    echo "embedding model checksum mismatch — refusing to install"
    rm -f "$EMB_FILE.part"
    exit 1
  }
  mv "$EMB_FILE.part" "$EMB_FILE"
fi
[ "$(sha256 "$EMB_FILE")" = "$EMB_SHA256" ] || {
  echo "cached embedding model checksum mismatch — remove it and retry"
  exit 1
}

# `no_oversplit` (6th arg, "1" to assert): fails the leg when the pipeline
# reports MORE speakers than the fixture contains. On every leg now, including
# AMI.
#
# AMI used to be exempt, on the reading that it reports 6 clusters against a
# roster of 4 and the gate would fail on arrival. That number was measuring the
# wrong clusterer. The offline sweep assigned greedily — anything failing to
# match at the threshold founded a cluster on the spot — and production has not
# originated a cluster that way since LUM-0244, which put a distinctness bar
# (0.30, well under the 0.40 match threshold) AND a corroboration requirement
# (a second unmatched window resembling the first) in front of asserting that a
# new person exists. Run the same AMI turns through the shipped rule and it is
# 4 clusters against a roster of 4.
#
# So the over-split gate asserts the as-shipped count (`cluster_as_shipped`),
# and the greedy count stays printed beside it as a watch. Both lines appear on
# every run; when they disagree, the difference is the origination gate and the
# log says so.
run_gate() { # wav rttm der_max tw_b3f1_min label no_oversplit
  local wav="$1" rttm="$2" der_max="$3" tw_b3f1_min="$4" label="$5" no_oversplit="${6:-}"
  local log="$OUT/gate-$label.log"
  echo "== DER gate [$label]: max_der=$der_max min_b3f1_tw=${tw_b3f1_min:-none}\
 oversplit_asserted=${no_oversplit:-0}"
  if ( cd "$TAURI" && \
    env LUMEN_EVAL_WAV="$wav" LUMEN_EVAL_RTTM="$rttm" LUMEN_EVAL_SEG=pyannote \
    LUMEN_EVAL_ASSERT_DER_MAX="$der_max" \
    ${no_oversplit:+LUMEN_EVAL_ASSERT_NO_OVERSPLIT="$no_oversplit"} \
    ${tw_b3f1_min:+LUMEN_EVAL_ASSERT_MIN_B3F1_TW="$tw_b3f1_min"} \
    cargo test --bin lumen speaker_engine::der_eval::threshold_eval -- --ignored --nocapture ) \
    > "$log" 2>&1; then
    # OVER-SPLIT WATCH and SHIPPED carry the two numbers that track the
    # reported symptom — how many speakers we invent, and what the gate asserts.
    # They were being filtered out of the summary and read only from the raw log.
    # The shipped-threshold table row carries miss% and conf% — the two numbers
    # the reported symptoms map onto ("Unknown speaker" and "that was not me").
    # They were computed on every run and printed only into the raw log.
    grep -E "###|ref speakers|=> best|=> SHIPPED|OVER-SPLIT|over-split gate|DER gate|^ +thresh +clusters|^ +0\.40 " "$log" || true
  else
    tail -40 "$log"
    echo "!! DER gate FAILED [$label] — full log: $log"
    exit 1
  fi
}

# ---------------------------------------------------------------------------
# 2. Leg: committed-fixture N-speaker gate (exact synthetic ground truth).
# ---------------------------------------------------------------------------
if [ "$LEG" = "all" ] || [ "$LEG" = "nspk" ]; then
  FIX="$ROOT/fixtures/audio/librispeech"
  echo "== building N-speaker fixture from committed excerpts ($FIX)"
  : > "$OUT/concat.txt"
  RTTM="["; cursor=0; n=0
  while IFS=$'\t' read -r label _rel _start _dur sha; do
    [ -z "$label" ] || [ "${label:0:1}" = "#" ] && continue
    wav="$FIX/$label.wav"
    [ -f "$wav" ] || { echo "missing committed fixture: $wav"; exit 1; }
    actual_sha="$(sha256 "$wav")"
    [ "$actual_sha" = "$sha" ] || { echo "checksum mismatch for $label.wav"; exit 1; }
    dur="$(ffprobe -v error -show_entries format=duration -of default=nw=1:nk=1 "$wav")"
    printf "file '%s'\n" "$wav" >> "$OUT/concat.txt"
    end=$(awk -v c="$cursor" -v d="$dur" 'BEGIN{printf "%.3f", c+d}')
    [ "$n" -gt 0 ] && RTTM+=","
    RTTM+=$(printf '{"start":%.3f,"end":%s,"speaker":"reader-%s"}' "$cursor" "$end" "$label")
    cursor="$end"; n=$((n+1))
  done < "$FIX/manifest.tsv"
  [ "$n" -ge 10 ] || { echo "only $n committed excerpts found; expected 20"; exit 1; }
  printf '%s]' "$RTTM" > "$OUT/nspk.segments.json"
  ffmpeg -y -f concat -safe 0 -i "$OUT/concat.txt" -c copy "$OUT/nspk.wav" 2>/dev/null
  echo "== $n-speaker fixture: ${cursor}s total"
  run_gate "$OUT/nspk.wav" "$OUT/nspk.segments.json" "$NSPK_DER_MAX" "$NSPK_TW_B3F1_MIN" "librispeech-${n}spk" 1
fi

# ---------------------------------------------------------------------------
# 2b. Leg: meeting-shaped fixture (LUM-0192 builder, gated here by LUM-0267).
#
# The two legs around this one measure clean read speech and one real meeting.
# Neither is the shape the reported symptoms live in: a meeting mixes long
# explanations with one-second interjections from several people, and those
# interjections are the rows that read "Unknown speaker".
#
# `der-meeting-turn-benchmark.sh` already builds exactly that fixture from the
# same committed, checksum-pinned readers, and prints the two numbers the
# symptoms map onto -- miss% (attributed to nobody) and conf% (attributed to the
# wrong person). It was a benchmark nobody blocked on. This runs it as a gate.
#
# The builder is reused rather than copied: two fixtures that drift apart about
# what a meeting looks like is worse than one that is a little awkward to share.
# ---------------------------------------------------------------------------
if [ "$LEG" = "all" ] || [ "$LEG" = "meeting" ]; then
  echo "== building meeting-shaped fixture (LUM-0192 builder)"
  MEETING_PATHS="$(LUMEN_MEETING_FIXTURE_ONLY=1 bash "$ROOT/scripts/der-meeting-turn-benchmark.sh" | tail -2)"
  MEETING_WAV="$(printf '%s\n' "$MEETING_PATHS" | head -1)"
  MEETING_JSON="$(printf '%s\n' "$MEETING_PATHS" | tail -1)"
  [ -f "$MEETING_WAV" ] && [ -f "$MEETING_JSON" ] || {
    echo "meeting fixture build failed: $MEETING_PATHS"
    exit 1
  }
  # Baselines measured 2026-08-29 on this fixture: DER 14.87%, B3-F1
  # time-weighted 1.000, 4 clusters against a roster of 4. The bounds carry
  # headroom for a change that is merely different, not for noise -- committed
  # audio, pinned model, fixed turn list, so a move here is a real move.
  run_gate "$MEETING_WAV" "$MEETING_JSON" "${MEETING_DER_MAX:-0.18}" \
    "${MEETING_TW_B3F1_MIN:-0.98}" "meeting-shaped-4spk" 1
fi

# ---------------------------------------------------------------------------
# 2c. Leg: the LIVE path, on the same meeting-shaped fixture (LUM-0267).
#
# Every leg above scores the offline pipeline. The row binding a reader
# actually sees lives in `live_transcript_buffer`, and the handoff recorded
# that only the paid vendor legs reach it. That was true while the replay
# needed a captured meeting; it does not need a vendor. It needs a wav and a
# list of finals, and 2b just built both.
#
# So this drives the real live buffer, the real embedding worker and the real
# rolling-window writer over a fixture with exact ground truth, for free, and
# reports the two numbers a reader would recognise: how many people the session
# thinks were in the room, and how many rows are left without a name.
#
# This leg found a real defect the moment it could run: the session minted a
# FIFTH participant from one 1.0 s turn, on a fixture the offline pipeline
# scores at exactly 4. That is fixed (the single-observation distinctness bar in
# `gates.rs`), so the ceiling is 0 — where it belongs.
#
# Current: 4 durable speakers against a roster of 4, and every row scored
# against the fixture's own reference — correct 70.0%, wrong 16.7%, unnamed
# 13.3%, all four readers covered by a distinct cluster.
#
# The row score exists because the speaker COUNT is not trustworthy alone: a run
# that merges two real readers and mints two fragments reports the right number,
# because the errors cancel. That happened here before the fix.
#
# Read the 23.3% next to the meeting-shaped offline leg above, which reports
# conf% 1.08% on the SAME audio. Both are correct. The offline number is
# time-weighted, so a wrong one-second interjection barely moves it, while a
# reader sees one wrong row in four. That gap is how every offline gate in this
# repository stayed green through repeated reports of wrong names.
#
# The leg also enrols the four readers as a voice library, and that settles
# where the remaining error is NOT. Every cluster is named correctly, each
# matching its own reader at cosine 0.92-0.96 with the runner-up far below. So
# the wrong rows are not misnamed clusters; they are rows assigned to the wrong
# cluster. Anyone reducing the 23.3% should start at row/turn assignment, not at
# the voice library.
# ---------------------------------------------------------------------------
if [ "$LEG" = "all" ] || [ "$LEG" = "live" ]; then
  echo "== live-path replay [meeting-shaped-4spk]: max_spurious=${LIVE_MAX_SPURIOUS:-0}"
  LIVE_PATHS="$(LUMEN_MEETING_FIXTURE_ONLY=1 bash "$ROOT/scripts/der-meeting-turn-benchmark.sh" | tail -2)"
  LIVE_WAV="$(printf '%s\n' "$LIVE_PATHS" | head -1)"
  LIVE_JSON="$(printf '%s\n' "$LIVE_PATHS" | tail -1)"
  LIVE_FINALS="$(dirname "$LIVE_WAV")/finals.json"
  python3 - "$LIVE_JSON" "$LIVE_FINALS" <<'PYEOF'
import json, sys
segments = json.load(open(sys.argv[1]))
# The replay wants finals, not reference segments. Text is a placeholder: this
# leg scores who spoke, not what was said, and the buffer only needs a row to
# hang the attribution on. `turn_key` stands in for the vendor's turn shape the
# way the captured replay's own substitution does.
json.dump(
    [
        {
            "start_ms": int(round(s["start"] * 1000)),
            "end_ms": int(round(s["end"] * 1000)),
            "text": f"turn {i}." if i % 3 == 2 else f"turn {i}",
            "language": "en",
            "turn_key": f"t{i}",
        }
        for i, s in enumerate(segments)
    ],
    open(sys.argv[2], "w"),
)
PYEOF
  # The same four pinned readers the meeting builder uses, enrolled from the
  # first half of each excerpt so the session hears audio the library has never
  # seen. Without a library this leg measures clustering only, and the reported
  # symptom is about names.
  LIVE_PROFILES="$(dirname "$LIVE_WAV")/profiles.json"
  cat > "$LIVE_PROFILES" <<PROFILES
{"A":"$ROOT/fixtures/audio/librispeech/1089.wav",
 "B":"$ROOT/fixtures/audio/librispeech/1188.wav",
 "C":"$ROOT/fixtures/audio/librispeech/121.wav",
 "D":"$ROOT/fixtures/audio/librispeech/1221.wav"}
PROFILES
  LOG="$OUT/gate-live-meeting.log"
  if ( cd "$TAURI" && env \
      LUMEN_LIVE_REPLAY_WAV="$LIVE_WAV" \
      LUMEN_LIVE_REPLAY_FINALS="$LIVE_FINALS" \
      LUMEN_LIVE_REPLAY_MIN_COVERED=4 \
      LUMEN_LIVE_REPLAY_TRUTH_SEGMENTS="$LIVE_JSON" \
      LUMEN_LIVE_REPLAY_PROFILES="$LIVE_PROFILES" \
      LUMEN_LIVE_REPLAY_CADENCE_MS="${HARNESS_CADENCE_MS:-4000}" \
      LUMEN_LIVE_REPLAY_TRUTH=4 \
      LUMEN_LIVE_REPLAY_MAX_SPURIOUS="${LIVE_MAX_SPURIOUS:-0}" \
      LUMEN_LIVE_REPLAY_MAX_WRONG_PCT="${LIVE_MAX_WRONG_PCT:-5}" \
      LUMEN_LIVE_REPLAY_MAX_UNNAMED_PCT="${LIVE_MAX_UNNAMED_PCT:-25}" \
      cargo test --bin lumen speaker_engine::der_eval::captured_live_local_first_replay \
      -- --ignored --nocapture ) > "$LOG" 2>&1; then
    grep -E "^recluster:|\[recluster\]|captured live|audio=|unidentified split|distinct transcript owners|relabel writers|live row truth|mid-sentence|median row length|wrong rows took|wrong rows that are|wrong rows in detail|^  row [0-9]|wrong rows by writer|correct rows by writer|enrolled .* voice profiles|library recognition|^  \"A" "$LOG" || true
    echo "  live-path gate PASS"
  else
    tail -30 "$LOG"
    echo "!! live-path gate FAILED — full log: $LOG"
    exit 1
  fi
fi

# ---------------------------------------------------------------------------
# 2d. Leg: the SECOND relabel writer, paced (LUM-0267). Opt-in: `live-paced`.
#
# The leg above drives one of the two writers that can replace a visible
# speaker name. The bounded boundary planner is the other, and it only commits
# under real-time pacing — in fast mode the buffer mutates continuously and
# every plan is stale by the time it returns. So this leg costs the clip's wall
# clock (~110 s) and is not in `all`; run it before and after any change to
# attribution, because it is the only thing here that exercises the revision
# window end to end.
#
# It earns its runtime. When it was first made runnable it exposed a real
# defect: the session named every row and lost a whole reader, 3 of 4 covered.
# That is now fixed, and the paced numbers are BETTER than the unpaced ones —
# correct 83.3% against 70.0%, unnamed 3.3% against 13.3% — which is the
# measured case for the second writer being worth having.
# ---------------------------------------------------------------------------
# ---------------------------------------------------------------------------
# 2e. Leg: the degraded VoIP condition (LUM-0276). Opt-in: `conference`.
#
# Gated on the two numbers that describe the reported bug rather than on DER:
# how much of the transcript is given to the WRONG person, and whether every
# participant appears at all. A leg that scores well on DER while one speaker is
# missing has not measured the complaint.
# ---------------------------------------------------------------------------
# ---------------------------------------------------------------------------
# 2f. Leg: a participant who speaks exactly once (LUM-0276). Opt-in.
#
# Gated on one thing the other legs cannot express: whether every participant
# ends the meeting with a NAME. A speaker can be detected, correctly clustered,
# and correctly matched to their enrolled voice, and still read "Speaker 5" for
# the whole meeting — a different failure from a wrong name or a merged cluster,
# and the one this leg exists to catch.
# ---------------------------------------------------------------------------
if [ "$LEG" = "single-turn" ]; then
  echo "== single-turn replay [5 readers, one of whom speaks once]"
  ST_PATHS="$(PROFILE=single-turn LUMEN_MEETING_FIXTURE_ONLY=1 \
    bash "$ROOT/scripts/der-meeting-turn-benchmark.sh" | tail -2)"
  ST_WAV="$(printf '%s\n' "$ST_PATHS" | head -1)"
  ST_JSON="$(printf '%s\n' "$ST_PATHS" | tail -1)"
  ST_FINALS="$(dirname "$ST_WAV")/st-finals.json"
  python3 - "$ST_JSON" "$ST_FINALS" <<'PYEOF'
import json, sys
segments = json.load(open(sys.argv[1]))
json.dump(
    [
        {
            "start_ms": int(round(s["start"] * 1000)),
            "end_ms": int(round(s["end"] * 1000)),
            "text": f"turn {i}." if i % 3 == 2 else f"turn {i}",
            "language": "en",
            "turn_key": f"t{i}",
        }
        for i, s in enumerate(segments)
    ],
    open(sys.argv[2], "w"),
)
PYEOF
  ST_PROFILES="$(dirname "$ST_WAV")/st-profiles.json"
  cat > "$ST_PROFILES" <<PROFILES
{"A":"$ROOT/fixtures/audio/librispeech/1089.wav",
 "B":"$ROOT/fixtures/audio/librispeech/1188.wav",
 "C":"$ROOT/fixtures/audio/librispeech/121.wav",
 "D":"$ROOT/fixtures/audio/librispeech/1221.wav",
 "E":"$ROOT/fixtures/audio/librispeech/1284.wav"}
PROFILES
  LOG="$OUT/gate-single-turn.log"
  if ( cd "$TAURI" && env \
      LUMEN_LIVE_REPLAY_WAV="$ST_WAV" \
      LUMEN_LIVE_REPLAY_FINALS="$ST_FINALS" \
      LUMEN_LIVE_REPLAY_MIN_COVERED=5 \
      LUMEN_LIVE_REPLAY_TRUTH_SEGMENTS="$ST_JSON" \
      LUMEN_LIVE_REPLAY_PROFILES="$ST_PROFILES" \
      LUMEN_LIVE_REPLAY_CADENCE_MS="${HARNESS_CADENCE_MS:-4000}" \
      LUMEN_LIVE_REPLAY_TRUTH=5 \
      LUMEN_LIVE_REPLAY_MAX_SPURIOUS="${ST_MAX_SPURIOUS:-1}" \
      LUMEN_LIVE_REPLAY_MAX_WRONG_PCT="${ST_MAX_WRONG_PCT:-10}" \
      LUMEN_LIVE_REPLAY_MAX_UNNAMED_PCT="${ST_MAX_UNNAMED_PCT:-20}" \
      cargo test --bin lumen speaker_engine::der_eval::captured_live_local_first_replay \
      -- --ignored --nocapture ) > "$LOG" 2>&1; then
    grep -E "live row truth|mid-sentence|late recognition|distinct transcript owners|^  \"A" "$LOG" || true
    # The point of this leg. Five readers speak, so five speakers must end the
    # meeting durable — not provisional, not "Speaker N". Asserted separately
    # from the row gate because every row can be right about four people.
    if ! grep -q "durable speakers=5" "$LOG"; then
      grep -E "distinct transcript owners" "$LOG" || true
      echo "!! single-turn gate FAILED — a detected speaker never got a name (log: $LOG)"
      exit 1
    fi
    echo "  single-turn gate PASS"
  else
    tail -30 "$LOG"
    echo "!! single-turn gate FAILED — full log: $LOG"
    exit 1
  fi
fi

# ---------------------------------------------------------------------------
# LUM-0285 — a host-led call, through the way a call actually arrives.
#
# Not in `all`, because it currently FAILS on purpose: it is the reproduction of
# a defect, not a regression guard for a fixed one.
#
# The shape is one participant holding most of the airtime while several others
# contribute short interleaved bursts — an interview, a demo, a stand-up with a
# facilitator. Every other profile in this repository gives its speakers
# comparable airtime, so none of them can express a centroid that has heard one
# voice for two minutes and a rival for three seconds. `brief-speaker` comes
# closest and still gives its quiet participant four turns against a balanced
# remainder.
#
# Neither the shape nor the degradation reproduces the defect alone, which is
# why no existing leg caught it:
#
#   PROFILE=dominant            (clean studio audio)    -> 5 clusters / 5 truth  OK
#   PROFILE=conference          (balanced, degraded)    -> 4 clusters / 4 truth  OK
#   PROFILE=dominant-conference (both, 24k wideband-ish)-> 4 clusters / 5 truth  ABSORBS ONE
#   PROFILE=dominant-conference (both, 8k narrowband)   -> 6 clusters / 5 truth  SPLITS ONE
#
# The direction flips with how degraded the far end is, and both directions are
# wrong. Absorption is the one a reader describes as "it detected two people as
# one", so this leg defaults to the 24k rendering; set DOMCONF_BITRATE=8k and
# DOMCONF_BAND for the narrowband case, which over-splits instead.
#
# The gate is two-sided here on purpose. Every other over-split gate in this
# repository asserts `clusters <= truth`, which a lost participant satisfies —
# see LUM-0280. That is exactly how this class of defect stays invisible.
# ---------------------------------------------------------------------------
# ---------------------------------------------------------------------------
# LUM-0285 — the same host-led shape, through the LIVE path rather than the
# offline scorer. Opt-in: `dominant-live`.
#
# `dominant-conference` exhibits two brief speakers merging, but it runs the DER
# benchmark, whose clustering is `der_eval::cluster_as_shipped` — a model of
# production's origination gate, not production. This leg drives the real
# LiveTranscriptBuffer and embedding worker the way `live` and `conference` do,
# so it answers the question that one cannot: does the shipping pipeline merge
# them too?
#
# Five readers, so the gate wants five covered.
# ---------------------------------------------------------------------------
if [ "$LEG" = "dominant-live" ]; then
  echo "== dominant-speaker call, LIVE path [LUM-0285]: five readers, one holding ~82%"
  DL_PATHS="$(PROFILE=dominant-conference \
    FAREND_BITRATE="${DL_BITRATE:-24k}" \
    FAREND_BAND="${DL_BAND:-highpass=f=200,lowpass=f=3800}" \
    LUMEN_MEETING_FIXTURE_ONLY=1 bash "$ROOT/scripts/der-meeting-turn-benchmark.sh" | tail -2)"
  DL_WAV="$(printf '%s\n' "$DL_PATHS" | head -1)"
  DL_JSON="$(printf '%s\n' "$DL_PATHS" | tail -1)"
  DL_FINALS="$(dirname "$DL_WAV")/dominant-finals.json"
  python3 - "$DL_JSON" "$DL_FINALS" <<'PYEOF'
import json, sys
segments = json.load(open(sys.argv[1]))
json.dump(
    [
        {
            "start_ms": int(round(s["start"] * 1000)),
            "end_ms": int(round(s["end"] * 1000)),
            "text": f"turn {i}." if i % 3 == 2 else f"turn {i}",
            "language": "en",
            "turn_key": f"t{i}",
        }
        for i, s in enumerate(segments)
    ],
    open(sys.argv[2], "w"),
)
PYEOF
  DL_PROFILES="$(dirname "$DL_WAV")/dominant-profiles.json"
  cat > "$DL_PROFILES" <<PROFILES
{"A":"$ROOT/fixtures/audio/librispeech/1089.wav",
 "B":"$ROOT/fixtures/audio/librispeech/1188.wav",
 "C":"$ROOT/fixtures/audio/librispeech/121.wav",
 "D":"$ROOT/fixtures/audio/librispeech/1221.wav",
 "E":"$ROOT/fixtures/audio/librispeech/1284.wav"}
PROFILES
  LOG="$OUT/gate-dominant-live.log"
  if ( cd "$TAURI" && env \
      LUMEN_LIVE_REPLAY_WAV="$DL_WAV" \
      LUMEN_LIVE_REPLAY_FINALS="$DL_FINALS" \
      LUMEN_LIVE_REPLAY_MIN_COVERED=5 \
      LUMEN_LIVE_REPLAY_CADENCE_MS="${DL_CADENCE_MS:-4000}" \
      LUMEN_LIVE_REPLAY_TRACE_WRONG="${DL_TRACE_WRONG:-1}" \
      LUMEN_LIVE_REPLAY_TRUTH_SEGMENTS="$DL_JSON" \
      LUMEN_LIVE_REPLAY_PROFILES="$DL_PROFILES" \
      LUMEN_LIVE_REPLAY_CADENCE_MS="${HARNESS_CADENCE_MS:-4000}" \
      LUMEN_LIVE_REPLAY_TRUTH=5 \
      LUMEN_LIVE_REPLAY_MAX_SPURIOUS="${DL_MAX_SPURIOUS:-1}" \
      LUMEN_LIVE_REPLAY_MAX_WRONG_PCT="${DL_MAX_WRONG_PCT:-10}" \
      LUMEN_LIVE_REPLAY_MAX_UNNAMED_PCT="${DL_MAX_UNNAMED_PCT:-40}" \
      cargo test --bin lumen speaker_engine::der_eval::captured_live_local_first_replay \
      -- --ignored --nocapture ) > "$LOG" 2>&1; then
    grep -E "distinct transcript owners|live row truth|mid-sentence|wrong rows took|wrong rows by writer|library recognition|^  \"[A-E]" "$LOG" || true
    echo "  dominant-live gate PASS"
  else
    grep -E "distinct transcript owners|live row truth|panicked|assert|UNDER-detected|dissolved" "$LOG" | head -12 || true
    echo "!! dominant-live gate FAILED — full log: $LOG"
    exit 1
  fi
  echo "== speaker harness done (live reproduction leg)"
  exit 0
fi

if [ "$LEG" = "dominant-conference" ]; then
  echo "== dominant-speaker call [LUM-0285]: one voice at ~82% against four brief participants, over a degraded VoIP leg"
  LOG="$OUT/gate-dominant-conference.log"
  PROFILE=dominant-conference \
    FAREND_BITRATE="${DOMCONF_BITRATE:-24k}" \
    FAREND_BAND="${DOMCONF_BAND:-highpass=f=200,lowpass=f=3800}" \
    bash "$ROOT/scripts/der-meeting-turn-benchmark.sh" > "$LOG" 2>&1 || true
  grep -E "=== meeting-shaped|=> best pipeline|=> SHIPPED thresh|OVER-SPLIT" "$LOG" || true
  shipped="$(grep -oE "OVER-SPLIT AS SHIPPED: clusters [0-9]+ vs truth roster [0-9]+" "$LOG" | tail -1)"
  got="$(printf '%s' "$shipped" | grep -oE "clusters [0-9]+" | grep -oE "[0-9]+")"
  want="$(printf '%s' "$shipped" | grep -oE "truth roster [0-9]+" | grep -oE "[0-9]+")"
  if [ -z "$got" ] || [ -z "$want" ]; then
    echo "!! could not read the cluster count from $LOG"; exit 1
  fi
  if [ "$got" -eq "$want" ]; then
    echo "  dominant-conference gate PASS ($got clusters for $want participants)"
  else
    if [ "$got" -lt "$want" ]; then
      echo "  dominant-conference gate FAIL: $got clusters for $want participants —"
      echo "  a participant was ABSORBED into somebody else's voice."
    else
      echo "  dominant-conference gate FAIL: $got clusters for $want participants —"
      echo "  one participant's speech was SPLIT across more than one cluster."
    fi
    echo "  This leg reproduces LUM-0285 and is expected to fail until it is fixed;"
    echo "  it is deliberately excluded from the default run."
    exit 1
  fi
  echo "== speaker harness done (reproduction leg)"
  exit 0
fi

if [ "$LEG" = "conference" ]; then
  echo "== conference replay [degraded VoIP, 8 kbit/s narrowband]"
  CONF_PATHS="$(PROFILE=conference FAREND_BITRATE="${CONF_BITRATE:-8k}" \
    FAREND_BAND="${CONF_BAND:-highpass=f=300,lowpass=f=3400}" \
    LUMEN_MEETING_FIXTURE_ONLY=1 bash "$ROOT/scripts/der-meeting-turn-benchmark.sh" | tail -2)"
  CONF_WAV="$(printf '%s\n' "$CONF_PATHS" | head -1)"
  CONF_JSON="$(printf '%s\n' "$CONF_PATHS" | tail -1)"
  CONF_FINALS="$(dirname "$CONF_WAV")/conf-finals.json"
  python3 - "$CONF_JSON" "$CONF_FINALS" <<'PYEOF'
import json, sys
segments = json.load(open(sys.argv[1]))
json.dump(
    [
        {
            "start_ms": int(round(s["start"] * 1000)),
            "end_ms": int(round(s["end"] * 1000)),
            "text": f"turn {i}." if i % 3 == 2 else f"turn {i}",
            "language": "en",
            "turn_key": f"t{i}",
        }
        for i, s in enumerate(segments)
    ],
    open(sys.argv[2], "w"),
)
PYEOF
  # LUM-0277: the real provenance signal, measured off the fixture's own two
  # channels at the mixer's 20 ms cadence. Not a synthetic label — the same RMS
  # pair `Mixer::drain_one_chunk` computes, from the same audio, before the sum.
  CONF_PROVENANCE="$(dirname "$CONF_WAV")/conf-provenance.json"
  python3 - "$(dirname "$CONF_WAV")/mic.wav" "$(dirname "$CONF_WAV")/sys.wav" "$CONF_PROVENANCE" <<'PYEOF'
import json, math, struct, sys, wave

def read(path):
    with wave.open(path) as w:
        return struct.unpack(f"<{w.getnframes()}h", w.readframes(w.getnframes())), w.getframerate()

mic, rate = read(sys.argv[1])
sysd, _ = read(sys.argv[2])
tick = rate // 50  # 20 ms, the mixer's cadence
out = []
for start in range(0, max(len(mic), len(sysd)), tick):
    def rms(d):
        chunk = d[start : start + tick]
        if not chunk:
            return 0.0
        # Normalised to the same -1..1 scale the mixer works in, so the
        # silence floor and dominance ratio mean the same thing here.
        return math.sqrt(sum((x / 32768.0) ** 2 for x in chunk) / len(chunk))
    out.append([rms(mic), rms(sysd)])
json.dump(out, open(sys.argv[3], "w"))
PYEOF
  CONF_PROFILES="$(dirname "$CONF_WAV")/conf-profiles.json"
  cat > "$CONF_PROFILES" <<PROFILES
{"A":"$ROOT/fixtures/audio/librispeech/1089.wav",
 "B":"$ROOT/fixtures/audio/librispeech/1188.wav",
 "C":"$ROOT/fixtures/audio/librispeech/121.wav",
 "D":"$ROOT/fixtures/audio/librispeech/1221.wav"}
PROFILES
  LOG="$OUT/gate-conference.log"
  if ( cd "$TAURI" && env \
      LUMEN_LIVE_REPLAY_WAV="$CONF_WAV" \
      LUMEN_LIVE_REPLAY_FINALS="$CONF_FINALS" \
      LUMEN_LIVE_REPLAY_MIN_COVERED=4 \
      LUMEN_LIVE_REPLAY_TRUTH_SEGMENTS="$CONF_JSON" \
      LUMEN_LIVE_REPLAY_PROFILES="$CONF_PROFILES" \
      LUMEN_LIVE_REPLAY_PROVENANCE="$CONF_PROVENANCE" \
      LUMEN_LIVE_REPLAY_CADENCE_MS="${HARNESS_CADENCE_MS:-4000}" \
      LUMEN_LIVE_REPLAY_TRUTH=4 \
      LUMEN_LIVE_REPLAY_MAX_SPURIOUS="${CONF_MAX_SPURIOUS:-2}" \
      LUMEN_LIVE_REPLAY_MAX_WRONG_PCT="${CONF_MAX_WRONG_PCT:-5}" \
      LUMEN_LIVE_REPLAY_MAX_UNNAMED_PCT="${CONF_MAX_UNNAMED_PCT:-50}" \
      cargo test --bin lumen speaker_engine::der_eval::captured_live_local_first_replay \
      -- --ignored --nocapture ) > "$LOG" 2>&1; then
    grep -E "live row truth|mid-sentence|unidentified split|unowned split|refusal reason|final-timeline fill|provenance track|distinct transcript owners|library recognition|^  \"A" "$LOG" || true
    # Coverage is the point of this leg, so assert it here rather than trusting
    # the shared row gate: the reported bug was a participant who never existed,
    # and every row can be right about the three people who did.
    if ! grep -q "distinct-readers-covered=4/4" "$LOG"; then
      grep -E "live row truth|mid-sentence" "$LOG" || true
      echo "!! conference gate FAILED — a participant is missing entirely (full log: $LOG)"
      exit 1
    fi
    echo "  conference gate PASS"
  else
    tail -30 "$LOG"
    echo "!! conference gate FAILED — full log: $LOG"
    exit 1
  fi
fi

if [ "$LEG" = "live-paced" ]; then
  echo "== live-path replay, PACED + boundary lane [meeting-shaped-4spk]"
  PACED_PATHS="$(LUMEN_MEETING_FIXTURE_ONLY=1 bash "$ROOT/scripts/der-meeting-turn-benchmark.sh" | tail -2)"
  PACED_WAV="$(printf '%s\n' "$PACED_PATHS" | head -1)"
  PACED_JSON="$(printf '%s\n' "$PACED_PATHS" | tail -1)"
  PACED_FINALS="$(dirname "$PACED_WAV")/finals.json"
  PACED_PROFILES="$(dirname "$PACED_WAV")/profiles.json"
  python3 - "$PACED_JSON" "$PACED_FINALS" <<'PYEOF'
import json, sys
segments = json.load(open(sys.argv[1]))
json.dump(
    [
        {
            "start_ms": int(round(s["start"] * 1000)),
            "end_ms": int(round(s["end"] * 1000)),
            "text": f"turn {i}." if i % 3 == 2 else f"turn {i}",
            "language": "en",
            "turn_key": f"t{i}",
        }
        for i, s in enumerate(segments)
    ],
    open(sys.argv[2], "w"),
)
PYEOF
  cat > "$PACED_PROFILES" <<PROFILES
{"A":"$ROOT/fixtures/audio/librispeech/1089.wav",
 "B":"$ROOT/fixtures/audio/librispeech/1188.wav",
 "C":"$ROOT/fixtures/audio/librispeech/121.wav",
 "D":"$ROOT/fixtures/audio/librispeech/1221.wav"}
PROFILES
  LOG="$OUT/gate-live-paced.log"
  if ( cd "$TAURI" && env \
      LUMEN_LIVE_REPLAY_WAV="$PACED_WAV" \
      LUMEN_LIVE_REPLAY_FINALS="$PACED_FINALS" \
      LUMEN_LIVE_REPLAY_MIN_COVERED=4 \
      LUMEN_LIVE_REPLAY_TRUTH_SEGMENTS="$PACED_JSON" \
      LUMEN_LIVE_REPLAY_PROFILES="$PACED_PROFILES" \
      LUMEN_LIVE_REPLAY_CADENCE_MS="${HARNESS_CADENCE_MS:-4000}" \
      LUMEN_LIVE_REPLAY_TRUTH=4 \
      LUMEN_LIVE_REPLAY_MAX_SPURIOUS=0 \
      LUMEN_LIVE_REPLAY_MAX_WRONG_PCT="${PACED_MAX_WRONG_PCT:-11}" \
      LUMEN_LIVE_REPLAY_MAX_UNNAMED_PCT="${PACED_MAX_UNNAMED_PCT:-4}" \
      LUMEN_LIVE_REPLAY_VENDOR_BOUNDARIES=1 \
      LUMEN_LIVE_REPLAY_REALTIME=1 \
      LUMEN_LIVE_REPLAY_ASSERT_SECOND_WRITER=1 \
      cargo test --bin lumen speaker_engine::der_eval::captured_live_local_first_replay \
      -- --ignored --nocapture ) > "$LOG" 2>&1; then
    grep -E "^recluster:|boundary lane:|relabel writers|distinct transcript owners|live row truth|mid-sentence|median row length|wrong rows took|wrong rows that are|wrong rows in detail|^  row [0-9]|wrong rows by writer|correct rows by writer" "$LOG" || true
    echo "  paced live-path gate PASS"
  else
    tail -30 "$LOG"
    echo "!! paced live-path gate FAILED — full log: $LOG"
    exit 1
  fi
fi

# ---------------------------------------------------------------------------
# 3. Leg: AMI ES2004a — owner-hosted natural meeting vs manual word truth.
# ---------------------------------------------------------------------------
if [ "$LEG" = "all" ] || [ "$LEG" = "ami" ]; then
  CACHE="${XDG_CACHE_HOME:-$HOME/.cache}/lumen/eval/ami"
  mkdir -p "$CACHE"
  AMI_WAV="$CACHE/ES2004a.Mix-Headset.wav"
  AMI_ZIP="$CACHE/ami_public_manual_1.6.2.zip"
  AMI_WAV_URL="https://groups.inf.ed.ac.uk/ami/AMICorpusMirror/amicorpus/ES2004a/audio/ES2004a.Mix-Headset.wav"
  AMI_ZIP_URL="https://groups.inf.ed.ac.uk/ami/AMICorpusAnnotations/ami_public_manual_1.6.2.zip"
  AMI_WAV_SHA256="3e2560b19bee6952c7c7ce041b0f1ea8a7ea9468044c4eea79d2a2c67e24ab0f"
  AMI_ZIP_SHA256="b56e5babb2496b8795deeeda7e71178d7fbc9963f94276cf2a3f4b56ebbc9f9d"

  if [ ! -f "$AMI_WAV" ]; then
    echo "== fetching AMI ES2004a audio from the corpus owner"
    curl -fL --retry 3 -o "$AMI_WAV.part" "$AMI_WAV_URL"
    [ "$(sha256 "$AMI_WAV.part")" = "$AMI_WAV_SHA256" ] || {
      echo "AMI ES2004a audio checksum mismatch — refusing to cache"
      rm -f "$AMI_WAV.part"
      exit 1
    }
    mv "$AMI_WAV.part" "$AMI_WAV"
  fi
  if [ ! -f "$AMI_ZIP" ]; then
    echo "== fetching AMI manual annotations 1.6.2 from the corpus owner"
    curl -fL --retry 3 -o "$AMI_ZIP.part" "$AMI_ZIP_URL"
    [ "$(sha256 "$AMI_ZIP.part")" = "$AMI_ZIP_SHA256" ] || {
      echo "AMI manual annotation checksum mismatch — refusing to cache"
      rm -f "$AMI_ZIP.part"
      exit 1
    }
    mv "$AMI_ZIP.part" "$AMI_ZIP"
  fi
  [ "$(sha256 "$AMI_WAV")" = "$AMI_WAV_SHA256" ] || {
    echo "AMI ES2004a audio checksum mismatch — refusing to score"
    exit 1
  }
  [ "$(sha256 "$AMI_ZIP")" = "$AMI_ZIP_SHA256" ] || {
    echo "AMI manual annotation checksum mismatch — refusing to score"
    exit 1
  }

  AMI_WORDS="$OUT/ami-manual/words"
  mkdir -p "$AMI_WORDS"
  unzip -oq "$AMI_ZIP" 'words/ES2004a.*.words.xml' -d "$OUT/ami-manual"
  node "$ROOT/scripts/transcription-qa/build-ami-speaker-truth.mjs" \
    --words "$AMI_WORDS" --out "$OUT/ami-truth" --meeting ES2004a
  ffmpeg -y -ss 720 -t 120 -i "$AMI_WAV" -ac 1 -ar 16000 -c:a pcm_s16le \
    "$OUT/ami-es2004a-720-840.wav" 2>/dev/null
  node "$ROOT/scripts/transcription-qa/window-speaker-truth.mjs" \
    "$OUT/ami-truth/ami-es2004a.turn-truth.json" \
    "$OUT/ami-es2004a-720-840.segments.json" 720 120
  run_gate "$OUT/ami-es2004a-720-840.wav" \
    "$OUT/ami-es2004a-720-840.segments.json" "$AMI_DER_MAX" "$AMI_TW_B3F1_MIN" \
    "ami-es2004a-720-840" 1
fi

# ---------------------------------------------------------------------------
# 3. Identification, not clustering (LUM-0245).
#
# Every gate above scores whether the engine can tell voices APART. None of
# them loads an enrolled voice library, so none can observe the question the
# product is actually asked — "is this the person whose name I already have?"
# That blind spot is why a library name losing to "Speaker 2" survived so many
# rounds: the gates were green because they scored a different question.
#
# This leg enrols each committed LibriSpeech reader from the first half of
# their own file and scores the held-out second half, at four chunk lengths,
# because the reported symptom is that recognition gets worse on short chunks.
# No vendor key, no network, no private data.
#
# LUM-0267 added a second gate here, below the embedding floor. The four chunk
# lengths above all sit ABOVE 1.2 s, which was taken to be the smallest turn the
# product would ever try to recognise — but AMI puts the median real turn at
# 0.94 s, so most real turns are shorter than that and get padded rather than
# refused. The sub-floor gate scores what the engine answers when a turn is
# padded with a DIFFERENT enrolled voice, and pins the region where ordinary
# padding must stay safe. It is why this leg can now see the reported symptom at
# all; the clean lengths above score 0.0% wrong and always did.
# ---------------------------------------------------------------------------
# ---------------------------------------------------------------------------
# LUM-0286 — the ROW-ANCHORED arm.
#
# Every other leg here scores attribution as the live engine performs it:
# audio cut on a fixed 4 000 ms grid, segmented, clustered online, and rows
# named by which spans overlap them. This leg scores the same fixtures with the
# rows themselves as the unit — each transcript row's own audio embedded between
# its own bounds, clustered globally, named from the enrolled library.
#
# It runs on EVERY meeting shape the repository can generate, not one, because
# the failure this replaces was a fix that helped one shape and broke another.
# Each shape is regenerated immediately before it is scored: `segments.json` is
# per-profile and the generator overwrites it, so scoring a stale one silently
# measures the wrong truth.
#
# Gates are per shape and deliberately absolute — wrong 0%, unnamed 0%, every
# reader named — because that is what was measured, and a gate set below the
# measurement stops being able to detect a regression.
# ---------------------------------------------------------------------------
if [ "$LEG" = "all" ] || [ "$LEG" = "rows" ]; then
  echo "== row-anchored attribution [LUM-0286]"
  ROWS_DIR="${TMPDIR:-/tmp}/lumen-der-meeting"
  ROW_PROFILES="$ROWS_DIR/row-profiles.json"
  LOG="$OUT/gate-row-attribution.log"
  : > "$LOG"

  row_leg() { # row_leg <label> <PROFILE> <bitrate|-> <band|-> <truth-speakers> <max-clusters>
    local label="$1" profile="$2" bitrate="$3" band="$4" want="$5" max_clusters="$6"
    if [ "$bitrate" = "-" ]; then
      PROFILE="$profile" LUMEN_MEETING_FIXTURE_ONLY=1 \
        bash "$ROOT/scripts/der-meeting-turn-benchmark.sh" >> "$LOG" 2>&1
    else
      PROFILE="$profile" FAREND_BITRATE="$bitrate" FAREND_BAND="$band" \
        LUMEN_MEETING_FIXTURE_ONLY=1 \
        bash "$ROOT/scripts/der-meeting-turn-benchmark.sh" >> "$LOG" 2>&1
    fi
    # Encoding the VoIP shapes here would use this machine's own Opus build, and
    # two encoder versions make two different recordings, so hosted Linux and
    # macOS scored different audio and disagreed (LUM-0313). Those shapes score
    # the pinned rendering instead; the layout and its truth still come from the
    # build above, which is the same everywhere. HARNESS_RENDER_VOIP=1 scores a
    # fresh rendering, to make new pins. Record a checksum of the audio itself
    # (a WAV header carries the encoder's version), and keep the meeting for the
    # CI artifact. `want` is this leg's reader count; these names must not
    # reuse it.
    local slug pinned pins="$ROOT/fixtures/audio/harness-voip" pcm_sha pinned_sha
    slug="$(printf '%s' "$label" | tr ' ' '-')"
    pinned="$pins/$(printf '%s' "$slug" | tr '[:upper:]' '[:lower:]').flac"
    if [ -f "$pinned" ] && [ "${HARNESS_RENDER_VOIP:-0}" != 1 ]; then
      ffmpeg -loglevel error -y -i "$pinned" -c:a pcm_s16le "$ROWS_DIR/meeting.wav"
    fi
    ffmpeg -loglevel error -y -i "$ROWS_DIR/meeting.wav" -f s16le -c:a pcm_s16le "$ROWS_DIR/meeting.s16le"
    pcm_sha="$(sha256 "$ROWS_DIR/meeting.s16le")"
    if [ -f "$pinned" ] && [ "${HARNESS_RENDER_VOIP:-0}" != 1 ]; then
      pinned_sha="$(awk -F'\t' -v f="$(basename "$pinned")" '$1 == f { print $3 }' "$pins/manifest.tsv")"
      if [ -z "$pinned_sha" ] || [ "$pcm_sha" != "$pinned_sha" ]; then
        echo "!! pinned audio $(basename "$pinned") decodes to sha256 $pcm_sha, manifest says ${pinned_sha:-nothing}"
        exit 1
      fi
      echo "== rendered audio [$label]: pinned $(basename "$pinned"), pcm sha256 $pcm_sha" >> "$LOG"
    else
      echo "== rendered audio [$label]: pcm sha256 $pcm_sha" >> "$LOG"
    fi
    cp "$ROWS_DIR/meeting.wav" "$OUT/row-$slug.wav"
    # The vendor's rows are the fixture's own turns: this leg measures WHO, and
    # feeding it boundaries it did not derive is what keeps that separate from
    # the boundary question the other legs own.
    python3 - "$ROWS_DIR/segments.json" "$ROWS_DIR/row-finals.json" <<'PYEOF'
import json, sys
segments = json.load(open(sys.argv[1]))
json.dump(
    [
        {"start_ms": int(round(s["start"] * 1000)), "end_ms": int(round(s["end"] * 1000)),
         "text": f"turn {i}"}
        for i, s in enumerate(segments)
    ],
    open(sys.argv[2], "w"),
)
PYEOF
    cat > "$ROW_PROFILES" <<PROFILES
{"A":"$ROOT/fixtures/audio/librispeech/1089.wav",
 "B":"$ROOT/fixtures/audio/librispeech/1188.wav",
 "C":"$ROOT/fixtures/audio/librispeech/121.wav",
 "D":"$ROOT/fixtures/audio/librispeech/1221.wav",
 "E":"$ROOT/fixtures/audio/librispeech/1284.wav"}
PROFILES
    printf '  %-22s ' "$label"
    # `--exact`: the module's other ignored tests are a diagnostic and an AMI
    # comparison that needs a cached natural-meeting fixture this leg does not
    # build.
    if ( cd "$TAURI" && env \
        LUMEN_LIVE_REPLAY_WAV="$ROWS_DIR/meeting.wav" \
        LUMEN_LIVE_REPLAY_FINALS="$ROWS_DIR/row-finals.json" \
        LUMEN_LIVE_REPLAY_TRUTH_SEGMENTS="$ROWS_DIR/segments.json" \
        LUMEN_LIVE_REPLAY_PROFILES="$ROW_PROFILES" \
        LUMEN_ROW_MAX_WRONG_PCT="${ROW_MAX_WRONG_PCT:-0}" \
        LUMEN_ROW_MAX_UNNAMED_PCT="${ROW_MAX_UNNAMED_PCT:-0}" \
        LUMEN_ROW_MIN_COVERED="$want" \
        LUMEN_ROW_MAX_CLUSTERS="${ROW_MAX_CLUSTERS:-$max_clusters}" \
        cargo test --bin lumen \
        speaker_engine::row_attribution_eval::row_anchored_attribution_replay \
        -- --exact --ignored --nocapture ) >> "$LOG" 2>&1; then
      grep -E "^row-anchored" "$LOG" | tail -1 | sed 's/^row-anchored: //'
    else
      echo "FAILED"
      grep -E "^row-anchored|^clusters=|panicked at|assertion|  row " "$LOG" | tail -12
      echo "!! row-anchored gate FAILED on $label — full log: $LOG"
      exit 1
    fi
  }

  # The sixth column is a CLUSTER ceiling, and it is the gate this leg was
  # missing. Every shape below scored 100% correct while the engine was
  # inventing up to twelve speakers for five — accuracy per row said nothing
  # about it because an over-split cluster still carries the right NAME once the
  # library resolves it. A reader with no enrolled voices sees the split, and
  # that is what "it got worse" meant. Ceilings are the measured counts, so a
  # regression that re-splits fails here rather than in a meeting.
  row_leg "balanced"           balanced            -   -                                 4  4
  row_leg "conference 8k"      conference          8k  "highpass=f=300,lowpass=f=3400"    4  4
  row_leg "single-turn"        single-turn         -   -                                 5  5
  row_leg "brief-speaker"      brief-speaker       -   -                                 4  4
  row_leg "dominant clean"     dominant            -   -                                 5  6
  row_leg "dominant 24k VoIP"  dominant-conference 24k "highpass=f=200,lowpass=f=3800"    5  5
  echo "  row-anchored gate PASS (every shape: 0% wrong, 0% unnamed, every reader named, cluster ceiling held)"
fi

if [ "$LEG" = "all" ] || [ "$LEG" = "library" ]; then
  echo "== identification gate [librispeech-held-out]"
  LOG="$OUT/gate-library-recognition.log"
  if ( cd "$TAURI" && cargo test --bin lumen \
      speaker_engine::library_recognition -- --ignored --nocapture ) > "$LOG" 2>&1; then
    grep -E "enrolled |ms turns|ms speech|named correctly|named WRONG|worst length|worst sub-floor|named as the padding|guard o|threshold:|top-1 is" "$LOG" || true
    echo "  identification gate PASS"
  else
    tail -30 "$LOG"
    echo "!! identification gate FAILED — full log: $LOG"
    exit 1
  fi
fi

echo "== speaker harness PASS"
