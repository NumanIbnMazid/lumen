"""API router — aggregates all endpoint modules.

/transcribe is intentionally absent: live ASR now runs in-process via
whisper-rs (brief 0007). api/transcribe.py is kept as a back-out reference
but is not mounted. The sidecar owns diarize + summarize only.
"""

from fastapi import APIRouter

from lumen_ai.api import diarize as _diarize
from lumen_ai.api import summarize as _summarize

router = APIRouter()


@router.get("/health")
def health() -> dict[str, str]:
    """Liveness probe used by the Rust host to confirm the sidecar is ready."""
    return {"status": "ok"}


router.include_router(_diarize.router)
router.include_router(_summarize.router)
