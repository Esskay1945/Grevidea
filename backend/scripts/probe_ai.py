"""Smoke-test each configured model independently without printing replies or keys."""
import asyncio
import logging
import os
import re
import sys
from urllib.parse import urlsplit

from app.brain.llm import LLMChain
from app.config import Settings

NAMES = ("gemini", "groq", "mistral", "ollama")


async def probe(settings, name):
    if name not in LLMChain(settings).providers:
        return "SKIP (disabled or missing credentials)"
    if name == "ollama":
        endpoint = urlsplit(settings.ollama_base_url)
        if endpoint.scheme != "https" and not (
            endpoint.scheme == "http" and endpoint.hostname in {"localhost", "127.0.0.1", "::1"}
        ):
            return "FAIL (unsafe endpoint)"
    single = settings.model_copy(update={
        **{f"{provider}_enabled": provider == name for provider in NAMES},
        "llm_max_tokens": 768, "llm_temperature": 0.1, "llm_timeout": 20,
    })
    chain = LLMChain(single)
    try:
        reply = await asyncio.wait_for(chain.chat([
            {"role": "user", "content": "In the RGB color model, what color does the G stand for? Answer with one English word."}
        ]), timeout=25)
    except (RuntimeError, TimeoutError):
        return "FAIL (" + chain.failures.get(name, "request timed out") + ")"
    if chain.active != name:
        return "FAIL (provider mismatch)"
    # Small models may answer in a sentence. Never accept a negation or a list of colors.
    words = re.findall(r"[a-z]+", reply.casefold())
    rejected = {"not", "isn", "never", "no", "red", "blue", "yellow", "orange",
                "cyan", "magenta", "black", "white", "purple", "gray", "grey"}
    if "green" not in words or rejected.intersection(words) or len(words) > 24:
        return "FAIL (provider reachable, RGB answer incorrect or ambiguous)"
    return "PASS"


async def main():
    logging.disable(logging.CRITICAL)
    # Empty repository variables must not override the application's defaults.
    for name in NAMES:
        field = name.upper() + "_MODEL"
        if not os.getenv(field):
            os.environ.pop(field, None)
    settings = Settings(_env_file=None)
    results = []
    for name in NAMES:
        result = await probe(settings, name)
        print(f"{name}: {result}", flush=True)
        results.append(result)
    return int(any(r.startswith("FAIL") for r in results) or "PASS" not in results)


if __name__ == "__main__":
    try:
        sys.exit(asyncio.run(main()))
    except Exception:
        sys.exit("Provider check could not start. Check service configuration.")
