"""POST /summarize — structured meeting summaries via Claude, OpenAI, Groq, OpenRouter, Gemini, Mistral, or Ollama."""

from __future__ import annotations

import logging
from collections.abc import Callable
from typing import Any, Optional

from fastapi import APIRouter, HTTPException
from pydantic import BaseModel, Field

logger = logging.getLogger(__name__)

router = APIRouter()

_PROVIDER_LABEL = {
    "gemini": "Gemini",
    "openai": "OpenAI (ChatGPT)",
    "groq": "Groq",
    "openrouter": "OpenRouter",
    "claude": "Claude",
    "mistral": "Mistral",
    "ollama": "Ollama (local)",
}

VALID_TEMPLATES = frozenset(
    {
        "meeting",
        "interview",
        "lecture",
        "standup",
        "brainstorm",
        "1on1",
        "client",
        "product",
        "sales",
        "engineering",
        "weekly_sync",
        "custom",
    }
)


def _run_with_optional_llm_sdk(run: Callable[[], dict[str, object]]) -> dict[str, object]:
    """Turn missing provider wheels (lazy imports) into 503 instead of opaque 500."""
    try:
        return run()
    except ImportError as e:
        detail = str(e).strip()
        if not detail:
            detail = (
                "Missing a Python package for this LLM provider. "
                "Install sidecar deps: cd apps/sidecar && pip install -e ."
            )
        raise HTTPException(status_code=503, detail=detail) from e


def _invoke_llm_raw(run: Callable[[], dict[str, object]]) -> dict[str, object]:
    """Run provider call; ImportError and API errors propagate (for fallback logic)."""
    return run()


def _should_fallback_to_ollama(exc: BaseException) -> bool:
    """True for quota / rate limits where local Ollama is a reasonable backup."""
    blob = (str(exc) + repr(exc)).lower()
    class_name = type(exc).__name__
    if any(
        x in class_name
        for x in (
            "ResourceExhausted",
            "TooManyRequests",
            "RateLimit",
            "ResourceExhaustedError",
        )
    ):
        return True
    needles = (
        "quota exceeded",
        "resource exhausted",
        "rate limit",
        "ratelimit",
        "too many requests",
        "429",
        "free_tier",
        "limit: 0",
        "generativelanguage.googleapis.com",
        "retry in",
        "usage limit",
        "billing",
    )
    return any(n in blob for n in needles)


def _quota_fallback_notice(requested: str) -> str:
    name = _PROVIDER_LABEL.get(requested, requested.title())
    return (
        f"{name} hit a usage or rate limit (or is temporarily unavailable). "
        "This summary was generated with **Ollama** on your machine instead. "
        "You can switch the default provider in Settings, or wait and retry the cloud model later."
    )


def _import_fallback_notice(requested: str, err: BaseException) -> str:
    name = _PROVIDER_LABEL.get(requested, requested.title())
    hint = str(err).strip()
    if len(hint) > 220:
        hint = hint[:217] + "…"
    return (
        f"{name} could not be started ({hint}). "
        "This summary was generated with **Ollama** instead. "
        "Install missing packages in apps/sidecar if you want the cloud provider."
    )


def _friendly_cloud_error(provider: str, exc: BaseException) -> str:
    name = _PROVIDER_LABEL.get(provider, provider.title())
    msg = str(exc).strip()
    if not msg:
        msg = type(exc).__name__
    if len(msg) > 600:
        msg = msg[:597] + "…"
    return (
        f"{name} could not complete this summary. "
        f"If this keeps happening, check your API key, billing, and network. "
        f"Details: {msg}"
    )


def _both_failed_message(
    requested: str, cloud_exc: BaseException, ollama_exc: BaseException
) -> str:
    rname = _PROVIDER_LABEL.get(requested, requested)
    c = str(cloud_exc).strip()[:280]
    o = str(ollama_exc).strip()[:280]
    return (
        f"{rname} failed ({c}). "
        f"We tried local Ollama next, but that also failed ({o}). "
        "Start Ollama (`ollama serve`), pull a model, and confirm Settings → Ollama host / model, then retry."
    )


def _combo_missing_deps(cloud_msg: str, ollama_msg: str) -> str:
    return (
        "Neither your selected cloud provider nor Ollama could run. "
        f"Cloud: {cloud_msg[:200]} Ollama packages: {ollama_msg[:200]} "
        "Install sidecar dependencies: cd apps/sidecar && pip install -e ."
    )


class TranscriptLine(BaseModel):
    speaker_label: str
    text: str
    start_s: float
    end_s: float


