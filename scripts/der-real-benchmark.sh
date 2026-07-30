#!/usr/bin/env bash
# Real DER/purity benchmark on INTERNET-SOURCED, exactly-labelled audio.
#
# The local test-data/ recordings have no per-segment diarization reference (RTTM),
# so they can only be scored by cluster count. This builds a controlled 2-speaker
# file from two genuinely single-speaker public-domain speeches — speaker A = the
# committed jfk.wav (JFK), speaker B = a public-domain governor's inaugural pulled
# from archive.org — concatenated at KNOWN boundaries. Because each source is one
# speaker, the ground-truth RTTM is exact (better than an approximate pyannote
# reference), so `der_eval`'s RTTM mode reports true B-cubed F1 / purity / pipeline
# DER for the shippable pyannote-seg + ResNet34-LM pipeline.
#
# Requires: ffmpeg, curl, and the ONNX models (present once the desktop app has run).
# No vendor keys / no billing. Network needed once to fetch speaker B (cached).
#
# Usage:  scripts/der-real-benchmark.sh
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TAURI="$ROOT/apps/desktop/src-tauri"
OUT="${TMPDIR:-/tmp}/lumen-der-real"
mkdir -p "$OUT"
command -v ffmpeg >/dev/null || { echo "ffmpeg required (brew install ffmpeg)"; exit 1; }

JFK="$ROOT/spikes/whisper_rs_metal/jfk.wav"
[ -f "$JFK" ] || { echo "missing $JFK"; exit 1; }

# Speaker B: a public-domain single-speaker speech (archive.org). Cached in a stable
# per-user dir so repeat runs don't re-hit the network (archive.org throttles rapid
# repeats). Override with LUMEN_DER_SPEAKER_B=/path/to/single-speaker.(mp3|wav).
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

# 4 turns A/B/A/B at 16 kHz mono s16, distinct windows per speaker.
ffmpeg -y -i "$JFK"   -ss 0.5 -to 5.5  -ac 1 -ar 16000 -c:a pcm_s16le "$OUT/a1.wav" 2>/dev/null
ffmpeg -y -i "$B_SRC" -ss 60  -to 75   -ac 1 -ar 16000 -c:a pcm_s16le "$OUT/b1.wav" 2>/dev/null
ffmpeg -y -i "$JFK"   -ss 5.5 -to 10.5 -ac 1 -ar 16000 -c:a pcm_s16le "$OUT/a2.wav" 2>/dev/null
ffmpeg -y -i "$B_SRC" -ss 200 -to 215  -ac 1 -ar 16000 -c:a pcm_s16le "$OUT/b2.wav" 2>/dev/null
printf "file '%s'\nfile '%s'\nfile '%s'\nfile '%s'\n" \
  "$OUT/a1.wav" "$OUT/b1.wav" "$OUT/a2.wav" "$OUT/b2.wav" > "$OUT/concat.txt"
ffmpeg -y -f concat -safe 0 -i "$OUT/concat.txt" -c copy "$OUT/twospk.wav" 2>/dev/null

# Exact ground truth (seconds) — matches the 5/15/5/15 segment lengths above.
cat > "$OUT/segments.json" <<'JSON'
[{"start":0.0,"end":5.0,"speaker":"A"},{"start":5.0,"end":20.0,"speaker":"B"},{"start":20.0,"end":25.0,"speaker":"A"},{"start":25.0,"end":40.0,"speaker":"B"}]
JSON

echo "=== real DER/purity (seg=pyannote, exact 2-speaker ground truth) ==="
cd "$TAURI"
LUMEN_EVAL_WAV="$OUT/twospk.wav" LUMEN_EVAL_RTTM="$OUT/segments.json" LUMEN_EVAL_SEG=pyannote \
  cargo test --bin lumen speaker_engine::der_eval::threshold_eval -- --ignored --nocapture 2>/dev/null \
  | grep -iE "###|ref speakers|B3-F1|purity|clusters|PIPELINE|=> best"
