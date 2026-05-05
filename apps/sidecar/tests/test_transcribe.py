"""Unit tests for POST /transcribe.

These tests mock faster-whisper so they run without downloading the model.
Integration tests that hit the real model are tagged `slow` and skipped in CI.
"""

import base64
from unittest.mock import MagicMock, patch

import httpx
import numpy as np
import pytest
from httpx import AsyncClient

from lumen_ai.main import app


def _silence_b64(duration_s: float = 1.0, sample_rate: int = 48_000) -> str:
    """Return base64-encoded silent i16 mono PCM."""
    samples = np.zeros(int(duration_s * sample_rate), dtype=np.int16)
    return base64.b64encode(samples.tobytes()).decode()


def _make_mock_model(text: str = "Hello world") -> MagicMock:
    seg = MagicMock()
    seg.text = text
    seg.start = 0.0
    seg.end = 1.0
    info = MagicMock()
    info.language = "en"
    model = MagicMock()
    model.transcribe.return_value = (iter([seg]), info)
    return model


@pytest.mark.asyncio
async def test_transcribe_returns_segment() -> None:
    mock_model = _make_mock_model("Hello world")
    with patch("lumen_ai.api.transcribe._get_model", return_value=mock_model):
        async with AsyncClient(transport=httpx.ASGITransport(app=app), base_url="http://test") as client:
            resp = await client.post(
                "/transcribe",
                json={"audio_b64": _silence_b64(), "sample_rate": 48_000, "language": "en"},
            )
    assert resp.status_code == 200
    data = resp.json()
    assert len(data["segments"]) == 1
    assert data["segments"][0]["text"] == "Hello world"
    assert data["segments"][0]["language"] == "en"


@pytest.mark.asyncio
async def test_transcribe_strips_empty_segments() -> None:
    seg = MagicMock()
    seg.text = "   "  # whitespace only
    seg.start = 0.0
    seg.end = 1.0
    info = MagicMock()
    info.language = "en"
    mock_model = MagicMock()
    mock_model.transcribe.return_value = (iter([seg]), info)
    with patch("lumen_ai.api.transcribe._get_model", return_value=mock_model):
        async with AsyncClient(transport=httpx.ASGITransport(app=app), base_url="http://test") as client:
            resp = await client.post(
                "/transcribe",
                json={"audio_b64": _silence_b64(), "sample_rate": 48_000},
            )
    assert resp.status_code == 200
    assert resp.json()["segments"] == []


@pytest.mark.asyncio
async def test_transcribe_resamples_from_48k() -> None:
    """Ensure scipy resample_poly is called when sample_rate != 16000."""
    mock_model = _make_mock_model("resampled")
    with patch("lumen_ai.api.transcribe._get_model", return_value=mock_model):
        async with AsyncClient(transport=httpx.ASGITransport(app=app), base_url="http://test") as client:
            resp = await client.post(
                "/transcribe",
                json={"audio_b64": _silence_b64(duration_s=1.0, sample_rate=48_000),
                      "sample_rate": 48_000},
            )
    assert resp.status_code == 200
    # Model should have received float32 array of length ≈ 16000 (resampled)
    call_args = mock_model.transcribe.call_args
    audio_arg = call_args[0][0]
    assert abs(len(audio_arg) - 16_000) < 100  # within 0.6% tolerance
