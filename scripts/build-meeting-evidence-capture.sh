#!/usr/bin/env bash
# Free current-engine replay of verified original Speechmatics finals and registered AMI PCM.
# Usage: scripts/build-meeting-evidence-capture.sh --vendor speechmatics \
#   --wav PATH --out-dir NEW_DIRECTORY [--source-dir DIR]
# Outputs explicit headless evidence; never replaces frozen live captures or proves native UI.
# The destination must not exist. Licensed corpus derivatives remain gitignored.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SOURCE_DIR="$ROOT/.qa-fixtures/live-sequence"
OUT_DIR=""
AMI_WAV=""
VENDOR=speechmatics
while [ $# -gt 0 ]; do
  case "$1" in
    --vendor|--source-dir|--out-dir|--wav)
      [ $# -ge 2 ] || { echo "error: $1 needs a value" >&2; exit 2; }
      case "$1" in
        --vendor) VENDOR="$2" ;;
        --source-dir) SOURCE_DIR="$2" ;;
        --out-dir) OUT_DIR="$2" ;;
        --wav) AMI_WAV="$2" ;;
      esac
      shift 2 ;;
    -h|--help) sed -n '2,6p' "${BASH_SOURCE[0]}"; exit 0 ;;
    *) echo "error: unknown argument $1" >&2; exit 2 ;;
  esac
done
[ "$VENDOR" = speechmatics ] || { echo 'error: only verified Speechmatics reconstruction is implemented; other vendors are refused' >&2; exit 2; }
[ -n "$OUT_DIR" ] && [ -f "$AMI_WAV" ] || { echo 'error: --out-dir NEW_DIRECTORY and --wav REGISTERED_WAV are required' >&2; exit 2; }
[ ! -e "$OUT_DIR" ] && [ ! -L "$OUT_DIR" ] || { echo 'error: destination already exists; refusing overwrite' >&2; exit 2; }
# Resolve paths before Cargo changes directory. Python performs no audio transformation.
SOURCE_DIR="$(python3 -c 'import os,sys; print(os.path.abspath(sys.argv[1]))' "$SOURCE_DIR")"
OUT_DIR="$(python3 -c 'import os,sys; print(os.path.abspath(sys.argv[1]))' "$OUT_DIR")"
AMI_WAV="$(python3 -c 'import os,sys; print(os.path.abspath(sys.argv[1]))' "$AMI_WAV")"
for model in pyannote-segmentation-3.0.onnx speaker-embedding-wespeaker-resnet34-lm.onnx; do
  [ -f "$HOME/.lumen/models/$model" ] || { echo "error: local model missing: $model" >&2; exit 1; }
done
cd "$ROOT"
"$ROOT/apps/api/node_modules/.bin/tsx" scripts/meeting-evidence-replay.ts prepare "$VENDOR" "$SOURCE_DIR" "$OUT_DIR"
# Isolated from the native bundled build and other workers' Cargo artifacts.
export CARGO_TARGET_DIR="${LUMEN_REPLAY_TARGET_DIR:-$ROOT/.qa-fixtures/meeting-replay-target}"
export LUMEN_MEETING_CAPTURE_OUT_DIR="$OUT_DIR"
export LUMEN_MEETING_REPLAY_WAV="$AMI_WAV"
export LUMEN_MEETING_REPLAY_INPUT_SHA256
LUMEN_MEETING_REPLAY_INPUT_SHA256="$(shasum -a 256 "$OUT_DIR/input.json" | awk '{print $1}')"
cargo test --manifest-path "$ROOT/apps/desktop/src-tauri/Cargo.toml" -p lumen --bin lumen \
  speaker_engine::der_eval::meeting_replay::faithful_meeting_evidence_capture_replay -- --ignored --nocapture
"$ROOT/apps/api/node_modules/.bin/tsx" scripts/meeting-evidence-replay.ts seal "$VENDOR" "$SOURCE_DIR" "$OUT_DIR"
