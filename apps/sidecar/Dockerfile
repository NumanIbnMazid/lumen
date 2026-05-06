FROM python:3.11-slim

RUN apt-get update && apt-get install -y --no-install-recommends \
    build-essential \
    libsndfile1 \
    ffmpeg \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app

# Install uv then install project deps separately from source copy so the
# layer is cached as long as pyproject.toml doesn't change.
RUN pip install --no-cache-dir uv

COPY pyproject.toml .
RUN uv pip install --system --no-cache .

COPY lumen_ai ./lumen_ai

# Whisper model pre-download removed in brief 0007 — live ASR now runs
# in-process via whisper-rs on the Rust side. The sidecar only owns
# diarize + summarize; model storage is managed by the Rust downloader.
ENV LUMEN_MODEL_DIR=/opt/lumen/models

ENV SIDECAR_HOST=0.0.0.0
ENV SIDECAR_PORT=8765

EXPOSE 8765

HEALTHCHECK --interval=10s --timeout=5s --start-period=60s --retries=5 \
    CMD python -c "import urllib.request; urllib.request.urlopen('http://localhost:8765/health')"

CMD ["python", "-m", "lumen_ai.main"]
