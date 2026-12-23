"""Validate a privately exposed agent API from a second authorized host.

Required environment:
  PULSEMANTIS_AGENT_TOKEN   Agent token (never pass it as a command-line argument)
Optional environment or flags:
  PULSEMANTIS_AGENT_URL     Base URL, e.g. https://pulsemantis.example:9443/api/v1
  --url URL
  --cafile PATH             Private CA bundle when the TLS certificate is not publicly trusted

Example:
  PULSEMANTIS_AGENT_TOKEN='...' python tests/integration/remote_smoke.py \
      --url https://pulsemantis.vpn:9443/api/v1 --cafile root-ca.pem
"""
import argparse
import json
import os
import ssl
import sys
from urllib.error import HTTPError
from urllib.request import Request, urlopen


def request(url, context, token=None):
    req = Request(url)
    if token:
        req.add_header("Authorization", "Bearer " + token)
    try:
        with urlopen(req, timeout=10, context=context) as response:
            headers = {key.lower(): value for key, value in response.headers.items()}
            return response.status, headers, json.load(response)
    except HTTPError as exc:
        headers = {key.lower(): value for key, value in exc.headers.items()}
        return exc.code, headers, json.load(exc)


def error(response, status, code):
    actual, headers, body = response
    assert actual == status, (actual, status)
    assert body["code"] == code, body
    assert body["request_id"] == headers.get("x-request-id")
    assert body["request_id"]


def verify(base, context, token):
    first = request(base + "/capabilities", context)
    error(first, 401, "TOKEN_REQUIRED")
    error(request(base + "/capabilities", context, "invalid"), 401, "INVALID_TOKEN")

    status, headers, capabilities = request(base + "/capabilities", context, token)
    assert status == 200
    assert capabilities["api"] == "v1"
    assert "system:read" in capabilities["scopes"]
    for path in ("/api/v1/version", "/api/v1/health", "/api/v1/openapi.json"):
        assert path in capabilities["operations"], path
    assert headers.get("strict-transport-security"), "TLS proxy must send HSTS"

    status, _, version = request(base + "/version", context, token)
    assert status == 200 and version["api"] == "v1"
    status, _, health = request(base + "/health", context, token)
    assert status == 200 and health["alive"] and health["ready"]

    status, _, spec = request(base + "/openapi.json", context, token)
    assert status == 200 and spec["openapi"].startswith("3.")
    assert "/api/v1/version" in spec["paths"]
    assert "/api/v1/openapi.json" in spec["paths"]
    assert "/api/v1/settings" not in spec["paths"]
    assert "/api/v1/agents" not in spec["paths"]
    for path in capabilities["operations"]:
        assert path in spec["paths"], path
    print("PASS: TLS, HSTS, authentication, capabilities, OpenAPI, operator routes hidden")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--url", default=os.environ.get("PULSEMANTIS_AGENT_URL", ""))
    parser.add_argument("--cafile", default=os.environ.get("SSL_CERT_FILE", ""))
    args = parser.parse_args()
    token = os.environ.get("PULSEMANTIS_AGENT_TOKEN", "")
    if not args.url or not token:
        print(
            "Set PULSEMANTIS_AGENT_URL (or --url) and PULSEMANTIS_AGENT_TOKEN",
            file=sys.stderr,
        )
        return 2
    if not args.url.startswith("https://"):
        print("Agent URL must use https://", file=sys.stderr)
        return 2
    context = (
        ssl.create_default_context(cafile=args.cafile)
        if args.cafile
        else ssl.create_default_context()
    )
    verify(args.url.rstrip("/"), context, token)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
