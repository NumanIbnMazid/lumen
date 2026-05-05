"""API router — aggregates all endpoint modules."""

from fastapi import APIRouter

from lumen_ai.api import diarize as _diarize
from lumen_ai.api import summarize as _summarize
from lumen_ai.api import transcribe as _transcribe

router = APIRouter()


@router.get("/health")
def health() -> dict[str, str]:
    """Liveness probe used by the Rust host to confirm the sidecar is ready."""
    return {"status": "ok"}


router.include_router(_transcribe.router)
router.include_router(_diarize.router)
router.include_router(_summarize.router)
