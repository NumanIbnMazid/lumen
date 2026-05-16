"""Tests for the /health endpoint — validates the sidecar liveness probe."""

import pytest
from fastapi.testclient import TestClient

from lumen_ai.main import app


@pytest.fixture
def client() -> TestClient:
    return TestClient(app)


def test_health_returns_200(client: TestClient) -> None:
    response = client.get("/health")
    assert response.status_code == 200


def test_health_body_is_ok(client: TestClient) -> None:
    response = client.get("/health")
    payload = response.json()
    assert payload["status"] == "ok"
    assert payload["version"] == "0.1.0"
    assert "torch_cuda" in payload
    assert "pyannote_loaded" in payload
    assert "pyannote_embedder_loaded" in payload


def test_summarize_route_removed(client: TestClient) -> None:
    """LLM summarize lived in the sidecar; recaps now use AssemblyAI Gateway in the desktop host."""
    response = client.post("/summarize", json={})
    assert response.status_code == 404
