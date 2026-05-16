"""Unit tests for POST /diarize — mocks pyannote so no model download needed."""

from __future__ import annotations

import os
import pathlib
import tempfile
import wave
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
    mock_pipeline = _make_mock_pipeline([(0.0, 5.0, "SPEAKER_00"), (5.0, 10.0, "SPEAKER_01")])
    with tempfile.NamedTemporaryFile(suffix=".wav", delete=False) as f:
        audio_path = f.name
    with wave.open(audio_path, "wb") as wav_file:
        wav_file.setnchannels(1)
        wav_file.setsampwidth(2)
        wav_file.setframerate(16_000)
        wav_file.writeframes(b"\x00\x00" * 16_000)
    try:
        allowed_root = os.path.dirname(audio_path)
        with (
            patch.dict(os.environ, {"LUMEN_ALLOWED_AUDIO_ROOT": allowed_root}),
            patch("lumen_ai.api.diarize._get_pipeline", return_value=mock_pipeline),
        ):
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
        assert data["speaker_embeddings_error"] in (None, "embedding_unavailable")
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
    assert resp.status_code == 400


@pytest.mark.asyncio
async def test_diarize_num_speakers_forwarded() -> None:
    mock_pipeline = _make_mock_pipeline([(0.0, 3.0, "SPEAKER_00")])
    with tempfile.NamedTemporaryFile(suffix=".wav", delete=False) as f:
        audio_path = f.name
    with wave.open(audio_path, "wb") as wav_file:
        wav_file.setnchannels(1)
        wav_file.setsampwidth(2)
        wav_file.setframerate(16_000)
        wav_file.writeframes(b"\x00\x00" * 16_000)
    try:
        with (
            patch.dict(os.environ, {"LUMEN_ALLOWED_AUDIO_ROOT": os.path.dirname(audio_path)}),
            patch("lumen_ai.api.diarize._get_pipeline", return_value=mock_pipeline),
        ):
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


@pytest.mark.asyncio
async def test_diarize_rejects_outside_allowed_root(tmp_path: pathlib.Path) -> None:
    allowed_root = tmp_path / "allowed"
    allowed_root.mkdir()
    outside_file = tmp_path / "outside.wav"
    with wave.open(str(outside_file), "wb") as wav_file:
        wav_file.setnchannels(1)
        wav_file.setsampwidth(2)
        wav_file.setframerate(16_000)
        wav_file.writeframes(b"\x00\x00" * 16_000)

    with patch.dict(os.environ, {"LUMEN_ALLOWED_AUDIO_ROOT": str(allowed_root)}):
        async with AsyncClient(
            transport=httpx.ASGITransport(app=app), base_url="http://test"
        ) as client:
            resp = await client.post(
                "/diarize",
                json={"audio_path": str(outside_file), "hf_token": "hf_test"},
            )
    assert resp.status_code == 400