class SummarizeRequest(BaseModel):
    transcript: list[TranscriptLine]
    template: str
    provider: str  # claude | openai | groq | openrouter | gemini | mistral | ollama
    api_key: Optional[str] = None
    ollama_model: str = "llama3.2"
    ollama_host: str = "http://127.0.0.1:11434"
    openrouter_model: str = "openrouter/free"
    output_language: str = Field(default="en", description="ISO-639-1 code for summary prose")
    detail_level: str = Field(default="standard")  # concise | standard | detailed
    extra_instructions: str = ""
    template_extra_guidance: Optional[str] = None


class SectionOut(BaseModel):
    title: str
    content: str
    speakers: list[str] = Field(default_factory=list)
    start_time_s: Optional[float] = None
    end_time_s: Optional[float] = None
    transcript_evidence: Optional[str] = None


class TimestampOut(BaseModel):
    label: str
    time_s: float


class SummarizeResponse(BaseModel):
    title: str
    session_list_title: Optional[str] = Field(
        default=None,
        description="Short label for the session list in the app (optional; app may fall back to title).",
    )
    sections: list[SectionOut]
    action_items: list[str]
    key_timestamps: list[TimestampOut]
    provider_used: str = Field(description="Actual LLM backend that produced this summary")
    fallback_notice: Optional[str] = Field(
        default=None,
        description="Shown when cloud failed and we used Ollama (or similar fallback).",
    )


def _format_timestamped_line(line: TranscriptLine) -> str:
    m, s = divmod(int(line.start_s), 60)
    return f"[{m:02d}:{s:02d}] {line.speaker_label}: {line.text}"


_COMPACT_OMISSION = (
    "[… middle of transcript omitted to speed up summarization; "
    "use the opening chunk for context/setup and the closing chunk "
    "for conclusions, decisions, and action items …]"
)


def _transcript_char_budget_for_detail(detail_level: str) -> int:
    """Approximate transcript bytes sent to the LLM — larger inputs greatly increase latency."""
    lvl = (detail_level or "standard").strip().lower()
    if lvl == "concise":
        return 72_448
    if lvl == "detailed":
        return 169_984
    return 117_760


def _join_line_parts(parts: list[str]) -> str:
    if not parts:
        return ""
    return "\n".join(parts)


def _join_part_length(parts: list[str]) -> int:
    """Character count if parts were joined with newlines."""
    if not parts:
        return 0
    return sum(len(p) for p in parts) + len(parts) - 1


