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
        async with AsyncClient(transport=httpx.ASGITransport(app=app), base_url="http://test") as client:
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
    assert len(data["sections"]) == 1
    assert data["action_items"] == ["Follow up with design team"]
    assert data["key_timestamps"][0]["label"] == "Intro"


@pytest.mark.asyncio
async def test_summarize_ollama() -> None:
    with patch("lumen_ai.providers.ollama.generate_summary", return_value=_FAKE_RESPONSE):
        async with AsyncClient(transport=httpx.ASGITransport(app=app), base_url="http://test") as client:
            resp = await client.post(
                "/summarize",
                json={
                    "transcript": _TRANSCRIPT,
                    "template": "standup",
                    "provider": "ollama",
                    "ollama_model": "llama3.2",
                },
            )
    assert resp.status_code == 200
    assert resp.json()["title"] == "Weekly Sync"


@pytest.mark.asyncio
async def test_summarize_claude_missing_api_key() -> None:
    async with AsyncClient(transport=httpx.ASGITransport(app=app), base_url="http://test") as client:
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
    async with AsyncClient(transport=httpx.ASGITransport(app=app), base_url="http://test") as client:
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
async def test_summarize_invalid_template() -> None:
    async with AsyncClient(transport=httpx.ASGITransport(app=app), base_url="http://test") as client:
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
