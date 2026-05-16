"""POST /diarize — speaker diarization via pyannote.audio."""

from __future__ import annotations

import asyncio
import logging
import os
import threading
import wave
from collections import defaultdict
from pathlib import Path
from typing import Any

from fastapi import APIRouter, HTTPException
from fastapi.concurrency import run_in_threadpool
from pydantic import BaseModel, Field

logger = logging.getLogger(__name__)

router = APIRouter()

_MAX_AUDIO_DURATION_SECONDS = 6 * 60 * 60
_MAX_SPEAKERS = 32
_DEFAULT_ALLOWED_AUDIO_ROOT = Path.home() / ".lumen" / "recordings"
_diarize_semaphore = asyncio.Semaphore(1)
_cache_lock = threading.Lock()
_pipelines: dict[str, object] = {}
_embedders: dict[str, object] = {}


def _resolve_allowed_audio_root() -> Path:
    root = os.environ.get("LUMEN_ALLOWED_AUDIO_ROOT")
    if root:
        return Path(root).expanduser().resolve()
    return _DEFAULT_ALLOWED_AUDIO_ROOT.resolve()


def _validate_audio_path(path_raw: str) -> Path:
    path = Path(path_raw).expanduser()
    if not path.is_absolute():
        raise HTTPException(status_code=400, detail="audio_path must be absolute")

    if path.suffix.lower() != ".wav":
        raise HTTPException(status_code=400, detail="audio_path must point to a .wav file")

    try:
        resolved = path.resolve(strict=True)
    except FileNotFoundError as exc:
        raise HTTPException(status_code=400, detail="audio file not found") from exc
    except OSError as exc:
        raise HTTPException(status_code=400, detail="invalid audio_path") from exc

    if not resolved.is_file():
        raise HTTPException(status_code=400, detail="audio file not found")

    allowed_root = _resolve_allowed_audio_root()
    try:
        resolved.relative_to(allowed_root)
    except ValueError as exc:
        raise HTTPException(status_code=400, detail="audio_path is outside allowed root") from exc

    return resolved


def _audio_duration_seconds(path: Path) -> float:
    with wave.open(str(path), "rb") as audio_file:
        frames = audio_file.getnframes()
        sample_rate = audio_file.getframerate()
    if sample_rate <= 0:
        raise HTTPException(status_code=400, detail="invalid WAV sample rate")
    return float(frames) / float(sample_rate)


def _get_pipeline(hf_token: str) -> object:
    """Load pyannote speaker-diarization pipeline (cached per token)."""
    cached = _pipelines.get(hf_token)
    if cached is not None:
        return cached
    with _cache_lock:
        cached = _pipelines.get(hf_token)
        if cached is not None:
            return cached
        from pyannote.audio import Pipeline  # type: ignore[import-untyped]

        logger.info(
            "[lumen] loading pyannote speaker-diarization-3.1 (first run downloads ~1 GB)"
        )
        pipeline = Pipeline.from_pretrained(
            "pyannote/speaker-diarization-3.1",
            token=hf_token,
        )
        _pipelines[hf_token] = pipeline
        logger.info("[lumen] pyannote pipeline ready.")
        return pipeline


def _get_embedder(hf_token: str) -> object:
    """Load pyannote embedding inference (cached per token)."""
    cached = _embedders.get(hf_token)
    if cached is not None:
        return cached
    with _cache_lock:
        cached = _embedders.get(hf_token)
        if cached is not None:
            return cached
        from pyannote.audio import Inference, Model  # type: ignore[import-untyped]

        model = Model.from_pretrained("pyannote/embedding", token=hf_token)
        embedder = Inference(model, window="whole")
        _embedders[hf_token] = embedder
        return embedder


class DiarizeRequest(BaseModel):
    audio_path: str  # absolute path to a decoded WAV file on disk
    hf_token: str = Field(min_length=1)
    num_speakers: int | None = Field(default=None, ge=1, le=_MAX_SPEAKERS)


class SpeakerSegment(BaseModel):
    speaker_label: str  # e.g. "SPEAKER_00"
    start_s: float
    end_s: float


class DiarizeResponse(BaseModel):
    segments: list[SpeakerSegment]
    speaker_embeddings: dict[str, list[float]]
    speaker_embeddings_error: str | None = None


def _embedding_runtime_errors() -> tuple[type[BaseException], ...]:
    runtime_errors: list[type[BaseException]] = [ImportError, RuntimeError]
    try:
        import torch  # type: ignore[import-untyped]

        runtime_errors.append(torch.cuda.OutOfMemoryError)
    except Exception:
        # torch import may fail in minimal test env; keep fallback list.
        pass
    return tuple(runtime_errors)


def health_snapshot() -> dict[str, Any]:
    torch_cuda: bool | None = None
    try:
        import torch  # type: ignore[import-untyped]

        torch_cuda = bool(torch.cuda.is_available())
    except Exception:
        torch_cuda = None

    return {
        "pyannote_loaded": bool(_pipelines),
        "pyannote_embedder_loaded": bool(_embedders),
        "allowed_audio_root": str(_resolve_allowed_audio_root()),
        "hf_home": os.environ.get("HF_HOME"),
        "hf_hub_cache": os.environ.get("HF_HUB_CACHE"),
        "torch_cuda": torch_cuda,
    }


@router.post("/diarize", response_model=DiarizeResponse)
async def diarize(req: DiarizeRequest) -> DiarizeResponse:
    audio_path = _validate_audio_path(req.audio_path)
    duration_seconds = _audio_duration_seconds(audio_path)
    if duration_seconds > _MAX_AUDIO_DURATION_SECONDS:
        raise HTTPException(status_code=400, detail="audio duration exceeds 6 hours")

    kwargs: dict[str, object] = {}
    if req.num_speakers is not None:
        kwargs["num_speakers"] = req.num_speakers

    async with _diarize_semaphore:
        pipeline = _get_pipeline(req.hf_token)
        diarization = await run_in_threadpool(pipeline, str(audio_path), **kwargs)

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
        speaker_embeddings_error: str | None = None
        try:
            from pyannote.core import Segment  # type: ignore[import-untyped]

            embedder = _get_embedder(req.hf_token)
            for speaker, windows in by_speaker.items():
                vectors: list[list[float]] = []
                for start, end in windows:
                    # Ignore unstable tiny turns.
                    if end - start < 0.35:
                        continue
                    emb = embedder.crop(str(audio_path), Segment(start, end))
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
                for vector in vectors:
                    if len(vector) != dim:
                        continue
                    for i in range(dim):
                        mean[i] += float(vector[i])
                count = max(len(vectors), 1)
                speaker_embeddings[speaker] = [x / count for x in mean]
        except _embedding_runtime_errors() as exc:  # pragma: no cover - runtime deps
            speaker_embeddings_error = "embedding_unavailable"
            logger.warning("[lumen] speaker embedding extraction unavailable: %s", exc)

    return DiarizeResponse(
        segments=segments,
        speaker_embeddings=speaker_embeddings,
        speaker_embeddings_error=speaker_embeddings_error,
    )
