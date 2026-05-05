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
    assert response.json() == {"status": "ok"}
