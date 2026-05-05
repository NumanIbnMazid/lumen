"""POST /diarize — speaker diarization via pyannote.audio."""

from __future__ import annotations

import logging
import os
from typing import Optional

from fastapi import APIRouter, HTTPException
from pydantic import BaseModel

logger = logging.getLogger(__name__)

router = APIRouter()

_pipeline = None


def _get_pipeline(hf_token: str) -> object:
    """Load pyannote speaker-diarization pipeline (cached per process)."""
    global _pipeline
    if _pipeline is None:
        from pyannote.audio import Pipeline  # type: ignore[import-untyped]

        logger.warning(
            "[lumen] loading pyannote speaker-diarization-3.1 "
            "(first run downloads ~1 GB) …"
        )
        _pipeline = Pipeline.from_pretrained(
            "pyannote/speaker-diarization-3.1",
            use_auth_token=hf_token,
        )
        logger.warning("[lumen] pyannote pipeline ready.")
    return _pipeline


class DiarizeRequest(BaseModel):
    audio_path: str  # absolute path to a decoded WAV file on disk
    hf_token: str
    num_speakers: Optional[int] = None  # hint; None → auto-detect


class SpeakerSegment(BaseModel):
    speaker_label: str  # e.g. "SPEAKER_00"
    start_s: float
    end_s: float


class DiarizeResponse(BaseModel):
    segments: list[SpeakerSegment]


@router.post("/diarize", response_model=DiarizeResponse)
def diarize(req: DiarizeRequest) -> DiarizeResponse:
    if not os.path.isfile(req.audio_path):
        raise HTTPException(status_code=500, detail=f"audio_path does not exist: {req.audio_path}")

    pipeline = _get_pipeline(req.hf_token)
    kwargs: dict[str, object] = {}
    if req.num_speakers is not None:
        kwargs["num_speakers"] = req.num_speakers

    diarization = pipeline(req.audio_path, **kwargs)

    segments: list[SpeakerSegment] = []
    for turn, _, speaker in diarization.itertracks(yield_label=True):
        segments.append(
            SpeakerSegment(
                speaker_label=speaker,
                start_s=turn.start,
                end_s=turn.end,
            )
        )

    return DiarizeResponse(segments=segments)
