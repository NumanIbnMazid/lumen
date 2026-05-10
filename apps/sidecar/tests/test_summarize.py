"""Unit tests for POST /summarize — mocks provider calls, no LLM needed."""

from __future__ import annotations

from unittest.mock import patch

import httpx
import pytest
from httpx import AsyncClient

from lumen_ai.main import app

_FAKE_RESPONSE = {
    "title": "Weekly Sync",
    "sections": [{"title": "Key Points", "content": "We discussed the roadmap."}],
    "action_items": ["Follow up with design team"],
    "key_timestamps": [{"label": "Intro", "time_s": 0.0}],
}

_TRANSCRIPT = [
    {"speaker_label": "SPEAKER_00", "text": "Hello everyone.", "start_s": 0.0, "end_s": 2.0},
    {"speaker_label": "SPEAKER_01", "text": "Let's start.", "start_s": 2.5, "end_s": 4.0},
]


@pytest.mark.asyncio
async def test_summarize_claude() -> None:
    with patch("lumen_ai.providers.claude.generate_summary", return_value=_FAKE_RESPONSE):
        async with AsyncClient(
            transport=httpx.ASGITransport(app=app), base_url="http://test"
        ) as client:
            resp = await client.post(
                "/summarize",
                json={
                    "transcript": _TRANSCRIPT,
                    "template": "meeting",
                    "provider": "claude",
                    "api_key": "sk-test",
                },
            )
    assert resp.status_code == 200
    data = resp.json()
    assert data["title"] == "Weekly Sync"
    assert data.get("session_list_title") is None
    assert len(data["sections"]) == 1
    assert data["action_items"] == ["Follow up with design team"]
    assert data["key_timestamps"][0]["label"] == "Intro"
    assert data["provider_used"] == "claude"
    assert data.get("fallback_notice") is None


@pytest.mark.asyncio
async def test_summarize_ollama_rejected() -> None:
    """Ollama is not a /summarize provider; live local LLM is not wired through this path."""
    async with AsyncClient(
        transport=httpx.ASGITransport(app=app), base_url="http://test"
    ) as client:
        resp = await client.post(
            "/summarize",
            json={
                "transcript": _TRANSCRIPT,
                "template": "standup",
                "provider": "ollama",
                "ollama_model": "llama3.2",
            },
        )
    assert resp.status_code == 422
    assert "unknown provider" in (resp.json().get("detail") or "").lower()


@pytest.mark.asyncio
async def test_summarize_claude_missing_api_key() -> None:
    async with AsyncClient(
        transport=httpx.ASGITransport(app=app), base_url="http://test"
    ) as client:
        resp = await client.post(
            "/summarize",
            json={
                "transcript": _TRANSCRIPT,
                "template": "meeting",
                "provider": "claude",
                # no api_key
            },
        )
    assert resp.status_code in (422, 500)


@pytest.mark.asyncio
async def test_summarize_unknown_provider() -> None:
    async with AsyncClient(
        transport=httpx.ASGITransport(app=app), base_url="http://test"
    ) as client:
        resp = await client.post(
            "/summarize",
            json={
                "transcript": _TRANSCRIPT,
                "template": "meeting",
                "provider": "gpt5",
            },
        )
    assert resp.status_code in (422, 500)


@pytest.mark.asyncio
async def test_summarize_session_list_title_in_provider_json() -> None:
    fake = {**_FAKE_RESPONSE, "session_list_title": "Sprint Planning — Auth"}
    with patch("lumen_ai.providers.openai_provider.generate_summary", return_value=fake):
        async with AsyncClient(
            transport=httpx.ASGITransport(app=app), base_url="http://test"
        ) as client:
            resp = await client.post(
                "/summarize",
                json={
                    "transcript": _TRANSCRIPT,
                    "template": "meeting",
                    "provider": "openai",
                    "api_key": "sk-test",
                },
            )
    assert resp.status_code == 200
    body = resp.json()
    assert body["title"] == "Weekly Sync"
    assert body.get("session_list_title") == "Sprint Planning — Auth"


@pytest.mark.asyncio
async def test_summarize_gemini_error_returns_502() -> None:
    def gemini_quota_error(**_: object) -> None:
        raise RuntimeError(
            "Quota exceeded for "
            "generativelanguage.googleapis.com/generate_content_free_tier_requests"
        )

    with patch(
        "lumen_ai.providers.gemini_provider.generate_summary", side_effect=gemini_quota_error
    ):
        async with AsyncClient(
            transport=httpx.ASGITransport(app=app), base_url="http://test"
        ) as client:
            resp = await client.post(
                "/summarize",
                json={
                    "transcript": _TRANSCRIPT,
                    "template": "meeting",
                    "provider": "gemini",
                    "api_key": "AI-test-key",
                },
            )
    assert resp.status_code == 502
    body = resp.json()
    assert "detail" in body
    assert "gemini" in (body.get("detail") or "").lower()


@pytest.mark.asyncio
async def test_summarize_mistral() -> None:
    with patch("lumen_ai.providers.mistral_provider.generate_summary", return_value=_FAKE_RESPONSE):
        async with AsyncClient(
            transport=httpx.ASGITransport(app=app), base_url="http://test"
        ) as client:
            resp = await client.post(
                "/summarize",
                json={
                    "transcript": _TRANSCRIPT,
                    "template": "engineering",
                    "provider": "mistral",
                    "api_key": "mistral-key",
                },
            )
    assert resp.status_code == 200
    data = resp.json()
    assert data["provider_used"] == "mistral"
    assert data["title"] == "Weekly Sync"


