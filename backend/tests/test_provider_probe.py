from unittest.mock import patch

import pytest

from app.config import Settings
from scripts.probe_ai import probe


@pytest.mark.asyncio
async def test_probe_never_succeeds_via_fallback():
    settings = Settings(_env_file=None, groq_api_key="fixture", groq_enabled=True,
                        gemini_api_key="fixture", gemini_enabled=True)

    async def chat(chain, messages):
        assert chain.providers == ["groq"]
        chain.active = "gemini"
        return "Green."

    with patch("scripts.probe_ai.LLMChain.chat", chat):
        assert (await probe(settings, "groq")).startswith("FAIL")


@pytest.mark.asyncio
@pytest.mark.parametrize("answer,expected", [("Green.", "PASS"), ("GREEN", "PASS"),
    ("G stands for Green.", "PASS"), ("red, green, blue", "FAIL"), ("red", "FAIL"), ("not green", "FAIL")])
async def test_probe_requires_correct_answer_and_skips_disabled(answer, expected):
    settings = Settings(_env_file=None, ollama_enabled=True, groq_enabled=False,
                        ollama_base_url="http://127.0.0.1:11434")

    async def chat(chain, messages):
        assert chain.providers == ["ollama"]
        chain.active = "ollama"
        return answer

    with patch("scripts.probe_ai.LLMChain.chat", chat):
        assert (await probe(settings, "groq")).startswith("SKIP")
        assert (await probe(settings, "ollama")).startswith(expected)
