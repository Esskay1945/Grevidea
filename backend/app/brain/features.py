"""Bounded feature planning. GCI can delegate only the action the user selected."""
import json
import math
from collections import defaultdict
from datetime import date
from typing import Any
from uuid import UUID

from fastapi import HTTPException
from pydantic import BaseModel, ConfigDict, Field

from app.brain.models.schemas import ChatRequest


class Plan(BaseModel):
    model_config = ConfigDict(extra="forbid", allow_inf_nan=False)
    user_id: UUID
    tool: str = Field(pattern=r"^[a-z_]{2,64}$")
    inputs: dict[str, Any]
    history: list[dict] = Field(default_factory=list, max_length=1464)


class MissionContext(BaseModel):
    model_config = ConfigDict(extra="forbid")
    user_id: UUID
    day: date
    counts: dict[str, int]


def missions(ctx: MissionContext):
    """Prioritize underrepresented categories and rotate ties each local day."""
    domains = ("Transport", "Energy", "Food", "Waste")
    if any(k not in domains or not 0 <= v <= 1000000 for k, v in ctx.counts.items()):
        raise HTTPException(422, "Invalid activity counts")
    offset = (ctx.user_id.int + ctx.day.toordinal()) % len(domains)
    ordered = sorted(domains, key=lambda d: (ctx.counts.get(d, 0), (domains.index(d) - offset) % 4))
    return {"day": ctx.day, "missions": [
        {"category": d, "title": f"Track your {d.lower()} impact",
         "description": f"Sync one {d.lower()} entry dated today. The activity receipt confirms logging only.",
         "recent_entries": ctx.counts.get(d, 0)}
        for d in ordered[:3]
    ]}


def require(condition):
    if not condition:
        raise HTTPException(422, "Invalid feature parameters")


def number(value, lo, hi):
    require(type(value) in (float, int) and lo <= value <= hi and math.isfinite(value))
    return value


def itinerary(routes):
    """Compare complete alternatives using explicit passenger-km factors supplied by the user."""
    require(isinstance(routes, dict) and 2 <= len(routes) <= 12)
    totals = {}
    for name, legs in routes.items():
        require(name.strip() and len(name) <= 60 and isinstance(legs, list) and 1 <= len(legs) <= 20)
        total = 0
        for leg in legs:
            require(isinstance(leg, list) and len(leg) == 2)
            total += number(leg[0], 0.001, 50000) * number(leg[1], 0, 100)
        totals[name] = total
    best = min(totals, key=totals.get)
    return {"lowest_emissions": best, "kg_co2e": {k: round(v, 3) for k, v in totals.items()},
            "source": "User-supplied distances and kg CO2e per passenger-km"}


def activity_summary(tool, history):
    grouped = defaultdict(list)
    for row in history:
        grouped[row["category"]].append(row)
    summary = {k: {"days": len(v), "entries": sum(r["entries"] for r in v),
                   "change_kg": round(sum(r["delta"] for r in v), 3)}
               for k, v in grouped.items()}
    result = {"categories": summary, "source": "Synced activity changes, not total emissions"}
    if tool == "spillover_analyzer":
        first = sorted((min(r["day"] for r in rows if r["delta"] < 0), k)
                       for k, rows in grouped.items() if any(r["delta"] < 0 for r in rows))
        result["sequences"] = [
            {"first": a, "later": b, "from": start, "to": end}
            for start, a in first for end, b in first if start < end
        ]
        result["interpretation"] = "First recorded reductions in this window. No causal inference."
    elif tool == "eco_garden":
        result["growth"] = {k: sum(r["delta"] < 0 for r in v) for k, v in grouped.items()}
        result["unit"] = "Days with a net estimated reduction per category"
    return result


ADVICE = {
    "compost_coach": ("Suggest a composting routine and troubleshoot the mix.", {"materials", "conditions"}),
    "urban_farming": ("Plan planting for this space and sunlight. State climate assumptions.", {"city", "sun", "space"}),
    "waste_guide": ("Explain likely sorting and when to consult the local waste authority.", {"item", "city"}),
    "home_review": ("Identify gaps in supplied environmental records. Do not rate safety or predict disasters.", {"observations"}),
}
HISTORY = {"monthly_summary", "eco_garden", "spillover_analyzer"}
READS = {"aqi_forecast", "mission_receipts", "my_reports", "project_directory"}
RESTRICTED = {"admin_override", "notification_sender", "auth_manager", "privacy_manager"}


async def plan(brain, request: Plan):
    name, data = request.tool, request.inputs
    require(len(json.dumps(data, allow_nan=False)) <= 48000)
    if name in RESTRICTED:
        raise HTTPException(404, "Unknown feature")
    if name == "household_savings":
        require(set(data) == {"before", "after", "members"} and type(data["members"]) is int)
        saving = number(data["before"], 0, 1e9) - number(data["after"], 0, 1e9)
        members = number(data["members"], 1, 1000)
        result = {"monthly_change_inr": round(saving, 2), "per_person_inr": round(saving / members, 2),
                  "basis": "Previous minus current bills, without attribution to a specific action"}
    elif name == "travel_planner":
        require(set(data) == {"routes"})
        result = itinerary(data["routes"])
    elif name in HISTORY:
        require(set(data) <= ({"days"} if name == "spillover_analyzer" else set()))
        result = activity_summary(name, request.history)
    elif name in ADVICE:
        instruction, fields = ADVICE[name]
        require(set(data) == fields and all(isinstance(v, str) and 0 < len(v.strip()) <= 500 for v in data.values()))
        answer = await brain.chat(ChatRequest(user_id=str(request.user_id), message=instruction,
                                              context={"feature": name, "observations": data}))
        result = {"guidance": answer.response, "sources": answer.memory_refs,
                  "basis": "AI guidance based on supplied details"}
    else:
        if name in READS:
            require(set(data) == {"project_directory": {"city"}, "aqi_forecast": {"lat","lon"}}.get(name,set()))
            if name == "aqi_forecast":
                number(data["lat"], -90, 90)
                number(data["lon"], -180, 180)
        else:
            tool = brain.tools.get_tool(name)
            from app.brain.tools.builtin.rust_proxy import RustToolProxy
            if not isinstance(tool, RustToolProxy):
                raise HTTPException(404, "Unknown feature")
            if not brain.tools.is_tool_active(name):
                raise HTTPException(503, "Temporarily disabled")
        for field, value in data.items():
            require(field not in {"user_id", "role", "access_token", "password", "token"})
            if isinstance(value, str):
                require(0 < len(value.strip()) <= 8192)
            if field in ("lat", "latitude", "user_lat"):
                number(value, -90, 90)
            if field in ("lon", "longitude", "user_lon"):
                number(value, -180, 180)
            bounds = {"page": (1, 100000), "limit": (1, 100), "days": (1, 366), "fire_at_hour": (0, 23),
                      "fire_at_minute": (0, 59), "user_age": (0, 120), "passengers": (1, 1000)}
            if field in bounds:
                require(type(value) is int)
                number(value, *bounds[field])
        return {"action": "delegate", "tool": name}
    return {"action": "result", "tool": name, "data": result}
