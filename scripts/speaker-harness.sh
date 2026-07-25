#!/usr/bin/env bash
# LUM-0119 — speaker-diarization regression harness, runnable from a clean clone.
#
# One command: clean clone → models → fixtures → machine-asserted DER gate.
#
#   scripts/speaker-harness.sh            # both legs (LibriSpeech + VoxConverse)
#   scripts/speaker-harness.sh nspk       # committed-fixture N-speaker leg only
#   scripts/speaker-harness.sh voxconverse# real-conversation RTTM leg only
#
# Legs:
#   nspk        — concatenates the 20 committed CC BY 4.0 LibriSpeech excerpts
#                 (fixtures/audio/librispeech/, exact synthetic ground truth) and
#                 asserts the sweep-best zero-collar DER / B3-F1 bounds.
#   voxconverse — real multi-speaker conversation `cqfmj` scored against the
#                 committed official RTTM. Audio is FETCHED (never committed) per
#                 fixtures/audio/voxconverse/manifest.tsv with SHA-256 pinning.
#
# Models: token-free sherpa-onnx GitHub releases. The embedder is fetched here
# if absent; the pyannote segmentation model is fetched by the test itself
# (`ensure_segmentation_model_available`). Everything caches under
# ~/.lumen/models and ~/.lumen/eval-cache — safe to re-run.
#
# Bounds (env-overridable) — recorded baselines + tolerance, see LUM-0119:
#   NSPK_DER_MAX / NSPK_B3F1_MIN    — committed-fixture leg
#     (baseline 2026-07-26: best zero-collar DER 15.95% @ thresh 0.60, miss-
#      dominated 10.62%; best B3-F1 0.980 @ 0.45 — bounds = baseline + margin)
#   CQFMJ_DER_MAX                   — VoxConverse leg (baseline 12.34% zero-collar)
#
# This script is both the CI entry (.github/workflows/speaker-harness.yml) and
# the release-checklist gate. Exit 0 = no regression.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TAURI="$ROOT/apps/desktop/src-tauri"
OUT="${TMPDIR:-/tmp}/lumen-speaker-harness"
MODELS="$HOME/.lumen/models"
EMB_FILE="$MODELS/speaker-embedding-wespeaker-resnet34-lm.onnx"
EMB_URL="https://github.com/k2-fsa/sherpa-onnx/releases/download/speaker-recongition-models/wespeaker_en_voxceleb_resnet34_LM.onnx"
LEG="${1:-all}"

NSPK_DER_MAX="${NSPK_DER_MAX:-0.20}"
NSPK_B3F1_MIN="${NSPK_B3F1_MIN:-0.93}"
CQFMJ_DER_MAX="${CQFMJ_DER_MAX:-0.16}"

command -v ffmpeg >/dev/null || { echo "ffmpeg required (brew install ffmpeg / apt-get install ffmpeg)"; exit 1; }
mkdir -p "$OUT" "$MODELS"

sha256() { if command -v sha256sum >/dev/null; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi; }

# ---------------------------------------------------------------------------
# 1. Embedding model (the segmentation model downloads inside the test).
# ---------------------------------------------------------------------------
if [ ! -f "$EMB_FILE" ]; then
  echo "== fetching embedding model (token-free sherpa-onnx release)"
  curl -fL --retry 3 -o "$EMB_FILE.part" "$EMB_URL"
  mv "$EMB_FILE.part" "$EMB_FILE"
fi
[ "$(wc -c < "$EMB_FILE")" -gt 1000000 ] || { echo "embedding model suspiciously small"; exit 1; }

run_gate() { # wav rttm der_max b3f1_min label
  local wav="$1" rttm="$2" der_max="$3" b3f1_min="$4" label="$5"
  local log="$OUT/gate-$label.log"
  echo "== DER gate [$label]: max_der=$der_max min_b3f1=${b3f1_min:-none}"
  if ( cd "$TAURI" && \
    env LUMEN_EVAL_WAV="$wav" LUMEN_EVAL_RTTM="$rttm" LUMEN_EVAL_SEG=pyannote \
    LUMEN_EVAL_ASSERT_DER_MAX="$der_max" \
    ${b3f1_min:+LUMEN_EVAL_ASSERT_MIN_B3F1="$b3f1_min"} \
    cargo test --bin lumen speaker_engine::der_eval::threshold_eval -- --ignored --nocapture ) \
    > "$log" 2>&1; then
    grep -E "###|ref speakers|=> best|DER gate" "$log" || true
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
  run_gate "$OUT/nspk.wav" "$OUT/nspk.segments.json" "$NSPK_DER_MAX" "$NSPK_B3F1_MIN" "librispeech-${n}spk"
fi

# ---------------------------------------------------------------------------
# 3. Leg: VoxConverse cqfmj — real conversation vs the official RTTM.
# ---------------------------------------------------------------------------
if [ "$LEG" = "all" ] || [ "$LEG" = "voxconverse" ]; then
  VOXFIX="$ROOT/fixtures/audio/voxconverse"
  CACHE="$HOME/.lumen/eval-cache"
  mkdir -p "$CACHE"
  IFS=$'\t' read -r _f url sha _notes < <(grep -v '^#' "$VOXFIX/manifest.tsv" | head -1)
  WAV="$CACHE/voxconverse-cqfmj.wav"
  # Prefer the developer-local official copy when present.
  LOCAL_COPY="$ROOT/.loopdriver/fixtures/voxconverse/cqfmj.wav"
  if [ ! -f "$WAV" ] && [ -f "$LOCAL_COPY" ]; then cp "$LOCAL_COPY" "$WAV"; fi
  if [ ! -f "$WAV" ]; then
    echo "== fetching VoxConverse cqfmj audio (never committed; see $VOXFIX/ATTRIBUTION.md)"
    if ! curl -fL --retry 3 -o "$WAV.part" "$url"; then
      echo "!! VoxConverse leg SKIPPED: audio fetch failed ($url)."
      echo "!! The nspk leg still gates; re-run 'scripts/speaker-harness.sh voxconverse' with network."
      [ "$LEG" = "voxconverse" ] && exit 1
      exit 0
    fi
    mv "$WAV.part" "$WAV"
  fi
  [ "$(sha256 "$WAV")" = "$sha" ] || { echo "cqfmj.wav checksum mismatch — refusing to score"; exit 1; }
  # Official RTTM (committed, CC BY 4.0) → the RefSeg JSON the harness consumes.
  awk '$1=="SPEAKER" {printf "%s{\"start\":%s,\"end\":%s,\"speaker\":\"%s\"}", (NR>1?",":"["), $4, $4+$5, $8} END {print "]"}' \
    "$VOXFIX/cqfmj.rttm" > "$OUT/cqfmj.segments.json"
  run_gate "$WAV" "$OUT/cqfmj.segments.json" "$CQFMJ_DER_MAX" "" "voxconverse-cqfmj"
fi

echo "== speaker harness PASS"
