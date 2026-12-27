"""Offline, no real credentials, network, database or provider required."""
import json
import uuid
from pathlib import Path
from unittest.mock import AsyncMock

import httpx
import pytest

import app.main as main
from app.config import Settings
from app.brain.core import GCICore
from app.brain.features import MissionContext, missions, activity_summary, itinerary
from app.brain.models.schemas import ChatRequest

USER = "102e1931-6977-4d3f-b1cf-53d83e398a79"
SERVICE = "test-only-" + "s"*32
AUTH = {"Authorization": "Bearer " + SERVICE}
ROOT = Path(__file__).resolve().parents[2]


@pytest.fixture()
def brain(monkeypatch, tmp_path):
    monkeypatch.setenv("BRAIN_SERVICE_TOKEN", SERVICE)
    monkeypatch.setenv("BRAIN_ADMIN_TOKEN", "operator-test-" + "x"*32)
    settings = Settings(_env_file=None, sqlite_db_path=str(tmp_path/"test.db"),
                        ollama_enabled=False, gemini_enabled=False, groq_enabled=False,
                        mistral_enabled=False, research_pdf_dir=str(tmp_path))
    gci = GCICore(settings)
    monkeypatch.setattr(main, "gci_brain", gci)
    yield gci
    gci.mythos.close()


def client():
    return httpx.AsyncClient(transport=httpx.ASGITransport(app=main.app), base_url="http://test")


@pytest.mark.asyncio
async def test_boundary_and_receipt(brain, monkeypatch):
    async with client() as c:
        assert (await c.get("/health")).status_code == 200
        for path in ["/brain/plan", "/brain/chat", "/brain/event", "/brain/missions"]:
            assert (await c.post(path,json={})).status_code == 401
        assert (await c.get("/brain/mythos/events", headers=AUTH)).status_code == 401
        assert (await c.post("/brain/ready", headers=AUTH, json={})).json() == {"ready":True, "ai_configured":False}
        r = await c.post("/brain/event",headers=AUTH,json={"event_type":"trip_logged","user_id":USER,"data":{}})
        assert r.json()["recorded"] and r.json()["id"]
        r = await c.post("/brain/chat",headers=AUTH,json={"message":"private-text","mode":"bad"})
        assert r.status_code == 422 and "private-text" not in r.text
        monkeypatch.delenv("BRAIN_SERVICE_TOKEN")
        assert (await c.post("/brain/ready", headers=AUTH,json={})).status_code == 503


@pytest.mark.asyncio
async def test_mission_planning_and_form_contract(brain):
    req={"user_id":USER, "day":"2026-12-27", "counts":{"Energy":12, "Transport":1}}
    async with client() as c:
        r=await c.post("/brain/missions", headers=AUTH, json=req)
        rows=r.json()["missions"]
        assert len(rows)==3 and {x["category"] for x in rows}=={"Transport","Food","Waste"}
        assert r.json()==(await c.post("/brain/missions", headers=AUTH,json=req)).json()
        req["counts"]["Food"]=-1
        assert (await c.post("/brain/missions", headers=AUTH,json=req)).status_code==422


@pytest.mark.asyncio
async def test_planner(brain):
    async with client() as c:
        async def invoke(name,data):
            return await c.post("/brain/plan",headers=AUTH,json={"user_id":USER,"tool":name,"inputs":data})
        assert (await invoke("carbon_calculator",{"mode":"walk","distance_km":4})).json()=={"tool":"carbon_calculator","action":"delegate"}
        for tool in ["auth_manager","privacy_manager","admin_override","notification_sender","db_query","unknown"]:
            assert (await invoke(tool,{})).status_code==404
        for data in [{"page":0},{"role":"admin"},{"limit":200},{"lat":92}]:
            assert (await invoke("green_gig_marketplace",data)).status_code==422
        assert (await invoke("household_savings",{"before":1000,"after":800,"members":4})).json()["data"]["per_person_inr"]==50
        assert (await invoke("household_savings",{"before":1000,"after":800,"members":0})).status_code==422
        assert (await invoke("travel_planner",{"routes":{"train":[[5,0],[50,.04]],"car":[[25,.2]]}})).json()["data"]["lowest_emissions"]=="train"
        assert (await invoke("travel_planner",{"routes":{"a":[[1,0]],"b":[[-1,1]]}})).status_code==422


@pytest.mark.asyncio
async def test_chat_isolation_and_history(brain):
    brain.socratic._llm_invoke=AsyncMock(return_value="Climate help")
    for user, feature in [(USER,"climate_gpt"), (USER,"compost_coach"), (str(uuid.uuid4()),"climate_gpt"),(USER,"climate_gpt")]:
        reply=await brain.chat(ChatRequest(user_id=user,message="status",context={"feature":feature},mode="socratic"))
        assert reply.response=="Climate help" and reply.mode=="socratic"
    calls=brain.socratic._llm_invoke.await_args_list
    assert [len(x.kwargs["messages"]) for x in calls]==[0,0,0,2]
    assert "compost_coach" in calls[1].kwargs["system_prompt"]


