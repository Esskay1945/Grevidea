"""Validate a hosted Grevidea release without sending credentials or creating data."""
import http.client
import json
import os
import re
import time
from urllib.parse import urlsplit


def probe(origin):
    url = urlsplit(origin)
    if url.scheme != "https" or not re.fullmatch(r"[a-zA-Z0-9.-]+(:[0-9]+)?", url.netloc) or url.path not in ("", "/") or url.query or url.fragment:
        raise ValueError("Expected an HTTPS origin")
    client = http.client.HTTPSConnection(url.hostname, url.port or 443, timeout=90)
    try:
        client.request("GET", "/health", headers={"Accept": "application/json"})
        response = client.getresponse()
        if response.status != 200:
            return False
        data = json.loads(response.read(16384))
        if (data.get("service") != "grevidea-gateway" or data.get("status") != "healthy"
                or any(data.get(key) is not True for key in
                       ("database_connected", "brain_connected", "ai_configured"))):
            return False
        client.request("POST", "/api/v1/ai/chat", '{"message":"connectivity check"}',
                       {"Content-Type": "application/json"})
        return client.getresponse().status == 401
    finally:
        client.close()


if __name__ == "__main__":
    for attempt in range(5):
        try:
            if probe(os.environ["GATEWAY"]):
                print("HTTPS gateway, database, GCI, AI configuration and authentication verified")
                break
        except (OSError, http.client.HTTPException, ValueError):
            pass
        if attempt < 4:
            time.sleep(10)
    else:
        raise SystemExit("The public gateway could not be verified. No APK was released.")
