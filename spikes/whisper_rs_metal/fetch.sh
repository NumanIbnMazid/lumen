#!/usr/bin/env bash
# fetch.sh — one-time downloads for the whisper-rs Metal spike.
set -euo pipefail
cd "$(dirname "$0")"

if [[ ! -f ggml-tiny-q5_1.bin ]]; then
  echo "[fetch] ggml-tiny-q5_1.bin (~32 MB) …"
  curl -L --fail -o ggml-tiny-q5_1.bin \
    "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-tiny-q5_1.bin"
fi

if [[ ! -f jfk.wav ]]; then
  echo "[fetch] jfk.wav (sample 16 kHz mono) …"
  curl -L --fail -o jfk.wav \
    "https://raw.githubusercontent.com/ggml-org/whisper.cpp/master/samples/jfk.wav"
fi

echo "[fetch] ✓ ready. Now: cargo run --release"
