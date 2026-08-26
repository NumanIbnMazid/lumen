#!/usr/bin/env bash
# U0 (checkpoint 2026-08-12) — regenerate the meeting-capture row / speaker-
# frame / speaker-roster files the desktop TypeScript scorers read
# (captionRowStability.test.ts, meetingRowTruth.test.ts,
# meetingCaptionQuality.test.ts) by REPLAYING an already-captured vendor
# session's finals through TODAY's production LiveTranscriptBuffer +
# SpeakerEngine, instead of trusting whatever speaker_id the engine assigned
# at the original paid-capture moment.
#
# Why replay an existing capture instead of resynthesizing from AMI ground
# truth: a final built on a truth boundary arrives on a boundary the engine
# did not have to infer, which is the exact thing under test — see the doc
# comment on `speaker_engine::der_eval::meeting_evidence_capture_replay` for
# the measured reason this run rejected that design.
#
# Free lane only: no vendor key, no network call. It reads a vendor rows
# capture ALREADY on disk (the vendor session was paid for once, previously)
# and the registered public AMI PCM slice, and drives the real Rust speaker
# pipeline locally, the same way scripts/der-real-benchmark.sh and
# scripts/speaker-harness.sh do.
#
# Usage:
#   scripts/build-meeting-evidence-capture.sh [--vendor NAME]... \
#     [--source-dir DIR] [--out-dir DIR]
#
#   --vendor NAME     Repeatable. One of speechmatics|soniox|elevenlabs.
#                      Default: all three.
#   --source-dir DIR   Directory holding the already-captured
#                      <vendor>-meeting-rows.json to replay finals from.
#                      Default: .qa-fixtures/live-sequence (the paid captures
#                      this repository already has).
#   --out-dir DIR      Where to write the regenerated
#                      <vendor>-meeting-{rows,speaker-frames,speakers}.json.
#                      Default: .qa-fixtures/live-sequence/regenerated — a
#                      subdirectory of the already-gitignored capture
#                      directory, kept separate from the source files on
#                      purpose so this can never silently overwrite (or need)
#                      the paid captures it reads. Point --out-dir at
#                      .qa-fixtures/live-sequence directly only if you mean to
#                      replace the live fixtures the desktop suite reads.
#
# Preconditions, checked before spending any wall-clock time:
#   - the registered AMI ES2004a 720-840s slice (run
#     `bash scripts/speaker-harness.sh ami` once if it is missing);
#   - the on-disk segmentation + speaker-embedding ONNX models (the desktop
#     app or `bash scripts/speaker-harness.sh` fetches these once);
#   - a <vendor>-meeting-rows.json under --source-dir for every requested
#     vendor.
#
# Does not commit anything and does not touch git. The regenerated capture is
# a licensed-corpus (AMI) derivative and must never be committed — see
# docs/project/testing/labelled-audio-fixture-registry.md.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TAURI="$ROOT/apps/desktop/src-tauri"
AMI_WAV="${TMPDIR:-/tmp}/lumen-speaker-harness/ami-es2004a-720-840.wav"

VENDORS=()
SOURCE_DIR="$ROOT/.qa-fixtures/live-sequence"
OUT_DIR="$ROOT/.qa-fixtures/live-sequence/regenerated"

usage() {
  sed -n '2,40p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
}

while [ $# -gt 0 ]; do
  case "$1" in
    --vendor)
      [ $# -ge 2 ] || { echo "error: --vendor needs a value" >&2; exit 2; }
      VENDORS+=("$2")
      shift 2
      ;;
    --source-dir)
      [ $# -ge 2 ] || { echo "error: --source-dir needs a value" >&2; exit 2; }
      SOURCE_DIR="$2"
      shift 2
      ;;
    --out-dir)
      [ $# -ge 2 ] || { echo "error: --out-dir needs a value" >&2; exit 2; }
      OUT_DIR="$2"
      shift 2
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "error: unrecognized argument: $1" >&2
      usage >&2
      exit 2
      ;;
  esac
done

if [ ${#VENDORS[@]} -eq 0 ]; then
  VENDORS=(speechmatics soniox elevenlabs)
fi
for vendor in "${VENDORS[@]}"; do
  case "$vendor" in
    speechmatics|soniox|elevenlabs) ;;
    *)
      echo "error: unknown vendor '$vendor' (expected speechmatics|soniox|elevenlabs)" >&2
      exit 2
      ;;
  esac
done

echo "=== build-meeting-evidence-capture: preconditions ==="

if [ ! -f "$AMI_WAV" ]; then
  echo "error: the registered AMI meeting slice is missing at $AMI_WAV" >&2
  echo "       run \`bash scripts/speaker-harness.sh ami\` once to build it, then retry." >&2
  exit 1
fi
echo "AMI slice present: $AMI_WAV"

MODELS="$HOME/.lumen/models"
for model in "pyannote-segmentation-3.0.onnx" "speaker-embedding-wespeaker-resnet34-lm.onnx"; do
  if [ ! -f "$MODELS/$model" ]; then
    echo "error: on-disk model missing at $MODELS/$model" >&2
    echo "       run the desktop app once, or \`bash scripts/speaker-harness.sh\`, to fetch it." >&2
    exit 1
  fi
done
echo "on-disk ONNX models present: $MODELS"

MISSING_SOURCES=0
for vendor in "${VENDORS[@]}"; do
  source_rows="$SOURCE_DIR/${vendor}-meeting-rows.json"
  if [ ! -f "$source_rows" ]; then
    echo "error: no already-captured rows file for $vendor at $source_rows" >&2
    MISSING_SOURCES=1
  fi
done
if [ "$MISSING_SOURCES" -ne 0 ]; then
  echo "       nothing to replay $vendor from — a vendor session must already have been paid for and" >&2
  echo "       captured once before this generator can replay it. Refusing to fabricate finals." >&2
  exit 1
fi

mkdir -p "$OUT_DIR"
echo "output directory: $OUT_DIR"
echo

FAILED=()
for vendor in "${VENDORS[@]}"; do
  source_rows="$SOURCE_DIR/${vendor}-meeting-rows.json"
  echo "=== $vendor: replaying $source_rows ==="
  if ! ( cd "$TAURI" && \
      LUMEN_MEETING_CAPTURE_VENDOR="$vendor" \
      LUMEN_MEETING_CAPTURE_SOURCE_ROWS="$source_rows" \
      LUMEN_MEETING_CAPTURE_OUT_DIR="$OUT_DIR" \
      cargo test -p lumen --bin lumen \
        speaker_engine::der_eval::meeting_evidence_capture_replay \
        -- --ignored --nocapture ); then
    echo "!!! $vendor replay FAILED" >&2
    FAILED+=("$vendor")
  fi
  echo
done

echo "=== summary ==="
for vendor in "${VENDORS[@]}"; do
  rows="$OUT_DIR/${vendor}-meeting-rows.json"
  speakers="$OUT_DIR/${vendor}-meeting-speakers.json"
  frames="$OUT_DIR/${vendor}-meeting-speaker-frames.json"
  if [ -f "$rows" ] && [ -f "$speakers" ] && [ -f "$frames" ]; then
    echo "$vendor: OK -> $rows, $frames, $speakers"
  else
    echo "$vendor: NO OUTPUT (see failure above)"
  fi
done

if [ ${#FAILED[@]} -gt 0 ]; then
  echo
  echo "FAILED vendors: ${FAILED[*]}" >&2
  exit 1
fi