def _maybe_compact_transcript_for_llm(
    lines: list[TranscriptLine], *, detail_level: str
) -> tuple[str, bool]:
    """Keep head + tail within a character budget when transcripts are extremely long."""
    max_chars = _transcript_char_budget_for_detail(detail_level)
    # Floor so pathological callers still get a reasonable excerpt.
    max_chars = max(max_chars, 12_288)

    formatted = [_format_timestamped_line(ln) for ln in lines]
    full_len = _join_part_length(formatted)
    joined = _join_line_parts(formatted)
    if full_len <= max_chars:
        return joined, False

    omit = _COMPACT_OMISSION
    avail = max_chars - len(omit) - 1
    if avail < 6144:
        chunk = max(1024, max_chars - len(omit) - 1)
        half = chunk // 2
        return f"{joined[:half]}\n{omit}\n{joined[len(joined) - (chunk - half) :]}", True

    head_budget = avail // 3
    tail_budget = avail - head_budget

    head: list[str] = []
    hc = 0
    for row in formatted:
        add = len(row) + (1 if head else 0)
        if hc + add > head_budget:
            break
        head.append(row)
        hc += add

    tail: list[str] = []
    tc = 0
    for idx in range(len(formatted) - 1, -1, -1):
        row = formatted[idx]
        add = len(row) + (1 if tail else 0)
        if tc + add > tail_budget:
            break
        tail.insert(0, row)
        tc += add

    n = len(formatted)
    tail_lo = n - len(tail)
    head_n = len(head)
    if not tail or not head or head_n >= tail_lo:
        chunk = avail
        half = max(512, chunk // 2)
        return f"{joined[:half]}\n{omit}\n{joined[len(joined) - (chunk - half) :]}", True

    return _join_line_parts(head + [omit] + tail), True


def _markdown_field_from_llm(val: Any) -> str:
    """Normalize section body fields — models sometimes return arrays of strings/blocks."""
    if val is None:
        return ""
    if isinstance(val, str):
        return val
    if isinstance(val, list):
        chunks = [_markdown_field_from_llm(x) for x in val]
        return "\n\n".join(c for c in chunks if c.strip())
    if isinstance(val, dict):
        for key in ("content", "text", "body"):
            if key in val:
                return _markdown_field_from_llm(val[key])
        return ""
    return str(val)


def _coerce_sections(raw_sections: Any) -> list[SectionOut]:
    if not isinstance(raw_sections, list):
        return []
    out: list[SectionOut] = []
    for s in raw_sections:
        if not isinstance(s, dict):
            continue
        title = str(s.get("title", "Section")).strip() or "Section"
        content = _markdown_field_from_llm(s.get("content"))
        sp = s.get("speakers")
        if isinstance(sp, list):
            speakers = [str(x) for x in sp if isinstance(x, (str, int, float))]
        elif isinstance(sp, str) and sp.strip():
            speakers = [sp.strip()]
        else:
            speakers = []
        lone = s.get("speaker")
        if lone is not None and not speakers:
            lone_s = str(lone).strip()
            speakers = [lone_s] if lone_s else []
        st = s.get("start_time_s") if s.get("start_time_s") is not None else s.get("startTimeS")
        en = s.get("end_time_s") if s.get("end_time_s") is not None else s.get("endTimeS")
        ev_raw = s.get("transcript_evidence")
        if ev_raw is None:
            ev_raw = s.get("transcriptEvidence")
        ev_joined = _markdown_field_from_llm(ev_raw).strip()
        ev = ev_joined if ev_joined else None

        def _fnum(v: object) -> float | None:
            if isinstance(v, (int, float)):
                return float(v)
            if isinstance(v, str) and v.strip():
                try:
                    return float(v.strip())
                except ValueError:
                    return None
            return None

        out.append(
            SectionOut(
                title=title,
                content=content,
                speakers=speakers,
                start_time_s=_fnum(st) if st is not None else None,
                end_time_s=_fnum(en) if en is not None else None,
                transcript_evidence=ev,
            )
        )
    return out


def _parse_response(
    raw: dict[str, object],
    *,
    provider_used: str,
    fallback_notice: Optional[str],
) -> SummarizeResponse:
    sections_raw = raw.get("sections", [])
    if not isinstance(sections_raw, list):
        sections_raw = []
    sections = _coerce_sections(sections_raw)
    timestamps: list[TimestampOut] = []
    ts_raw = raw.get("key_timestamps")
    if not isinstance(ts_raw, list):
        ts_raw = raw.get("keyTimestamps")
    if not isinstance(ts_raw, list):
        ts_raw = []

    def _mtime(v: object) -> float | None:
        if isinstance(v, (int, float)):
            return float(v)
        if isinstance(v, str) and v.strip():
            try:
                return float(v.strip())
            except ValueError:
                return None
        return None

    for t in ts_raw:
        if not isinstance(t, dict):
            continue
        lbl = t.get("label")
        ts_val = _mtime(t.get("time_s"))
        if ts_val is None:
            ts_val = _mtime(t.get("timeS"))
        if lbl is None or ts_val is None:
            continue
        try:
            timestamps.append(TimestampOut(label=str(lbl), time_s=ts_val))
        except (TypeError, ValueError):
            continue
    if not timestamps:
        for sec in sections:
            if sec.start_time_s is not None:
                timestamps.append(
                    TimestampOut(label=sec.title[:48], time_s=float(sec.start_time_s))
                )
    actions = raw.get("action_items")
    if not isinstance(actions, list) or len(actions) == 0:
        alt_ai = raw.get("actionItems")
        actions = alt_ai if isinstance(alt_ai, list) else []
    action_items = [str(a).strip() for a in actions if str(a).strip()]

    session_raw = raw.get("session_list_title")
    if session_raw is None:
        session_raw = raw.get("sessionListTitle")
    if session_raw is None:
        session_raw = raw.get("session_title")
    session_list_title: Optional[str] = None
    if isinstance(session_raw, str):
        st = session_raw.strip()
        if st:
            session_list_title = st[:160]

    title = str(raw.get("title", "Meeting recap")).strip() or "Meeting recap"
    if session_list_title and title.lower() == "meeting recap":
        title = session_list_title[:120]

    return SummarizeResponse(
        title=title,
        session_list_title=session_list_title,
        sections=sections if sections else [SectionOut(title="Summary", content="(empty)")],
        action_items=action_items,
        key_timestamps=timestamps,
        provider_used=provider_used,
        fallback_notice=fallback_notice,
    )


def _is_effectively_empty_response(resp: SummarizeResponse) -> bool:
    title = (resp.title or "").strip()
    title_is_default = (not title) or (title.lower() == "meeting recap")
    has_actions = any((a or "").strip() for a in resp.action_items)
    has_timestamps = any((t.label or "").strip() for t in resp.key_timestamps)
    has_meaningful_section = False
    for sec in resp.sections:
        st = (sec.title or "").strip().lower()
        sc = (sec.content or "").strip().lower()
        if not sc:
            continue
        if st == "summary" and sc == "(empty)":
            continue
        has_meaningful_section = True
        break
    return (not has_meaningful_section) and (not has_actions) and (not has_timestamps) and title_is_default


def _empty_retry_extra(extra: str) -> str:
    from lumen_ai.prompts.summary import retry_empty_extra_block

    strict = retry_empty_extra_block()
    if extra.strip():
        return f"{extra.strip()}\n\n{strict}"
    return strict


def _cloud_generate(req: SummarizeRequest, transcript_text: str, langs: str, detail: str, extra: str) -> dict[str, object]:
    if req.provider == "claude":
        if not req.api_key:
            raise HTTPException(status_code=422, detail="api_key is required for the claude provider")
        from lumen_ai.providers import claude as claude_prov

        return claude_prov.generate_summary(
            transcript_text=transcript_text,
            template=req.template,
            api_key=req.api_key,
            output_language=langs,
            detail_level=detail,
            extra_instructions=extra,
            template_extra_guidance=req.template_extra_guidance,
        )
    if req.provider == "openai":
        if not req.api_key:
            raise HTTPException(status_code=422, detail="api_key is required for the openai provider")
        from lumen_ai.providers import openai_provider

        return openai_provider.generate_summary(
            transcript_text=transcript_text,
            template=req.template,
            api_key=req.api_key,
            output_language=langs,
            detail_level=detail,
            extra_instructions=extra,
            template_extra_guidance=req.template_extra_guidance,
        )
    if req.provider == "groq":
        if not req.api_key:
            raise HTTPException(status_code=422, detail="api_key is required for the groq provider")
        from lumen_ai.providers import groq_provider

        return groq_provider.generate_summary(
            transcript_text=transcript_text,
            template=req.template,
            api_key=req.api_key,
            output_language=langs,
            detail_level=detail,
            extra_instructions=extra,
            template_extra_guidance=req.template_extra_guidance,
        )
    if req.provider == "openrouter":
        if not req.api_key:
            raise HTTPException(status_code=422, detail="api_key is required for the openrouter provider")
        from lumen_ai.providers import openrouter_provider

        return openrouter_provider.generate_summary(
            transcript_text=transcript_text,
            template=req.template,
            api_key=req.api_key,
            model=req.openrouter_model,
            output_language=langs,
            detail_level=detail,
            extra_instructions=extra,
            template_extra_guidance=req.template_extra_guidance,
        )
    if req.provider == "gemini":
        if not req.api_key:
            raise HTTPException(status_code=422, detail="api_key is required for the gemini provider")
        from lumen_ai.providers import gemini_provider

        return gemini_provider.generate_summary(
            transcript_text=transcript_text,
            template=req.template,
            api_key=req.api_key,
            output_language=langs,
            detail_level=detail,
            extra_instructions=extra,
            template_extra_guidance=req.template_extra_guidance,
        )
    if req.provider == "mistral":
        if not req.api_key:
            raise HTTPException(status_code=422, detail="api_key is required for the mistral provider")
        from lumen_ai.providers import mistral_provider

        return mistral_provider.generate_summary(
            transcript_text=transcript_text,
            template=req.template,
            api_key=req.api_key,
            output_language=langs,
            detail_level=detail,
            extra_instructions=extra,
            template_extra_guidance=req.template_extra_guidance,
        )
    raise HTTPException(status_code=422, detail=f"unknown cloud provider: {req.provider!r}")


def _ollama_generate(req: SummarizeRequest, transcript_text: str, langs: str, detail: str, extra: str) -> dict[str, object]:
    from lumen_ai.providers import ollama as ollama_prov

    return ollama_prov.generate_summary(
        transcript_text=transcript_text,
        template=req.template,
        model=req.ollama_model,
        host=req.ollama_host,
        output_language=langs,
        detail_level=detail,
        extra_instructions=extra,
        template_extra_guidance=req.template_extra_guidance,
    )


@router.post("/summarize", response_model=SummarizeResponse)
def summarize(req: SummarizeRequest) -> SummarizeResponse:
    if req.template not in VALID_TEMPLATES:
        raise HTTPException(status_code=422, detail=f"unknown template: {req.template!r}")

    if req.template == "custom" and not (req.template_extra_guidance or "").strip():
        raise HTTPException(
            status_code=422,
            detail="template_extra_guidance is required when template is 'custom'",
        )

    if req.provider not in ("claude", "openai", "groq", "openrouter", "gemini", "mistral", "ollama"):
        raise HTTPException(status_code=422, detail=f"unknown provider: {req.provider!r}")

    transcript_text, transcript_truncated = _maybe_compact_transcript_for_llm(
        req.transcript, detail_level=req.detail_level
    )
    langs = req.output_language
    detail = req.detail_level
    extra = req.extra_instructions
    if transcript_truncated:
        logger.info(
            "[summarize] transcript compacted segments=%s out_chars≈%s detail=%s",
            len(req.transcript),
            len(transcript_text),
            detail,
        )

    used = req.provider
    fallback_notice: Optional[str] = None
    raw: dict[str, object]

    if req.provider == "ollama":
        raw = _run_with_optional_llm_sdk(
            lambda: _ollama_generate(req, transcript_text, langs, detail, extra)
        )
        parsed = _parse_response(raw, provider_used="ollama", fallback_notice=None)
        if not _is_effectively_empty_response(parsed):
            logger.debug("[summarize] provider=ollama template=%s", req.template)
            return parsed
        logger.warning("[summarize] ollama returned empty payload — retrying once with strict guidance")
        raw_retry = _run_with_optional_llm_sdk(
            lambda: _ollama_generate(
                req,
                transcript_text,
                langs,
                detail,
                _empty_retry_extra(extra),
            )
        )
        parsed_retry = _parse_response(raw_retry, provider_used="ollama", fallback_notice=None)
        if _is_effectively_empty_response(parsed_retry):
            raise HTTPException(
                status_code=502,
                detail=(
                    "Ollama returned an empty summary payload twice. "
                    "Try a stronger local model, or switch provider in Settings → Intelligence."
                ),
            )
        return parsed_retry

    try:
        raw = _invoke_llm_raw(lambda: _cloud_generate(req, transcript_text, langs, detail, extra))
    except ImportError as imp_err:
        logger.warning("[summarize] %s SDK missing — trying Ollama: %s", req.provider, imp_err)
        try:
            raw = _invoke_llm_raw(lambda: _ollama_generate(req, transcript_text, langs, detail, extra))
            used = "ollama"
            fallback_notice = _import_fallback_notice(req.provider, imp_err)
        except ImportError as o_err:
            raise HTTPException(
                status_code=503,
                detail=_combo_missing_deps(str(imp_err), str(o_err)),
            ) from o_err
    except HTTPException:
        raise
    except Exception as api_err:
        if _should_fallback_to_ollama(api_err):
            logger.warning("[summarize] %s transient failure — falling back to Ollama: %s", req.provider, api_err)
            try:
                raw = _invoke_llm_raw(lambda: _ollama_generate(req, transcript_text, langs, detail, extra))
                used = "ollama"
                fallback_notice = _quota_fallback_notice(req.provider)
            except ImportError as o_err:
                raise HTTPException(
                    status_code=503,
                    detail=_friendly_cloud_error(req.provider, api_err)
                    + " "
                    + f"Ollama could not start: {str(o_err)[:200]}",
                ) from o_err
            except Exception as ollama_err:
                raise HTTPException(
                    status_code=502,
                    detail=_both_failed_message(req.provider, api_err, ollama_err),
                ) from ollama_err
        else:
            raise HTTPException(
                status_code=502,
                detail=_friendly_cloud_error(req.provider, api_err),
            ) from api_err

    parsed = _parse_response(raw, provider_used=used, fallback_notice=fallback_notice)
    if not _is_effectively_empty_response(parsed):
        logger.debug("[summarize] provider_used=%s requested=%s template=%s", used, req.provider, req.template)
        return parsed

    logger.warning("[summarize] provider %s returned empty payload", used)
    # One recovery attempt: run local Ollama with stronger constraints.
    try:
        raw_retry = _invoke_llm_raw(
            lambda: _ollama_generate(req, transcript_text, langs, detail, _empty_retry_extra(extra))
        )
        parsed_retry = _parse_response(
            raw_retry,
            provider_used="ollama",
            fallback_notice=(
                fallback_notice
                or f"{_PROVIDER_LABEL.get(used, used.title())} returned an empty recap payload. "
                "Recovered with local Ollama."
            ),
        )
        if not _is_effectively_empty_response(parsed_retry):
            return parsed_retry
    except Exception as ollama_retry_err:
        logger.warning("[summarize] empty-payload recovery via Ollama failed: %s", ollama_retry_err)

    raise HTTPException(
        status_code=502,
        detail=(
            f"{_PROVIDER_LABEL.get(used, used.title())} returned an empty summary payload. "
            "Try another provider/model or check API/billing."
        ),
    )
