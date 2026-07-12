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

  # Pull the harness `production-engine` count = SpeakerEngine::assign_turn_
  # acoustically over the turns = the GREEDY online-assignment step ONLY. NOTE it
  # does NOT run the live worker's per-fold consolidation / heal passes
  # (LUM-0070), so an over-count here (short-turn singletons) may still consolidate
  # live — treat over-splits as a lead for the live DER gate, not a verdict.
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

# --- Edge-case robustness: silence + a sub-turn snippet must degrade gracefully
# (0/1 voiced turn → "too few embeddings to cluster"), never panic. Guards against
# a regression that crashes the segmentation/engine on empty or tiny input.
echo "--- edge-case robustness ---"
sil="$OUT/_edge_silence.wav"; tiny="$OUT/_edge_tiny.wav"
ffmpeg -y -f lavfi -i anullsrc=r=16000:cl=mono -t 20 "$sil" >/dev/null 2>&1
# 1.2s snippet from whatever wav we already decoded (or silence as a fallback)
anywav="$(ls "$OUT"/*.wav 2>/dev/null | grep -v _edge_ | head -1)"; anywav="${anywav:-$sil}"
ffmpeg -y -i "$anywav" -t 1.2 "$tiny" >/dev/null 2>&1
for e in "silence:$sil" "sub-turn:$tiny"; do
  wav="${e#*:}"
  o="$(cd "$TAURI" && LUMEN_EVAL_WAV="$wav" LUMEN_EVAL_TRUTH=0 LUMEN_EVAL_SEG="$SEG" \
    cargo test threshold_eval -- --ignored --nocapture 2>&1)"
  if echo "$o" | grep -qiE "panic|thread '.*' panicked"; then r="PANIC ✗";
  elif echo "$o" | grep -qi "too few embeddings"; then r="graceful ✓";
  else r="ran (no early-return)"; fi
  printf '%-46s %s\n' "${e%%:*}" "$r"
done

echo "=== done. The count is the GREEDY assign-turn step, NOT the live consolidated output"
echo "    (the harness does not run LUM-0070 per-fold consolidation), so an OVER-split here"
echo "    may still merge live — confirm with the live DER gate before treating it as a bug."
echo "    Segmentation is the dominant, language-dependent knob: seg=pyannote (shipped) fixes"
echo "    Bengali (3/3) but over-counts English short turns; seg=vad is the reverse. ==="
