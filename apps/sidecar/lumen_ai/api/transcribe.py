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

_model = None
_model_lock = threading.Lock()
_MODEL_NAME = os.environ.get("LUMEN_WHISPER_MODEL", "base")
_MODEL_DIR = os.environ.get(
    "LUMEN_MODEL_DIR",
    os.path.join(os.path.expanduser("~"), ".lumen", "models"),
)


def _get_model() -> object:
    global _model
    if _model is None:
        with _model_lock:
            if _model is None:
                from faster_whisper import WhisperModel  # type: ignore[import-untyped]

                logger.warning(
                    "[lumen] loading faster-whisper model '%s' from %s …",
                    _MODEL_NAME,
                    _MODEL_DIR,
                )
                _model = WhisperModel(
                    _MODEL_NAME,
                    device="auto",
                    compute_type="auto",
                    download_root=_MODEL_DIR,
                )
                logger.warning("[lumen] model ready.")
    return _model


# ---------------------------------------------------------------------------
# Request / response schemas
# ---------------------------------------------------------------------------


class TranscribeRequest(BaseModel):
    audio_b64: str  # base64-encoded little-endian i16 mono PCM
    sample_rate: int  # native capture rate (e.g. 48000)
    language: Optional[str] = None  # None → auto-detect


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

    model = _get_model()
    segments_iter, info = model.transcribe(
        samples,
        language=req.language,
        beam_size=5,
        vad_filter=True,
        vad_parameters={"min_silence_duration_ms": 500, "threshold": 0.3},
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
