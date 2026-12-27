import pytest
from scripts.serve import environments


def test_container_separates_processes_and_credentials():
    settings = {"GEMINI_API_KEY": "model-fixture", "DATABASE_URL": "db-fixture",
                "JWT_SECRET": "x"*40, "PORT": "8000", "BRAIN_ADMIN_TOKEN": "disabled"}
    brain, gateway, inner = environments(settings)
    assert inner == 8001 and gateway["BRAIN_URL"] == "http://127.0.0.1:8001"
    assert brain["AXUM_GATEWAY_URL"] == "http://127.0.0.1:8000"
    assert brain["BRAIN_SERVICE_TOKEN"] == gateway["BRAIN_SERVICE_TOKEN"]
    assert len(brain["BRAIN_SERVICE_TOKEN"]) >= 32
    assert "DATABASE_URL" not in brain and "JWT_SECRET" not in brain
    assert "GEMINI_API_KEY" not in gateway and "GEMINI_API_KEY" in brain
    assert "BRAIN_ADMIN_TOKEN" not in brain and "BRAIN_ADMIN_TOKEN" not in gateway


def test_container_rejects_incomplete_config():
    with pytest.raises(ValueError):
        environments({"PORT": "8080"})
    with pytest.raises(ValueError):
        environments({"DATABASE_URL": "fixture", "JWT_SECRET": "x"*40,
                      "BRAIN_SERVICE_TOKEN": "x"*40})
