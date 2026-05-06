"""POST /transcribe — convert a base64 PCM chunk to transcript segments."""

from __future__ import annotations

import base64
import logging
import os
import threading
from math import gcd
from typing import Optional

import numpy as np
from fastapi import APIRouter
from pydantic import BaseModel

logger = logging.getLogger(__name__)

router = APIRouter()

# ---------------------------------------------------------------------------
# Model — loaded lazily on first request; cached for the process lifetime.
# Lock ensures concurrent requests don't all race to load the same model.
# ---------------------------------------------------------------------------

# Per-name model cache: keyed by short Whisper name (e.g. "small", "large-v3").
# Switching models at runtime is cheap apart from the one-time load — RAM cost
# is the size of each loaded model, so users that hop between sizes will pay
# for it. Acceptable trade-off vs. the alternative (restart-per-switch).
_models: dict[str, object] = {}
_models_lock = threading.Lock()
_DEFAULT_MODEL_NAME = os.environ.get("LUMEN_WHISPER_MODEL", "small")
_MODEL_DIR = os.environ.get(
    "LUMEN_MODEL_DIR",
    os.path.join(os.path.expanduser("~"), ".lumen", "models"),
)


def _resolve_model_path(name: str) -> str:
    """If the model is pre-downloaded by the Rust host into LUMEN_MODEL_DIR/<name>/,
    return that path so faster-whisper loads from disk. Otherwise return the
    short name and let huggingface_hub fetch it on demand (legacy path)."""
    local_dir = os.path.join(_MODEL_DIR, name)
    if os.path.isfile(os.path.join(local_dir, "model.bin")):
        return local_dir
    return name


def _get_model(name: str) -> object:
    if name in _models:
        return _models[name]
    with _models_lock:
        if name in _models:
            return _models[name]
        from faster_whisper import WhisperModel  # type: ignore[import-untyped]

        target = _resolve_model_path(name)
        logger.warning("[lumen] loading faster-whisper model '%s' (path=%s) …", name, target)
        _models[name] = WhisperModel(
            target,
            device="auto",
            compute_type="auto",
            download_root=_MODEL_DIR,
        )
        logger.warning("[lumen] model '%s' ready.", name)
        return _models[name]


# ---------------------------------------------------------------------------
# Request / response schemas
# ---------------------------------------------------------------------------


class TranscribeRequest(BaseModel):
    audio_b64: str  # base64-encoded little-endian i16 mono PCM
    sample_rate: int  # native capture rate (e.g. 48000)
    language: Optional[str] = None  # None → auto-detect
    model: Optional[str] = None  # short name; None → LUMEN_WHISPER_MODEL env default


class SegmentOut(BaseModel):
    text: str
    start_s: float
    end_s: float
    language: str


class TranscribeResponse(BaseModel):
    segments: list[SegmentOut]


# ---------------------------------------------------------------------------
# Endpoint
# ---------------------------------------------------------------------------

TARGET_RATE = 16_000  # faster-whisper expects 16 kHz


@router.post("/transcribe", response_model=TranscribeResponse)
def transcribe(req: TranscribeRequest) -> TranscribeResponse:
    # Decode raw i16 PCM bytes → float32 in [-1, 1].
    raw = base64.b64decode(req.audio_b64)
    samples = np.frombuffer(raw, dtype="<i2").astype(np.float32) / 32_768.0

    # Resample to 16 kHz if necessary.
    if req.sample_rate != TARGET_RATE:
        from scipy.signal import resample_poly  # type: ignore[import-untyped]

        g = gcd(TARGET_RATE, req.sample_rate)
        samples = resample_poly(samples, TARGET_RATE // g, req.sample_rate // g).astype(
            np.float32
        )

    peak = float(np.abs(samples).max()) if samples.size > 0 else 0.0
    rms = float(np.sqrt(np.mean(samples**2))) if samples.size > 0 else 0.0
    duration_s = samples.size / TARGET_RATE

    model = _get_model(req.model or _DEFAULT_MODEL_NAME)
    segments_iter, info = model.transcribe(
        samples,
        language=req.language,
        beam_size=5,
        vad_filter=True,
        vad_parameters={"min_silence_duration_ms": 500, "threshold": 0.3},
        # Each /transcribe call is an independent ~1.5 s chunk — feeding the
        # previous chunk's text as a prompt makes Whisper snowball any earlier
        # mistake into following chunks. Off for live mode.
        condition_on_previous_text=False,
    )

    result: list[SegmentOut] = []
    for seg in segments_iter:
        text = seg.text.strip()
        if text:
            result.append(
                SegmentOut(
                    text=text,
                    start_s=seg.start,
                    end_s=seg.end,
                    language=info.language,
                )
            )

    logger.warning(
        "[transcribe] dur=%.2fs rate=%d peak=%.3f rms=%.4f → %d segments lang=%s",
        duration_s,
        req.sample_rate,
        peak,
        rms,
        len(result),
        info.language if result else "—",
    )

    return TranscribeResponse(segments=result)
