#!/usr/bin/env bash
# Real DER/purity benchmark on INTERNET-SOURCED, exactly-labelled audio.
#
# The local test-data/ recordings have no per-segment diarization reference (RTTM),
# so they can only be scored by cluster count. This builds a controlled 2-speaker
# file from two checksum-pinned LibriSpeech readers — concatenated at known
# boundaries. Because each source is one
# speaker, the ground-truth RTTM is exact (better than an approximate pyannote
# reference), so `der_eval`'s RTTM mode reports true B-cubed F1 / purity / pipeline
# DER for the shippable pyannote-seg + ResNet34-LM pipeline.
#
# Requires: ffmpeg and the ONNX models. No network, vendor keys, or billing.
#
# Usage:  scripts/der-real-benchmark.sh
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TAURI="$ROOT/apps/desktop/src-tauri"
OUT="${TMPDIR:-/tmp}/lumen-der-real"
mkdir -p "$OUT"
command -v ffmpeg >/dev/null || { echo "ffmpeg required (brew install ffmpeg)"; exit 1; }

A_SRC="$ROOT/fixtures/audio/librispeech/1089.wav"
B_SRC="$ROOT/fixtures/audio/librispeech/1188.wav"
sha256() { if command -v sha256sum >/dev/null; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi; }
[ "$(sha256 "$A_SRC")" = "91f6e52902fd6448a5ff1516e24c076847a445e041d1a4301f7dbec092b425c5" ] || { echo "speaker A checksum mismatch"; exit 1; }
[ "$(sha256 "$B_SRC")" = "f515999c50c7681a38ff592cb2378c1450b23ce44a3eb1e8fdfc05f49029f8d8" ] || { echo "speaker B checksum mismatch"; exit 1; }

# 4 turns A/B/A/B at 16 kHz mono s16, distinct windows per speaker.
ffmpeg -y -i "$A_SRC" -ss 0 -to 4 -ac 1 -ar 16000 -c:a pcm_s16le "$OUT/a1.wav" 2>/dev/null
ffmpeg -y -i "$B_SRC" -ss 0 -to 4 -ac 1 -ar 16000 -c:a pcm_s16le "$OUT/b1.wav" 2>/dev/null
ffmpeg -y -i "$A_SRC" -ss 4 -to 8 -ac 1 -ar 16000 -c:a pcm_s16le "$OUT/a2.wav" 2>/dev/null
ffmpeg -y -i "$B_SRC" -ss 4 -to 8 -ac 1 -ar 16000 -c:a pcm_s16le "$OUT/b2.wav" 2>/dev/null
printf "file '%s'\nfile '%s'\nfile '%s'\nfile '%s'\n" \
  "$OUT/a1.wav" "$OUT/b1.wav" "$OUT/a2.wav" "$OUT/b2.wav" > "$OUT/concat.txt"
ffmpeg -y -f concat -safe 0 -i "$OUT/concat.txt" -c copy "$OUT/twospk.wav" 2>/dev/null

# Exact ground truth (seconds) — matches the four 4-second turns above.
cat > "$OUT/segments.json" <<'JSON'
[{"start":0.0,"end":4.0,"speaker":"A"},{"start":4.0,"end":8.0,"speaker":"B"},{"start":8.0,"end":12.0,"speaker":"A"},{"start":12.0,"end":16.0,"speaker":"B"}]
JSON

echo "=== real DER/purity (seg=pyannote, exact 2-speaker ground truth) ==="
cd "$TAURI"
LUMEN_EVAL_WAV="$OUT/twospk.wav" LUMEN_EVAL_RTTM="$OUT/segments.json" LUMEN_EVAL_SEG=pyannote \
  cargo test --bin lumen speaker_engine::der_eval::threshold_eval -- --ignored --nocapture 2>/dev/null \
  | grep -iE "###|ref speakers|B3-F1|purity|clusters|PIPELINE|=> best"
