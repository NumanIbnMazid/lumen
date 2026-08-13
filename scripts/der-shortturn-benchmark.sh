#!/usr/bin/env bash
# Short-turn DER benchmark — the reproducible guard for LUM-0091 ("a new speaker's
# first seconds get attributed to the previous speaker").
#
# LUM-0091's quantified root cause: the engine is accurate for normal turns
# (5-15s → pipeline B-cubed F1 = 1.000) but degrades on VERY SHORT / leading
# turns, because pyannote segmentation + short-window embedding lose sub-second
# runs (and `segmentation.rs` drops any turn < MIN_TURN_SAMPLES = 1.2s). This
# builds a controlled file of N alternating TURN_S-second turns from two genuinely
# checksum-pinned LibriSpeech readers (the same sources as
# der-real-benchmark.sh) so the RTTM is
# EXACT, and scores it through the shippable pyannote-seg + ResNet34-LM pipeline.
#
# It is the MEASUREMENT that must move before/after any segmentation change: run it
# at the current config to get a baseline, change a segmentation lever (e.g.
# MIN_TURN_SAMPLES, or overlapping windows), re-run, and compare — while also
# re-running scripts/der-real-benchmark.sh + scripts/diarization-benchmark.sh to
# confirm the change did NOT regress normal-turn / clean-cluster accuracy.
#
# Requires: ffmpeg and the ONNX models. No network, vendor keys, or billing.
#
# Usage:  scripts/der-shortturn-benchmark.sh [TURN_S] [N_TURNS]
#   TURN_S  : per-turn length in seconds (default 2.0 — the LUM-0091 regime)
#   N_TURNS : number of alternating A/B turns (default 10, even)
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TAURI="$ROOT/apps/desktop/src-tauri"
OUT="${TMPDIR:-/tmp}/lumen-der-shortturn"
mkdir -p "$OUT"
command -v ffmpeg >/dev/null || { echo "ffmpeg required (brew install ffmpeg)"; exit 1; }

TURN_S="${1:-2.0}"
N_TURNS="${2:-10}"

A_SRC="$ROOT/fixtures/audio/librispeech/1089.wav"
B_SRC="$ROOT/fixtures/audio/librispeech/1188.wav"
sha256() { if command -v sha256sum >/dev/null; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi; }
[ "$(sha256 "$A_SRC")" = "91f6e52902fd6448a5ff1516e24c076847a445e041d1a4301f7dbec092b425c5" ] || { echo "speaker A checksum mismatch"; exit 1; }
[ "$(sha256 "$B_SRC")" = "f515999c50c7681a38ff592cb2378c1450b23ce44a3eb1e8fdfc05f49029f8d8" ] || { echo "speaker B checksum mismatch"; exit 1; }

# Cut N alternating TURN_S-second turns. Each slice is pulled from a DIFFERENT
# offset of the same single-speaker source, so within a turn there is exactly one
# speaker (the RTTM is exact) but the acoustic content varies turn to turn (a fair
# test of re-recognising the same voice across short turns). Offsets wrap
# within each registered eight-second excerpt.
: > "$OUT/concat.txt"
seg_json="["
t=0.0
a_off=0
b_off=0
for ((i=0; i<N_TURNS; i++)); do
  if (( i % 2 == 0 )); then
    spk="A"; src="$A_SRC"; off="$a_off"; a_off=$(awk -v o="$a_off" -v d="$TURN_S" 'BEGIN{n=o+d; printf "%.2f", (n+d<=8 ? n : 0)}')
  else
    spk="B"; src="$B_SRC"; off="$b_off"; b_off=$(awk -v o="$b_off" -v d="$TURN_S" 'BEGIN{n=o+d; printf "%.2f", (n+d<=8 ? n : 0)}')
  fi
  seg="$OUT/turn_${i}_${spk}.wav"
  ffmpeg -y -ss "$off" -i "$src" -t "$TURN_S" -ac 1 -ar 16000 -c:a pcm_s16le "$seg" 2>/dev/null
  printf "file '%s'\n" "$seg" >> "$OUT/concat.txt"
  end=$(awk -v s="$t" -v d="$TURN_S" 'BEGIN{printf "%.3f", s+d}')
  [ "$i" -gt 0 ] && seg_json+=","
  seg_json+="{\"start\":$t,\"end\":$end,\"speaker\":\"$spk\"}"
  t="$end"
done
seg_json+="]"
printf '%s' "$seg_json" > "$OUT/segments.json"
ffmpeg -y -f concat -safe 0 -i "$OUT/concat.txt" -c copy "$OUT/shortturn.wav" 2>/dev/null

echo "=== short-turn DER (seg=pyannote, ${N_TURNS}×${TURN_S}s alternating A/B, exact ground truth) ==="
echo "    (LUM-0091 guard — compare B3-F1 before/after a segmentation change; normal-turn"
echo "     der-real-benchmark.sh must stay 1.000)"
cd "$TAURI"
# LUM-0192 over-split gate is ON here: the file is cut from exactly two pinned
# readers, so any third cluster at the shipped threshold is a person who is not
# in the room. Recovering merged turns is the point of this benchmark, and the
# cheapest wrong way to move its numbers is to cut more; this refuses that.
LUMEN_EVAL_WAV="$OUT/shortturn.wav" LUMEN_EVAL_RTTM="$OUT/segments.json" LUMEN_EVAL_SEG=pyannote \
  LUMEN_EVAL_ASSERT_NO_OVERSPLIT=1 \
  cargo test --bin lumen speaker_engine::der_eval::threshold_eval -- --ignored --nocapture 2>/dev/null \
  | grep -iE "###|ref speakers|B3-F1|purity|clusters|PIPELINE|=> best|OVER-SPLIT|over-split gate"
