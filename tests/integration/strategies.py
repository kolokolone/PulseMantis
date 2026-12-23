"""Run in the production image on a disposable volume, with external network disabled."""
import json
import os
import subprocess
import time
from pathlib import Path
from urllib.request import Request, urlopen
from urllib.error import HTTPError
from uuid import uuid4
from concurrent.futures import ThreadPoolExecutor

UI = "http://127.0.0.1:8080"
AGENT = "http://127.0.0.1:8090"
csrf = None


def call(path, body=None, token=None, method=None, key=None, error=None):
    url = (AGENT if token else UI) + "/api/v1/" + path
    headers = {"Authorization": "Bearer " + token} if token else {}
    if body is not None:
        if not token:
            headers.update({"Origin": UI, "X-CSRF-Token": csrf})
        headers["Idempotency-Key"] = key or str(uuid4())
        headers["Content-Type"] = "application/json"
        body = json.dumps(body).encode() if body else b""
    req = Request(url, data=body, method=method, headers=headers)
    try:
        with urlopen(req, timeout=8) as response:
            result = json.load(response)
            assert not error, (path, error)
            return result
    except HTTPError as exc:
        code = json.load(exc)["code"]
        assert code == error, (path, code, error)


def start():
    global csrf
    server = subprocess.Popen(["/app/pulsemantis"], env=dict(os.environ, DATA_DIR="/data", AGENT_API_ENABLED="true"))
    for _ in range(100):
        try:
            csrf = call("settings")["csrf"]
            return server
        except OSError:
            time.sleep(0.05)
    raise RuntimeError("startup")


def verify():
    issued = call("agents/strategies/research", {})
    agent = issued["token"]
    agent_id = issued["id"]
    edit = call("agents/strategies/edit", {})["token"]
    assert "strategies:validate" in call("capabilities", token=agent)["scopes"]
    assert "/api/v1/strategies/{id}/validate" not in call("openapi.json", token=edit)["paths"]
    template = call("strategies/templates", token=agent)["items"][0]
    bad = dict(template, source="def invalid(:")
    created = call("strategies", dict(bad, name="Test"), agent)
    path = "strategies/" + created["id"]
    call(path + "/validate", {"expected_revision": 1}, edit, error="SCOPE_DENIED")
    call(path, {"expected_revision": 1}, agent, "DELETE", error="SCOPE_DENIED")
    proof = call(path + "/validate", {"expected_revision": 1}, agent)
    assert proof["diagnostics"][0]["category"] == "SYNTAX", proof
    assert proof["diagnostics"][0]["column"] == 13
    assert call(path)["draft"] == bad
    events = call("settings")["events"]
    assert any(
        e["actor"] == agent_id and e["operation"] == "POST /api/v1/strategies/" + created["id"] + "/validate"
        for e in events
    ), events

    def publish(report, **kwargs):
        body = {key: report[key] for key in ("validation_id", "hash")}
        return call(path + "/versions", dict(body, comment="test", expected_revision=report["revision"]), agent, **kwargs)

    publish(proof, error="VALIDATION_REQUIRED")
    revision = 1

    def save(draft):
        nonlocal revision
        result = call(path + "/draft", dict(draft, expected_revision=revision), agent, "PATCH")
        revision = result["revision"]

    def validate(error=None):
        return call(path + "/validate", {"expected_revision": revision}, agent, error=error)

    save(template)
    call(path + "/draft", dict(bad, expected_revision=1), method="PATCH", error="STALE_REVISION")
    proof = validate()
    assert proof["valid"], proof
    print("SYNTHETIC", proof["duration_ms"], "ms", proof["runtime"])
    key = str(uuid4())
    first = publish(proof, key=key)
    assert first == publish(proof, key=key)
    call(path + "/versions", dict(expected_revision=revision, hash=proof["hash"],
         validation_id=proof["validation_id"], comment="changed"), agent, key=key,
         error="IDEMPOTENCY_CONFLICT")
    call(path, dict(name="Rename", description="", favorite=True, active_version=first["id"],
                    expected_revision=revision), method="PATCH")
    events = call("settings")["events"]
    assert any(
        e["actor"] == "operator" and e["operation"] == "PATCH /api/v1/strategies/" + created["id"]
        for e in events
    ), events
    time.sleep(1)
    save(dict(template, source=template["source"] + "\n# v2"))
    publish(proof, error="STALE_REVISION")
    second = publish(validate())
    assert first["source_hash"] != second["source_hash"]
    assert call(path)["active_version"] == first["id"]
    assert call(path + "/versions/" + first["id"])["source"] == template["source"]
    assert len(call(path + "/versions")["items"]) == 2
    clone = call(path + "/duplicate", dict(expected_revision=revision, name="Clone",
                 version_id=first["id"]), agent)
    copy = "strategies/" + clone["id"]
    assert copy != path and call(copy)["draft"] == template
    assert call(copy)["parent_version"] == first["id"]
    call(copy, {"expected_revision": 1}, method="DELETE")
    assert call(copy)["archived"] == 1
    call(copy + "/draft", dict(template, expected_revision=1), edit, "PATCH", error="ARCHIVED")

    def draft(code):
        return dict(template, source="from sdk import Strategy\nclass Plan(Strategy):\n    def on_bar(self, ctx, bar):\n        " + code)

    time.sleep(1)
    for code, category in [("import socket", "IMPORT"), ("open('/data/db/app.sqlite3')", "EXCEPTION"),
                           ("print('x'*40000)", "OUTPUT"), ("x='a'*200000000", "MEMORY"),
                           ("while True: pass", "TIMEOUT")]:
        save(draft(code))
        report = validate()
        assert report["diagnostics"][0]["category"] == category, report
        print(category, report["duration_ms"], "ms")
        assert call("health")["ready"]
    with ThreadPoolExecutor() as pool:
        pending = pool.submit(validate, "STALE_REVISION")
        time.sleep(0.4)
        save(template)
        assert call("health")["ready"]
        pending.result()
    assert call(path)["validation"] is None
    save(dict(template, parameters={"size": 1}))
    manifest_report = validate()
    assert manifest_report["diagnostics"][0]["category"] == "MANIFEST"
    assert manifest_report["diagnostics"][0]["field"] == "parameters.size"
    save(draft("return [1]"))
    assert validate()["diagnostics"][0]["category"] == "INTENT"
    save(template)
    assert validate()["valid"]
    assert any(e["reason"] == "SCOPE_DENIED" for e in call("settings")["events"])
    return path, second["id"]


if __name__ == "__main__":
    server = start()
    try:
        path, version = verify()
    finally:
        server.terminate()
        server.wait(timeout=10)
    root = Path("/data/strategies") / path.split("/")[-1]
    orphan = root / str(uuid4())
    orphan.mkdir()
    (orphan / "strategy.py").write_text("pending")
    (root / version / "strategy.py").write_text("modified")
    server = start()
    try:
        assert not orphan.exists()
        call(path + "/versions/" + version, error="SOURCE_INTEGRITY")
        assert call(path)["active_version"] != version
        print("PASS phase 2 REST, limits, revision, integrity, recovery")
    finally:
        server.terminate()
        server.wait(timeout=10)
