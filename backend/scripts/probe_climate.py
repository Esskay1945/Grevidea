"""Authenticated application-level smoke test using only a fixed public question."""
import asyncio
import logging
import os
from pathlib import Path
import secrets
import sys
import tempfile

import httpx

from app.config import Settings


async def main():
    logging.disable(logging.CRITICAL)
    Settings.model_config["env_file"] = None
    for name in ("GROQ_MODEL", "GEMINI_MODEL"):
        if not os.getenv(name):
            os.environ.pop(name, None)
    os.environ.update(OLLAMA_ENABLED="false", MISTRAL_ENABLED="false",
                      SEAL_LOOP_ENABLED="false", BRAIN_SERVICE_TOKEN=secrets.token_urlsafe(40))
    settings = Settings(_env_file=None)
    if not (settings.gemini_api_key or settings.groq_api_key):
        print("GCI: unavailable (no cloud model configured)")
        return 1
    if not (settings.tavily_api_key and settings.openalex_api_key):
        print("GCI: unavailable (both research keys required for this test)")
        return 1
    from app import main as service

    with tempfile.TemporaryDirectory() as directory:
        os.environ["SQLITE_DB_PATH"] = str(Path(directory) / "smoke.db")
        os.environ["RESEARCH_PDF_DIR"] = directory
        async with service.app.router.lifespan_context(service.app):
            async with httpx.AsyncClient(transport=httpx.ASGITransport(app=service.app),
                                         base_url="http://test") as client:
                result = await client.post("/brain/chat", headers={
                    "Authorization": "Bearer " + os.environ["BRAIN_SERVICE_TOKEN"]
                }, json={
                    "user_id": "smoke-test", "mode": "direct",
                    "message": "How does urban tree canopy affect heat? Answer in one sentence.",
                    "context": {"feature": "climate_gpt", "web_search": True, "paper_search": True},
                })
                if result.status_code != 200:
                    print(f"GCI: FAIL (HTTP {result.status_code})")
                    return 1
                data = result.json()
                model = service.gci_brain._llm_client.active
                if (not data.get("response", "").strip() or not data.get("memory_refs")
                        or set(data.get("tools_used", [])) != {"tavily_search", "openalex_search"}
                        or model not in {"groq", "gemini"}):
                    print("GCI: FAIL (incomplete model or source result)")
                    return 1
                print(f"GCI: PASS ({model}, web and journal sources)")
                return 0


if __name__ == "__main__":
    try:
        sys.exit(asyncio.run(main()))
    except Exception:
        sys.exit("GCI: FAIL (service configuration or request error)")
