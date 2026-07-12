#!/usr/bin/env bash
# Local (on-device, no vendor cost) speaker-diarization benchmark over the
# sample audio in test-data/. Decodes each clip to 16 kHz mono, runs the
# der_eval `threshold_eval` harness with the clip's known speaker count, and
# prints "found vs truth" so over/under-splitting shows up at a glance.
#
# Requires: ffmpeg, and the ONNX embedder model at ~/.lumen/models (present once
# the desktop app has run). No network / no vendor keys / no billing.
#
# Usage:  scripts/diarization-benchmark.sh [SECONDS_PER_CLIP]   (default 300)
set -euo pipefail

SECS="${1:-300}"
# The LIVE engine segments with pyannote (embedding_worker.rs) — benchmark that by
# default so results reflect what ships. Override: SEG=vad scripts/…  to compare.
SEG="${SEG:-pyannote}"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TAURI="$ROOT/apps/desktop/src-tauri"
OUT="/tmp/lumen-eval"
mkdir -p "$OUT"

command -v ffmpeg >/dev/null || { echo "ffmpeg required (brew install ffmpeg)"; exit 1; }

# Map a test-data subfolder name → ground-truth speaker count (from the folder label).
truth_from_name() {
  case "$1" in
    *Bengali*3*) echo 3 ;;
    *short*6*)   echo 6 ;;
    *Long*7*)    echo 7 ;;
    *) echo "" ;;
  esac
}

echo "=== Lumen local diarization benchmark (${SECS}s/clip, seg=${SEG}, no vendor cost) ==="
printf '%-46s %-6s %-8s %s\n' "clip" "truth" "found" "verdict"

while IFS= read -r -d '' mp3; do
  dir="$(basename "$(dirname "$mp3")")"
  truth="$(truth_from_name "$dir")"
  [ -z "$truth" ] && continue
  wav="$OUT/$(echo "$dir" | tr ' /' '__').wav"
  [ -f "$wav" ] || ffmpeg -y -i "$mp3" -t "$SECS" -ac 1 -ar 16000 "$wav" >/dev/null 2>&1

  # Run the harness; pull the production-engine (consolidated) cluster count —
  # what the live diarizer would actually surface, not the raw sweep.
  out="$(cd "$TAURI" && LUMEN_EVAL_WAV="$wav" LUMEN_EVAL_TRUTH="$truth" LUMEN_EVAL_SEG="$SEG" \
    cargo test threshold_eval -- --ignored --nocapture 2>/dev/null)"
  found="$(echo "$out" | grep -oE 'production-engine=[0-9]+' | head -1 | grep -oE '[0-9]+')"
  [ -z "$found" ] && found="?"
  if [ "$found" = "$truth" ]; then verdict="OK"
  elif [ "$found" = "?" ]; then verdict="(harness error)"
  elif [ "$found" -lt "$truth" ] 2>/dev/null; then verdict="UNDER-split (-$((truth-found)))"
  else verdict="OVER-split (+$((found-truth)))"; fi
  printf '%-46s %-6s %-8s %s\n' "${dir:0:44}" "$truth" "$found" "$verdict"
done < <(find "$ROOT/test-data" -iname '*.mp3' -print0)

echo "=== done — compare found vs truth. NB: the offline harness may differ from the live"
echo "    engine's full heal/hysteresis passes; treat over/under-splits as leads to confirm"
echo "    with the live DER gate, not verdicts. Under seg=pyannote (shipped), English over-"
echo "    splitting has been seen; under seg=vad, Bengali under-splits — segmentation choice"
echo "    is a language-dependent trade-off. ==="
