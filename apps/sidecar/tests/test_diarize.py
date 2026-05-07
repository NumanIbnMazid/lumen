"""Unit tests for POST /diarize — mocks pyannote so no model download needed."""

from __future__ import annotations

import os
import tempfile
from unittest.mock import MagicMock, patch

import httpx
import pytest
from httpx import AsyncClient

from lumen_ai.main import app


def _make_mock_pipeline(segments: list[tuple[float, float, str]]) -> MagicMock:
    """Return a mock pyannote pipeline producing the given (start, end, label) triples."""

    class _FakeTurn:
        def __init__(self, start: float, end: float) -> None:
            self.start = start
            self.end = end

    diarization = MagicMock()
    diarization.itertracks.return_value = [
        (_FakeTurn(s, e), None, label) for s, e, label in segments
    ]

    pipeline = MagicMock()
    pipeline.return_value = diarization
    return pipeline


@pytest.mark.asyncio
async def test_diarize_returns_segments() -> None:
    mock_pipeline = _make_mock_pipeline(
        [(0.0, 5.0, "SPEAKER_00"), (5.0, 10.0, "SPEAKER_01")]
    )
    with tempfile.NamedTemporaryFile(suffix=".wav", delete=False) as f:
        audio_path = f.name
    try:
        with patch("lumen_ai.api.diarize._get_pipeline", return_value=mock_pipeline):
            async with AsyncClient(
                transport=httpx.ASGITransport(app=app), base_url="http://test"
            ) as client:
                resp = await client.post(
                    "/diarize",
                    json={"audio_path": audio_path, "hf_token": "hf_test"},
                )
        assert resp.status_code == 200
        data = resp.json()
        assert len(data["segments"]) == 2
        assert isinstance(data["speaker_embeddings"], dict)
        assert data["segments"][0]["speaker_label"] == "SPEAKER_00"
        assert data["segments"][0]["start_s"] == pytest.approx(0.0)
        assert data["segments"][1]["speaker_label"] == "SPEAKER_01"
    finally:
        os.unlink(audio_path)


@pytest.mark.asyncio
async def test_diarize_missing_file_raises() -> None:
    async with AsyncClient(
        transport=httpx.ASGITransport(app=app), base_url="http://test"
    ) as client:
        resp = await client.post(
            "/diarize",
            json={"audio_path": "/nonexistent/path.wav", "hf_token": "hf_test"},
        )
    assert resp.status_code in (422, 500)


@pytest.mark.asyncio
async def test_diarize_num_speakers_forwarded() -> None:
    mock_pipeline = _make_mock_pipeline([(0.0, 3.0, "SPEAKER_00")])
    with tempfile.NamedTemporaryFile(suffix=".wav", delete=False) as f:
        audio_path = f.name
    try:
        with patch("lumen_ai.api.diarize._get_pipeline", return_value=mock_pipeline):
            async with AsyncClient(
                transport=httpx.ASGITransport(app=app), base_url="http://test"
            ) as client:
                await client.post(
                    "/diarize",
                    json={"audio_path": audio_path, "hf_token": "hf_test", "num_speakers": 2},
                )
        _call_kwargs = mock_pipeline.call_args[1]
        assert _call_kwargs.get("num_speakers") == 2
    finally:
        os.unlink(audio_path)
