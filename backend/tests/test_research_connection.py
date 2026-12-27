import asyncio
from unittest.mock import AsyncMock

import httpx
import pytest

from app.brain.core import GCICore
from app.brain.models.schemas import ChatRequest
from app.brain.tools.builtin.openalex_search import OpenAlexSearch
from app.config import Settings
from scripts.probe_research import probe


def test_gci_aliases_and_primary_key_precedence(monkeypatch):
    monkeypatch.delenv("GEMINI_API_KEY", raising=False)
    monkeypatch.setenv("GCI_GEMINI_API_KEY", "fixture-a")
    monkeypatch.setenv("GCI_GROQ_API_KEY", "fixture-b")
    monkeypatch.setenv("GROQ_API_KEY", "primary")
    s = Settings(_env_file=None)
    assert s.gemini_api_key == "fixture-a"
    assert s.groq_api_key == "primary"


@pytest.mark.asyncio
async def test_provider_check_rejects_missing_or_unauthorized():
    s = Settings(_env_file=None, openalex_api_key=None)
    tool = OpenAlexSearch(s, httpx.MockTransport(lambda r: httpx.Response(401)))
    assert (await probe(tool, "openalex_api_key")).startswith("SKIP")
    s.openalex_api_key = "bad-fixture"
    assert await probe(tool, "openalex_api_key") == "FAIL (HTTP 401)"


@pytest.mark.asyncio
async def test_parallel_research_and_explicit_opt_out(tmp_path):
    s = Settings(_env_file=None, sqlite_db_path=str(tmp_path / "research.db"),
                 research_pdf_dir=str(tmp_path))
    brain = GCICore(s)
    try:
        brain.socratic._llm_invoke = AsyncMock(return_value="Trees provide shade.")
        web = brain.tools.get_tool("tavily_search")
        papers = brain.tools.get_tool("openalex_search")
        assert web and papers
        gate = asyncio.Event()
        calls = []

        async def web_search(query):
            calls.append("web")
            await asyncio.wait_for(gate.wait(), timeout=2)
            return {"sources": [{"url": "https://example.org/a"}, {"url": "file:///x"}]}

        async def journal_search(query):
            calls.append("papers")
            gate.set()
            return {"papers": [{"url": "https://doi.org/example"}, {"url": "https://example.org/a"}]}

        web.execute = web_search
        papers.execute = journal_search
        request = ChatRequest(message="research urban tree canopy", user_id="test",
                              context={"feature": "climate_gpt", "web_search": False, "paper_search": False})
        first = await brain.chat(request)
        assert not calls and not first.memory_refs
        request.context.update(web_search=True, paper_search=True)
        second = await brain.chat(request)
        assert second.tools_used == ["tavily_search", "openalex_search"]
        assert second.memory_refs == ["https://example.org/a", "https://doi.org/example"]
        web.execute = AsyncMock(side_effect=RuntimeError("unavailable"))
        third = await brain.chat(request)
        assert third.tools_used == ["openalex_search"]
        assert third.response == "Trees provide shade."
    finally:
        brain.mythos.close()



def test_normalize_only_matching_credentials():
    s = Settings(_env_file=None, openalex_api_key=' OPENALEX_API_KEY="fixture==" ',
                 gemini_api_key="  sample  ", tavily_api_key="Bearer test",
                 groq_api_key="   ")
    assert s.openalex_api_key == "fixture=="
    assert s.gemini_api_key == "sample"
    assert s.tavily_api_key == "test"
    assert s.groq_api_key is None


@pytest.mark.asyncio
async def test_openalex_auth_stays_out_of_the_url():
    def handle(request):
        assert request.headers["Authorization"] == "Bearer sample-only"
        assert "sample-only" not in str(request.url)
        assert request.url.params["per_page"] == "5"
        return httpx.Response(200, json={"results": [
            {"display_name": "Tree canopy", "doi": "https://doi.org/example"}
        ]})

    tool = OpenAlexSearch(Settings(_env_file=None, openalex_api_key="sample-only"),
                          httpx.MockTransport(handle))
    assert await probe(tool, "openalex_api_key") == "PASS"
