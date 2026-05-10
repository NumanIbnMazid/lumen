"""API router — aggregates all endpoint modules.

/transcribe is intentionally absent: live ASR runs in the desktop host.
The sidecar owns diarization only (pyannote).
"""

from fastapi import APIRouter

from lumen_ai.api import diarize as _diarize

router = APIRouter()


@router.get("/health")
def health() -> dict[str, str]:
    """Liveness probe used by the Rust host to confirm the sidecar is ready."""
    return {"status": "ok"}


router.include_router(_diarize.router)
