"""API router — aggregates all endpoint modules.

/transcribe is intentionally absent: live ASR runs in the desktop host.
The sidecar owns diarization only (pyannote).
"""

from __future__ import annotations

from fastapi import APIRouter

from lumen_ai.api import diarize as _diarize

router = APIRouter()


@router.get("/health")
def health() -> dict[str, object]:
    """Liveness probe used by the Rust host to confirm the sidecar is ready."""
    return {
        "status": "ok",
        "version": "0.1.0",
        **_diarize.health_snapshot(),
    }


router.include_router(_diarize.router)
