"""Check both configured research providers without logging requests or results."""
import asyncio
import logging
import sys
from urllib.parse import urlsplit

import httpx

from app.brain.tools.builtin.openalex_search import OpenAlexSearch
from app.brain.tools.builtin.tavily_search import TavilySearch
from app.config import Settings


async def probe(tool, key):
    if not getattr(tool.settings, key):
        return "SKIP (missing configuration)"
    try:
        result = await asyncio.wait_for(
            tool.execute("urban tree canopy surface temperature"), timeout=20
        )
        rows = result.get("sources") or result.get("papers") or []
        if any(row.get("title") and urlsplit(row.get("url") or "").hostname
               for row in rows):
            return "PASS"
        return "FAIL (no usable source)"
    except httpx.HTTPStatusError as exc:
        return f"FAIL (HTTP {exc.response.status_code})"
    except (httpx.TimeoutException, TimeoutError):
        return "FAIL (timeout)"
    except (httpx.LocalProtocolError, UnicodeError):
        return "FAIL (check credential format)"
    except httpx.RequestError:
        return "FAIL (transport)"
    except ValueError:
        return "FAIL (non-JSON response or invalid URL)"
    except Exception:
        return "FAIL (unexpected response structure)"


async def main():
    logging.disable(logging.CRITICAL)
    settings = Settings(_env_file=None)
    results = await asyncio.gather(
        probe(TavilySearch(settings), "tavily_api_key"),
        probe(OpenAlexSearch(settings), "openalex_api_key"),
    )
    for name, result in zip(("tavily", "openalex"), results):
        print(f"{name}: {result}")
    return int(any(r.startswith("FAIL") for r in results) or "PASS" not in results)


if __name__ == "__main__":
    try:
        sys.exit(asyncio.run(main()))
    except Exception:
        sys.exit("Research check could not start.")
