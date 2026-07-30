#!/usr/bin/env bash
# Short-turn DER benchmark — the reproducible guard for LUM-0091 ("a new speaker's
# first seconds get attributed to the previous speaker").
#
# LUM-0091's quantified root cause: the engine is accurate for normal turns
# (5-15s → pipeline B-cubed F1 = 1.000) but degrades on VERY SHORT / leading
# turns, because pyannote segmentation + short-window embedding lose sub-second
# runs (and `segmentation.rs` drops any turn < MIN_TURN_SAMPLES = 1.2s). This
# builds a controlled file of N alternating TURN_S-second turns from two genuinely
# single-speaker public-domain speeches (A = the committed jfk.wav, B = a cached
# archive.org inaugural — same sources as der-real-benchmark.sh) so the RTTM is
# EXACT, and scores it through the shippable pyannote-seg + ResNet34-LM pipeline.
#
# It is the MEASUREMENT that must move before/after any segmentation change: run it
# at the current config to get a baseline, change a segmentation lever (e.g.
# MIN_TURN_SAMPLES, or overlapping windows), re-run, and compare — while also
# re-running scripts/der-real-benchmark.sh + scripts/diarization-benchmark.sh to
# confirm the change did NOT regress normal-turn / clean-cluster accuracy.
#
# Requires: ffmpeg, curl, and the ONNX models (~/.lumen/models, present once the
# desktop app has run). No vendor keys / no billing. Network needed once (cached).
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

JFK="$ROOT/spikes/whisper_rs_metal/jfk.wav"
[ -f "$JFK" ] || { echo "missing $JFK"; exit 1; }

# Speaker B: same cached public-domain single-speaker inaugural as der-real-benchmark.sh.
B_SRC="${LUMEN_DER_SPEAKER_B:-${XDG_CACHE_HOME:-$HOME/.cache}/lumen/eval/speakerB_inaugural.mp3}"
mkdir -p "$(dirname "$B_SRC")"
b_valid() { ffprobe -v error -show_entries format=duration -of default=nw=1:nk=1 "$1" 2>/dev/null | awk '{exit !($1>60)}'; }
if ! b_valid "$B_SRC"; then
  URL="https://archive.org/download/WyomingGovernorMattMeadInauguralAddress/MeadInauguralPodcast.mp3"
  echo "fetching speaker B (public-domain inaugural) → $B_SRC"
  ok=""
  for attempt in 1 2 3; do
    if curl -fsSL --retry 2 --max-time 180 "$URL" -o "$B_SRC.tmp" && b_valid "$B_SRC.tmp"; then
      mv "$B_SRC.tmp" "$B_SRC"; ok=1; break
    fi
    echo "  attempt $attempt failed (network/throttle); retrying…"; sleep 5
  done
  rm -f "$B_SRC.tmp"
  [ -n "$ok" ] || { echo "ERROR: could not fetch speaker B. Provide one via LUMEN_DER_SPEAKER_B=<single-speaker audio>."; exit 1; }
fi

# Cut N alternating TURN_S-second turns. Each slice is pulled from a DIFFERENT
# offset of the same single-speaker source, so within a turn there is exactly one
# speaker (the RTTM is exact) but the acoustic content varies turn to turn (a fair
# test of re-recognising the same voice across short turns). A-offsets walk jfk
# (~11s); B-offsets walk the long inaugural.
: > "$OUT/concat.txt"
seg_json="["
t=0.0
a_off=0.5
b_off=60
for ((i=0; i<N_TURNS; i++)); do
  if (( i % 2 == 0 )); then
    spk="A"; src="$JFK"; off="$a_off"; a_off=$(awk -v o="$a_off" -v d="$TURN_S" 'BEGIN{printf "%.2f", o+d}')
  else
    spk="B"; src="$B_SRC"; off="$b_off"; b_off=$(awk -v o="$b_off" -v d="$TURN_S" 'BEGIN{printf "%.2f", o+d}')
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
LUMEN_EVAL_WAV="$OUT/shortturn.wav" LUMEN_EVAL_RTTM="$OUT/segments.json" LUMEN_EVAL_SEG=pyannote \
  cargo test --bin lumen speaker_engine::der_eval::threshold_eval -- --ignored --nocapture 2>/dev/null \
  | grep -iE "###|ref speakers|B3-F1|purity|clusters|PIPELINE|=> best"
