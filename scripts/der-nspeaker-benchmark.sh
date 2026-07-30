#!/usr/bin/env bash
# Real DER/purity benchmark on an N-SPEAKER file built from clean single-speaker,
# exactly-labelled public-domain clips (generalises scripts/der-real-benchmark.sh
# from 2 speakers to N — e.g. a 10–12 speaker stress test).
#
# Why concatenation: the local test-data/ recordings have no per-segment RTTM, so
# they can only be scored by cluster count. By stitching N genuinely single-speaker
# clips at KNOWN boundaries, the ground-truth RTTM is EXACT (better than an
# approximate pyannote reference), so `der_eval` reports true B-cubed F1 / purity /
# cluster-count / pipeline-DER for the shippable pyannote-seg + ResNet34-LM pipeline.
# A many-speaker file stresses BOTH failure modes at once: over-merging distinct
# speakers (D-SPK-1) and over-splitting one speaker (D-SPK-2).
#
# Requires: ffmpeg + the ONNX models (present once the desktop app has run).
# No vendor keys / no billing. Network needed once per remote source (cached).
#
# Manifest (default scripts/der-manifest.txt), one clip per line:
#     LABEL|SOURCE|START_SECONDS|DURATION_SECONDS
#   - LABEL   : short kebab id, also the speaker label in the RTTM (must be unique)
#   - SOURCE  : http(s) URL (downloaded + cached) OR a local file path
#   - START   : seek offset into the source, to skip intro/silence/applause
#   - DURATION: window length to cut (>= ~12s recommended so segmentation has room)
# Lines beginning with # and blank lines are ignored.
#
# Usage:  scripts/der-nspeaker-benchmark.sh [manifest_path]
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TAURI="$ROOT/apps/desktop/src-tauri"
MANIFEST="${1:-$ROOT/scripts/der-manifest.txt}"
OUT="${TMPDIR:-/tmp}/lumen-der-nspk"
CACHE="${XDG_CACHE_HOME:-$HOME/.cache}/lumen/eval"
mkdir -p "$OUT" "$CACHE"
command -v ffmpeg >/dev/null || { echo "ffmpeg required (brew install ffmpeg)"; exit 1; }
[ -f "$MANIFEST" ] || { echo "missing manifest: $MANIFEST"; exit 1; }

# NB: use END so an EMPTY ffprobe output (missing/invalid file → no line) exits
# non-zero. A bare `{exit !($1>1)}` never runs on empty input and awk exits 0,
# which would falsely report a missing file as valid and skip its download.
valid_audio() { ffprobe -v error -show_entries format=duration -of default=nw=1:nk=1 "$1" 2>/dev/null | awk 'BEGIN{ok=0} {ok=($1>1)} END{exit !ok}'; }

# Resolve a manifest SOURCE to a local file: pass through local paths, download +
# cache + validate remote URLs (with retry, since some PD hosts throttle).
resolve_source() {
  local label="$1" src="$2"
  if [[ "$src" != http* ]]; then
    [ -f "$src" ] || { echo "  [$label] missing local source: $src" >&2; return 1; }
    printf '%s' "$src"; return 0
  fi
  local ext="${src##*.}"; [[ "$ext" =~ ^[A-Za-z0-9]{2,4}$ ]] || ext="bin"
  # Key the cache on a hash of the URL, not just the label: a manifest that
  # repoints an existing label at a DIFFERENT source must re-download, not serve
  # the stale clip for the old URL. A label-only key would silently benchmark the
  # wrong audio (same stale-cache class as the diarization-benchmark $SECS fix).
  local url_hash; url_hash="$(printf '%s' "$src" | shasum 2>/dev/null | cut -c1-10)"
  local dst="$CACHE/${label}-${url_hash:-nohash}.${ext}"
  if valid_audio "$dst"; then printf '%s' "$dst"; return 0; fi
  # Wikimedia (a primary PD source) 429s an empty User-Agent, so always send one.
  local ua="lumen-der-benchmark/1.0 (diarization eval; contact: dev@lumen.local)"
  for attempt in 1 2 3; do
    if curl -fsSL --retry 2 --max-time 180 -A "$ua" "$src" -o "$dst.tmp" 2>/dev/null && valid_audio "$dst.tmp"; then
      mv "$dst.tmp" "$dst"; rm -f "$dst.tmp"; printf '%s' "$dst"; return 0
    fi
    echo "  [$label] download attempt $attempt failed (network/throttle); retrying…" >&2; sleep 4
  done
  rm -f "$dst.tmp"; echo "  [$label] ERROR: could not fetch $src" >&2; return 1
}

# Build the concatenated wav + exact RTTM.
: > "$OUT/concat.txt"
RTTM="["; cursor=0; n=0; labels=""
while IFS='|' read -r label src start dur; do
  [[ -z "${label// }" || "${label:0:1}" == "#" ]] && continue
  label="${label// }"; start="${start// }"; dur="${dur// }"
  local_src="$(resolve_source "$label" "${src## }")" || { echo "  skipping $label (unavailable)"; continue; }
  seg="$OUT/${n}_${label}.wav"
  # Cut window, force 16 kHz mono s16 (matches the tap format the engine consumes).
  if ! ffmpeg -y -ss "$start" -i "$local_src" -t "$dur" -ac 1 -ar 16000 -c:a pcm_s16le "$seg" 2>/dev/null || ! valid_audio "$seg"; then
    echo "  [$label] ffmpeg cut failed; skipping"; continue
  fi
  actual="$(ffprobe -v error -show_entries format=duration -of default=nw=1:nk=1 "$seg")"
  printf "file '%s'\n" "$seg" >> "$OUT/concat.txt"
  end=$(awk -v c="$cursor" -v d="$actual" 'BEGIN{printf "%.3f", c+d}')
  [ "$n" -gt 0 ] && RTTM+=","
  RTTM+=$(printf '{"start":%.3f,"end":%s,"speaker":"%s"}' "$cursor" "$end" "$label")
  cursor="$end"; labels+="$label "; n=$((n+1))
done < "$MANIFEST"
RTTM+="]"

[ "$n" -ge 2 ] || { echo "ERROR: only $n usable clip(s); need >=2. Fix the manifest / sources."; exit 1; }
printf '%s' "$RTTM" > "$OUT/segments.json"
ffmpeg -y -f concat -safe 0 -i "$OUT/concat.txt" -c copy "$OUT/nspk.wav" 2>/dev/null

echo "=== built $n-speaker file (${cursor}s total): $labels"
echo "=== real DER/purity (seg=pyannote, exact $n-speaker ground truth) ==="
cd "$TAURI"
LUMEN_EVAL_WAV="$OUT/nspk.wav" LUMEN_EVAL_RTTM="$OUT/segments.json" LUMEN_EVAL_SEG=pyannote \
  cargo test --bin lumen speaker_engine::der_eval::threshold_eval -- --ignored --nocapture 2>/dev/null \
  | grep -iE "###|ref speakers|B3-F1|purity|clusters|PIPELINE|=> best"
