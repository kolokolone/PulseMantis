"""Run the optional TLS agent proxy locally with an ephemeral self-signed certificate.

Requires the production image built by `docker compose build` and openssl on PATH.
No external network, price data, real account, or durable secret is used.
"""
import json
import os
from pathlib import Path
import socket
import ssl
import subprocess
import sys
import tempfile
import time
from urllib.error import HTTPError, URLError
from urllib.request import Request, urlopen
from uuid import uuid4

ROOT = Path(__file__).resolve().parents[2]
PROJECT = "pm-tls-" + uuid4().hex[:12]


def free_port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def run(args, env=None, check=True):
    return subprocess.run(
        args,
        cwd=ROOT,
        env={**os.environ, **(env or {})},
        text=True,
        capture_output=True,
        check=check,
        timeout=180,
    )


def compose(env, *args, check=True):
    return run(
        ["docker", "compose", "-f", "compose.yaml", "-f", "compose.remote.yaml", "-p", PROJECT, *args],
        env=env,
        check=check,
    )


def api(ui_port, path, csrf=None):
    req = Request(f"http://127.0.0.1:{ui_port}/api/v1/{path}")
    if csrf:
        req.add_header("Origin", f"http://127.0.0.1:{ui_port}")
        req.add_header("X-CSRF-Token", csrf)
        req.data = b""
    with urlopen(req, timeout=10) as response:
        return json.load(response)


def wait_tls(url, cafile):
    last = None
    for _ in range(60):
        try:
            req = Request(url + "/health")
            context = ssl.create_default_context(cafile=cafile)
            with urlopen(req, timeout=3, context=context) as response:
                if response.status == 401:
                    return
        except HTTPError as exc:
            if exc.code == 401:
                return
            last = exc
        except (URLError, OSError) as exc:
            last = exc
        time.sleep(0.5)
    raise AssertionError(f"TLS proxy did not become ready: {last}")


def paper_tls(env, directory, certificate):
    ui = int(env["UI_PORT"])
    tls = env["AGENT_TLS_PORT"]
    cid = run([
        "docker", "run", "--rm", "-d", "--read-only", "--cap-drop", "ALL",
        "--security-opt", "no-new-privileges", "--pids-limit", "128",
        "--tmpfs", "/data:uid=10001,gid=10001,size=64m", "--tmpfs", "/tmp:size=16m,noexec,nosuid",
        "--mount", f"type=bind,source={directory},target=/etc/pulsemantis/tls,readonly",
        "--mount", f"type=bind,source={ROOT / 'tests/integration'},target=/tests,readonly",
        "-p", f"127.0.0.1:{ui}:8080", "-p", f"127.0.0.1:{tls}:9443",
        "-e", "AGENT_API_ENABLED=true", "-e", "AGENT_TLS_ENABLED=true",
        "-e", "UI_BIND=0.0.0.0:8080", "-e", "UI_ORIGIN=" + env["UI_ORIGIN"], "pm-paper-test"
    ]).stdout.strip()
    try:
        url = f"https://127.0.0.1:{tls}/api/v1"
        wait_tls(url, str(certificate))
        run(["docker", "exec", cid, "python", "-B", "/tests/paper.py", "--seed"])
        plan = api(ui, "paper/plans")["items"][0]
        token = api(ui, "agents/paper/control/" + plan["wallet"], api(ui, "settings")["csrf"])["token"]
        result = run([sys.executable, "tests/integration/remote_smoke.py", "--url", url,
                      "--cafile", str(certificate), "--paper-plan", plan["id"]],
                     env={"PULSEMANTIS_AGENT_TOKEN": token}, check=False)
        assert result.returncode == 0, result.stderr or result.stdout
        print(result.stdout.strip())
    finally:
        run(["docker", "stop", cid])


def verify():
    ui_port = free_port()
    tls_port = free_port()
    with tempfile.TemporaryDirectory(prefix="pm-tls-") as directory:
        certificate = Path(directory) / "cert.pem"
        key = Path(directory) / "key.pem"
        os.chmod(directory, 0o755)
        run(
            [
                "openssl",
                "req",
                "-x509",
                "-newkey",
                "rsa:2048",
                "-nodes",
                "-days",
                "1",
                "-subj",
                "/CN=127.0.0.1",
                "-addext",
                "subjectAltName=IP:127.0.0.1,DNS:localhost",
                "-keyout",
                str(key),
                "-out",
                str(certificate),
            ]
        )
        os.chmod(certificate, 0o644)
        os.chmod(key, 0o644)
        env = {
            "UI_PORT": str(ui_port),
            "UI_HOST_BIND": "127.0.0.1",
            "UI_ORIGIN": f"http://127.0.0.1:{ui_port}",
            "AGENT_TLS_DIR": directory,
            "AGENT_TLS_BIND": "127.0.0.1",
            "AGENT_TLS_PORT": str(tls_port),
        }
        if "--paper" in sys.argv:
            return paper_tls(env, directory, certificate)
        try:
            compose(env, "up", "-d", "--no-build", "--wait")
            direct = compose(env, "port", "server", "8090", check=False)
            assert direct.returncode != 0 or not direct.stdout.strip(), "agent port must stay private"
            url = f"https://127.0.0.1:{tls_port}/api/v1"
            wait_tls(url, str(certificate))
            csrf = api(ui_port, "settings")["csrf"]
            token = api(ui_port, "agents", csrf)["token"]
            result = run(
                [sys.executable, "tests/integration/remote_smoke.py", "--url", url, "--cafile", str(certificate)],
                env={"PULSEMANTIS_AGENT_TOKEN": token},
                check=False,
            )
            assert result.returncode == 0, result.stderr or result.stdout
            print(result.stdout.strip())
        finally:
            compose(env, "down", "--volumes", check=False)


if __name__ == "__main__":
    verify()
