"""POST /summarize — generate structured meeting summary via an LLM provider."""

from __future__ import annotations

import logging
from typing import Optional

from fastapi import APIRouter, HTTPException
from pydantic import BaseModel

logger = logging.getLogger(__name__)

router = APIRouter()

VALID_TEMPLATES = {"meeting", "interview", "lecture", "standup", "brainstorm", "1on1"}


class TranscriptLine(BaseModel):
    speaker_label: str
    text: str
    start_s: float
    end_s: float


class SummarizeRequest(BaseModel):
    transcript: list[TranscriptLine]
    template: str  # one of VALID_TEMPLATES
    provider: str  # "claude" | "ollama"
    api_key: Optional[str] = None  # required when provider == "claude"
    ollama_model: str = "llama3.2"
    ollama_host: str = "http://localhost:11434"


class SectionOut(BaseModel):
    title: str
    content: str


class TimestampOut(BaseModel):
    label: str
    time_s: float


class SummarizeResponse(BaseModel):
    title: str
    sections: list[SectionOut]
    action_items: list[str]
    key_timestamps: list[TimestampOut]


def _build_transcript_text(lines: list[TranscriptLine]) -> str:
    parts: list[str] = []
    for line in lines:
        m, s = divmod(int(line.start_s), 60)
        parts.append(f"[{m:02d}:{s:02d}] {line.speaker_label}: {line.text}")
    return "\n".join(parts)


def _parse_response(raw: dict[str, object]) -> SummarizeResponse:
    sections = [SectionOut(**s) for s in raw.get("sections", [])]  # type: ignore[arg-type]
    timestamps = [
        TimestampOut(**t) for t in raw.get("key_timestamps", [])  # type: ignore[arg-type]
    ]
    return SummarizeResponse(
        title=str(raw.get("title", "Untitled")),
        sections=sections,
        action_items=[str(a) for a in raw.get("action_items", [])],
        key_timestamps=timestamps,
    )


@router.post("/summarize", response_model=SummarizeResponse)
def summarize(req: SummarizeRequest) -> SummarizeResponse:
    if req.template not in VALID_TEMPLATES:
        raise HTTPException(status_code=422, detail=f"unknown template: {req.template!r}")

    transcript_text = _build_transcript_text(req.transcript)

    if req.provider == "claude":
        if not req.api_key:
            raise HTTPException(status_code=422, detail="api_key is required for the claude provider")
        from lumen_ai.providers import claude

        raw = claude.generate_summary(
            transcript_text=transcript_text,
            template=req.template,
            api_key=req.api_key,
        )
    elif req.provider == "ollama":
        from lumen_ai.providers import ollama

        raw = ollama.generate_summary(
            transcript_text=transcript_text,
            template=req.template,
            model=req.ollama_model,
            host=req.ollama_host,
        )
    else:
        raise HTTPException(status_code=422, detail=f"unknown provider: {req.provider!r}")

    return _parse_response(raw)