@pytest.mark.asyncio
async def test_summarize_groq() -> None:
    with patch("lumen_ai.providers.groq_provider.generate_summary", return_value=_FAKE_RESPONSE):
        async with AsyncClient(
            transport=httpx.ASGITransport(app=app), base_url="http://test"
        ) as client:
            resp = await client.post(
                "/summarize",
                json={
                    "transcript": _TRANSCRIPT,
                    "template": "meeting",
                    "provider": "groq",
                    "api_key": "gsk-test",
                },
            )
    assert resp.status_code == 200
    data = resp.json()
    assert data["provider_used"] == "groq"
    assert data["title"] == "Weekly Sync"


@pytest.mark.asyncio
async def test_summarize_openrouter() -> None:
    with patch(
        "lumen_ai.providers.openrouter_provider.generate_summary", return_value=_FAKE_RESPONSE
    ):
        async with AsyncClient(
            transport=httpx.ASGITransport(app=app), base_url="http://test"
        ) as client:
            resp = await client.post(
                "/summarize",
                json={
                    "transcript": _TRANSCRIPT,
                    "template": "meeting",
                    "provider": "openrouter",
                    "api_key": "sk-or-v1-test",
                    "openrouter_model": "openrouter/free",
                },
            )
    assert resp.status_code == 200
    data = resp.json()
    assert data["provider_used"] == "openrouter"
    assert data["title"] == "Weekly Sync"


@pytest.mark.asyncio
async def test_summarize_invalid_template() -> None:
    async with AsyncClient(
        transport=httpx.ASGITransport(app=app), base_url="http://test"
    ) as client:
        resp = await client.post(
            "/summarize",
            json={
                "transcript": _TRANSCRIPT,
                "template": "podcast",
                "provider": "claude",
                "api_key": "sk-test",
            },
        )
    assert resp.status_code in (422, 500)


@pytest.mark.asyncio
async def test_summarize_custom_without_guidance_422() -> None:
    async with AsyncClient(
        transport=httpx.ASGITransport(app=app), base_url="http://test"
    ) as client:
        resp = await client.post(
            "/summarize",
            json={
                "transcript": _TRANSCRIPT,
                "template": "custom",
                "provider": "claude",
                "api_key": "sk-test",
            },
        )
    assert resp.status_code == 422


@pytest.mark.asyncio
async def test_summarize_custom_passes_guidance_to_claude() -> None:
    captured: dict[str, object] = {}

    def fake_gen(**kwargs: object) -> dict:
        captured.clear()
        captured.update(kwargs)
        return dict(_FAKE_RESPONSE)

    with patch("lumen_ai.providers.claude.generate_summary", side_effect=fake_gen):
        async with AsyncClient(
            transport=httpx.ASGITransport(app=app), base_url="http://test"
        ) as client:
            resp = await client.post(
                "/summarize",
                json={
                    "transcript": _TRANSCRIPT,
                    "template": "custom",
                    "template_extra_guidance": "Use three headings only.",
                    "provider": "claude",
                    "api_key": "sk-test",
                },
            )
    assert resp.status_code == 200
    assert captured.get("template") == "custom"
    assert captured.get("template_extra_guidance") == "Use three headings only."


@pytest.mark.asyncio
async def test_summarize_passes_detail_level_to_provider() -> None:
    captured: dict[str, object] = {}

    def fake_gen(**kwargs: object) -> dict:
        captured.clear()
        captured.update(kwargs)
        return dict(_FAKE_RESPONSE)

    with patch("lumen_ai.providers.openai_provider.generate_summary", side_effect=fake_gen):
        async with AsyncClient(
            transport=httpx.ASGITransport(app=app), base_url="http://test"
        ) as client:
            resp = await client.post(
                "/summarize",
                json={
                    "transcript": _TRANSCRIPT,
                    "template": "meeting",
                    "provider": "openai",
                    "api_key": "sk-test",
                    "detail_level": "detailed",
                },
            )
    assert resp.status_code == 200
    assert captured.get("detail_level") == "detailed"


def test_summary_completion_max_tokens_by_detail_orders() -> None:
    from lumen_ai.prompts.summary import summary_completion_max_tokens

    assert summary_completion_max_tokens("concise") < summary_completion_max_tokens("standard")
    assert summary_completion_max_tokens("standard") < summary_completion_max_tokens("detailed")


def test_maybe_compact_short_transcript_unchanged() -> None:
    from lumen_ai.api import summarize as summarize_api

    lines = [
        summarize_api.TranscriptLine(speaker_label="A", text="Hello.", start_s=0.0, end_s=2.0),
        summarize_api.TranscriptLine(speaker_label="B", text="World.", start_s=2.5, end_s=4.0),
    ]
    out, truncated = summarize_api._maybe_compact_transcript_for_llm(lines, detail_level="standard")
    assert truncated is False
    assert "Hello." in out and "World." in out


def test_maybe_compact_truncates_massive_transcript() -> None:
    from lumen_ai.api import summarize as summarize_api

    filler = "segment " * 300
    lines = [
        summarize_api.TranscriptLine(
            speaker_label="SPK",
            text=filler,
            start_s=float(i * 120),
            end_s=float(i * 120) + 30,
        )
        for i in range(160)
    ]
    joined_full = "\n".join(summarize_api._format_timestamped_line(ln) for ln in lines)
    compacted, truncated = summarize_api._maybe_compact_transcript_for_llm(
        lines, detail_level="concise"
    )
    assert truncated is True
    assert len(compacted) <= summarize_api._transcript_char_budget_for_detail("concise") + 32
    assert len(compacted) < len(joined_full)
    assert "middle of transcript omitted" in compacted
