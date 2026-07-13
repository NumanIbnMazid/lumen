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
  # Cache key MUST include $SECS: the wav is a $SECS-second cut, so a prior run at a
  # different window (e.g. a 120s cut) left a truncated wav that `[ -f ]` would silently
  # reuse — under-counting speakers who first talk after the stale window (this exact
  # stale-120s reuse made the 3-speaker Bengali clip mis-report as 2 despite a healthy
  # 3=3 engine). Keying on $SECS makes each window its own cache entry.
  wav="$OUT/$(echo "$dir" | tr ' /' '__')-${SECS}s.wav"
  [ -f "$wav" ] || ffmpeg -y -i "$mp3" -t "$SECS" -ac 1 -ar 16000 "$wav" >/dev/null 2>&1

  # Pull the harness counts. `consolidated(LUM-0070)` is the SHIPPABLE count — the
  # greedy online assignment PLUS the live worker's per-fold consolidation pass that
  # merges short-turn singletons back into their speaker (what the app surfaces).
  # `production-engine` is the pre-consolidation greedy count, kept for reference so a
  # large greedy→consolidated gap (a long singleton tail) stays visible.
  out="$(cd "$TAURI" && LUMEN_EVAL_WAV="$wav" LUMEN_EVAL_TRUTH="$truth" LUMEN_EVAL_SEG="$SEG" \
    cargo test threshold_eval -- --ignored --nocapture 2>/dev/null)"
  greedy="$(echo "$out" | grep -oE 'production-engine=[0-9]+' | head -1 | grep -oE '[0-9]+')"
  found="$(echo "$out" | grep -oE 'consolidated\(LUM-0070\)=[0-9]+' | head -1 | grep -oE '[0-9]+$')"
  [ -z "$found" ] && found="?"
  [ -z "$greedy" ] && greedy="?"
  if [ "$found" = "$truth" ]; then verdict="OK"
  elif [ "$found" = "?" ]; then verdict="(harness error)"
  elif [ "$found" -lt "$truth" ] 2>/dev/null; then
    # An UNDER-split on a fixed window is very often clip TRUNCATION, not a real merge
    # bug: a speaker who first talks after SECS simply hasn't been heard yet (the
    # English-7 clip shows 5 @300s but 7 @900s). Flag it so the number isn't misread.
    verdict="UNDER-split (-$((truth-found))) — may be truncation; re-run with a longer window, e.g. '$0 900'"
  else verdict="OVER-split (+$((found-truth)))"; fi
  printf '%-46s %-6s %-8s %s\n' "${dir:0:44}" "$truth" "$found (greedy $greedy)" "$verdict"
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

echo "=== done. The primary count is CONSOLIDATED (post-LUM-0070) = what the app surfaces."
echo "    '(greedy N)' is the pre-consolidation online-assignment count, shown for reference:"
echo "    a large greedy→consolidated gap is a long short-turn singleton tail, expected on"
echo "    real meetings. An OVER-split in the consolidated column is a genuine lead."
echo "    Segmentation is the dominant, language-dependent knob: seg=pyannote (shipped) fixes"
echo "    Bengali (3/3) but over-counts English short turns; seg=vad is the reverse. ==="
