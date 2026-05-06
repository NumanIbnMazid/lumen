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

# Pre-download the whisper model into the image so the container starts
# instantly on first run (no 145 MB download per fresh container). Override
# the model name with --build-arg LUMEN_WHISPER_MODEL=tiny|base|small|medium.
ARG LUMEN_WHISPER_MODEL=small
ENV LUMEN_WHISPER_MODEL=${LUMEN_WHISPER_MODEL}
ENV LUMEN_MODEL_DIR=/opt/lumen/models
RUN python -c "from faster_whisper import WhisperModel; WhisperModel('${LUMEN_WHISPER_MODEL}', download_root='/opt/lumen/models')"

ENV SIDECAR_HOST=0.0.0.0
ENV SIDECAR_PORT=8765

EXPOSE 8765

HEALTHCHECK --interval=10s --timeout=5s --start-period=60s --retries=5 \
    CMD python -c "import urllib.request; urllib.request.urlopen('http://localhost:8765/health')"

CMD ["python", "-m", "lumen_ai.main"]
