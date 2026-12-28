import json
from unittest.mock import Mock, patch

import pytest

from scripts.verify_gateway import probe


def response(status, data=None):
    value = Mock(status=status)
    value.read.return_value = json.dumps(data).encode()
    return value


@pytest.mark.parametrize("change,chat,ok", [
    ({}, 401, True),
    ({"ai_configured": False}, 401, False),
    ({"database_connected": False}, 401, False),
    ({"brain_connected": False}, 401, False),
    ({"service": "different"}, 401, False),
    ({}, 200, False),
])
def test_gateway_release_gate(change, chat, ok):
    data = {"service": "grevidea-gateway", "status": "healthy", "ai_configured": True,
            "database_connected": True, "brain_connected": True, **change}
    with patch("scripts.verify_gateway.http.client.HTTPSConnection") as https:
        client = https.return_value
        client.getresponse.side_effect = [response(200, data), response(chat)]
        assert probe("https://grevidea-api.onrender.com") is ok
        client.close.assert_called_once()
        assert client.request.call_count == (1 if change else 2)


@pytest.mark.parametrize("url", ["http://example.org", "https://name@example.org",
                                 "https://example.org?code=value", "https://example.org/path"])
def test_gateway_origin_restrictions(url):
    with pytest.raises(ValueError):
        probe(url)