def test_activity_evidence():
    rows=[{"day":"2026-12-21","category":"Food","entries":2,"delta":-2},
          {"day":"2026-12-24","category":"Transport","entries":1,"delta":-1}]
    data=activity_summary("spillover_analyzer",rows)
    assert data["sequences"][0]["later"]=="Transport"
    assert data["categories"]["Food"]["entries"]==2
    assert activity_summary("spillover_analyzer",[])["sequences"]==[]
    assert activity_summary("eco_garden",rows)["growth"]["Food"]==1


def test_menu_coverage(brain):
    from app.brain.features import ADVICE, HISTORY, READS, RESTRICTED
    catalog=json.loads((ROOT/"frontend/assets/feature_catalog.json").read_text(encoding="utf-8"))
    tools={x["tool"] for x in catalog}
    assert len(tools)==len(catalog)
    assert not tools.intersection(RESTRICTED|{"challenge_generator","climate_gpt","user_profile","leaderboard"})
    special=set(ADVICE)|HISTORY|READS|{"travel_planner","household_savings"}
    assert special<=tools
    rust=(ROOT/"backend/axum_gateway/src/tools/internal.rs").read_text(encoding="utf-8")
    for name in tools-special:
        assert brain.tools.is_tool_active(name), name
        assert f'"{name}" =>' in rust, name


@pytest.mark.asyncio
async def test_all_catalog_plans_validate_the_expected_dispatch(brain):
    from app.brain.features import ADVICE, HISTORY
    brain.socratic._llm_invoke = AsyncMock(return_value="Illustrative advice")
    special_inputs = {
        "household_savings": {"before": 300, "after": 250, "members": 2},
        "travel_planner": {"routes": {"walk": [[1, 0]], "bus": [[2, .05]]}},
        "project_directory": {"city": "Pune"},
        "aqi_forecast": {"lat": 18.5, "lon": 73.8},
    }
    for name, (_, fields) in ADVICE.items():
        special_inputs[name] = {key: "Example" for key in fields}
    catalog = json.loads((ROOT / "frontend/assets/feature_catalog.json").read_text(encoding="utf-8"))
    async with client() as c:
        for item in catalog:
            name = item["tool"]
            # Emergency dispatch is deliberately independent of model availability.
            if name == "disaster_sos":
                continue
            inputs = special_inputs.get(name, {})
            if name in special_inputs:
                assert set(inputs) == {f["name"] for f in item["fields"]}, name
            response = await c.post("/brain/plan", headers=AUTH, json={
                "user_id": USER, "tool": name, "inputs": inputs,
            })
            assert response.status_code == 200, name
            payload = response.json()
            assert payload["tool"] == name
            expected = "result" if name in HISTORY or name in ADVICE or name in (
                "travel_planner", "household_savings") else "delegate"
            assert payload["action"] == expected, name


@pytest.mark.asyncio
async def test_brain_rejects_permission_mixups_and_missing_ai(brain):
    async with client() as c:
        operator = {"Authorization": "Bearer operator-test-" + "x"*32}
        assert (await c.post("/brain/ready", headers=operator, json={})).status_code == 401
        brain.socratic._llm_invoke = None
        reply = await c.post("/brain/plan", headers=AUTH, json={
            "user_id": USER, "tool": "waste_guide", "inputs": {"item": "paper", "city": "Pune"},
        })
        assert reply.status_code == 503
        assert "Pune" not in reply.text


@pytest.mark.asyncio
async def test_real_lifespan_and_gateway_readiness(monkeypatch, tmp_path):
    """Exercise the actual application boot path, including default corpus discovery."""
    monkeypatch.setitem(Settings.model_config, "env_file", None)
    monkeypatch.setenv("BRAIN_SERVICE_TOKEN", SERVICE)
    monkeypatch.setenv("SQLITE_DB_PATH", str(tmp_path / "test.db"))
    monkeypatch.setenv("RESEARCH_PDF_DIR", "")
    for name in ("SEAL_LOOP", "GEMINI", "GROQ", "MISTRAL", "OLLAMA"):
        monkeypatch.setenv(name + "_ENABLED", "false")
    monkeypatch.setattr(main, "gci_brain", None)
    async with main.app.router.lifespan_context(main.app):
        async with httpx.AsyncClient(
            transport=httpx.ASGITransport(app=main.app), base_url="http://test"
        ) as http:
            response = await http.post("/brain/ready", headers=AUTH, json={})
            assert response.status_code == 200
            assert response.json() == {"ready": True, "ai_configured": False}
