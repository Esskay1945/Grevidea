"""Supervise a loopback GCI process and a single external Rust gateway."""
import asyncio
import os
import secrets
import signal
import sys

import httpx

AI_PREFIXES = ("GEMINI_", "GROQ_", "MISTRAL_", "TAVILY_", "OPENALEX_", "GCI_",
               "OLLAMA_", "LLM_", "SEAL_", "SQLITE_", "RESEARCH_", "CHROMADB_")


def environments(config):
    port = int(config.get("PORT", "8080"))
    if not 1024 <= port <= 65535:
        raise ValueError("Use a non-privileged PORT")
    if not config.get("DATABASE_URL") or len(config.get("JWT_SECRET", "").encode()) < 32:
        raise ValueError("Set DATABASE_URL and a stable JWT_SECRET of at least 32 bytes")
    inner = 8000 if port != 8000 else 8001
    service = config.get("BRAIN_SERVICE_TOKEN") or secrets.token_urlsafe(48)
    if len(service) < 32 or service == config["JWT_SECRET"]:
        raise ValueError("Invalid GCI service configuration")
    brain = {k: v for k, v in config.items()
             if k.startswith(AI_PREFIXES) or k in {"PATH", "HOME", "LANG", "PYTHONUNBUFFERED",
                                                   "PYTHONDONTWRITEBYTECODE", "SSL_CERT_FILE"}}
    brain.update(BRAIN_SERVICE_TOKEN=service, AXUM_GATEWAY_URL=f"http://127.0.0.1:{port}")
    gateway = {k: v for k, v in config.items()
               if not k.startswith(AI_PREFIXES) and k != "BRAIN_ADMIN_TOKEN"}
    gateway.update(GATEWAY_PORT=str(port), BRAIN_SERVICE_TOKEN=service,
                   BRAIN_URL=f"http://127.0.0.1:{inner}")
    return brain, gateway, inner


async def wait_ready(proc, gateway, stop):
    async with httpx.AsyncClient(timeout=2, trust_env=False) as client:
        for _ in range(120):
            if stop.is_set() or proc.returncode is not None:
                return False
            try:
                response = await client.post(gateway["BRAIN_URL"] + "/brain/ready",
                    headers={"Authorization": "Bearer " + gateway["BRAIN_SERVICE_TOKEN"]}, json={})
                if response.status_code == 200 and response.json().get("ready") is True:
                    return True
            except (httpx.HTTPError, ValueError):
                pass
            await asyncio.sleep(.5)
    return False


async def shutdown(proc):
    if proc.returncode is not None:
        return
    try:
        proc.terminate()
        await asyncio.wait_for(proc.wait(), 6)
    except asyncio.TimeoutError:
        proc.kill()
        await proc.wait()
    except ProcessLookupError:
        pass


async def main():
    brain, gateway, inner = environments(os.environ)
    loop = asyncio.get_running_loop()
    stop = asyncio.Event()
    for sig in (signal.SIGTERM, signal.SIGINT):
        loop.add_signal_handler(sig, stop.set)
    processes = []
    try:
        gci = await asyncio.create_subprocess_exec(
            sys.executable, "-m", "uvicorn", "app.main:app", "--host", "127.0.0.1",
            "--port", str(inner), "--no-access-log", env=brain)
        processes.append(gci)
        if not await wait_ready(gci, gateway, stop):
            if stop.is_set():
                return 0
            print("GCI startup failed", file=sys.stderr)
            return 1
        processes.append(await asyncio.create_subprocess_exec("grevidea-gateway", env=gateway))
        waits = [asyncio.create_task(p.wait()) for p in processes]
        waits.append(asyncio.create_task(stop.wait()))
        await asyncio.wait(waits, return_when=asyncio.FIRST_COMPLETED)
        return 0 if stop.is_set() else 1
    finally:
        await asyncio.gather(*(shutdown(p) for p in processes))


if __name__ == "__main__":
    sys.exit(asyncio.run(main()))
