"""POST /diarize — speaker diarization via pyannote.audio."""

from __future__ import annotations

import logging
import os
from collections import defaultdict
from typing import Optional

from fastapi import APIRouter, HTTPException
from pydantic import BaseModel

logger = logging.getLogger(__name__)

router = APIRouter()

_pipeline = None
_embedder = None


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


def _get_embedder(hf_token: str) -> object:
    """Load pyannote embedding inference (cached per process)."""
    global _embedder
    if _embedder is None:
        from pyannote.audio import Inference, Model  # type: ignore[import-untyped]

        model = Model.from_pretrained("pyannote/embedding", use_auth_token=hf_token)
        _embedder = Inference(model, window="whole")
    return _embedder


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
    speaker_embeddings: dict[str, list[float]]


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
    by_speaker: dict[str, list[tuple[float, float]]] = defaultdict(list)
    for turn, _, speaker in diarization.itertracks(yield_label=True):
        by_speaker[speaker].append((turn.start, turn.end))
        segments.append(
            SpeakerSegment(
                speaker_label=speaker,
                start_s=turn.start,
                end_s=turn.end,
            )
        )
    speaker_embeddings: dict[str, list[float]] = {}
    try:
        from pyannote.core import Segment  # type: ignore[import-untyped]

        embedder = _get_embedder(req.hf_token)
        for speaker, windows in by_speaker.items():
            vectors: list[list[float]] = []
            for start, end in windows:
                # Ignore unstable tiny turns.
                if end - start < 0.35:
                    continue
                emb = embedder.crop(req.audio_path, Segment(start, end))
                if emb is None:
                    continue
                flat = emb.reshape(-1).astype("float32")
                if flat.size == 0:
                    continue
                vectors.append(flat.tolist())
            if not vectors:
                continue
            dim = len(vectors[0])
            mean = [0.0] * dim
            for v in vectors:
                if len(v) != dim:
                    continue
                for i in range(dim):
                    mean[i] += float(v[i])
            count = max(len(vectors), 1)
            speaker_embeddings[speaker] = [x / count for x in mean]
    except Exception as e:  # pragma: no cover - best effort on runtime deps
        logger.warning("[lumen] speaker embedding extraction unavailable: %s", e)

    return DiarizeResponse(segments=segments, speaker_embeddings=speaker_embeddings)
