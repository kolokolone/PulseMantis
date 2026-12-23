import ast
import builtins
import inspect
import json
import os
import sys
from pathlib import Path
from random import Random

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import sdk


def diagnostic(category, stage, line=1, column=1):
    return dict(category=category, stage=stage, line=line, column=column)


def validate(req, replay=False):
    stage = "syntax"
    try:
        tree = ast.parse(req["source"], "strategy.py")
        stage = "imports"
        for node in ast.walk(tree):
            if isinstance(node, ast.Import) or (isinstance(node, ast.ImportFrom) and
                    (node.level or node.module != "sdk" or
                     any(a.name not in ("Strategy", "Intent", "Context") for a in node.names))):
                return diagnostic("IMPORT", stage, node.lineno, node.col_offset + 1)
        stage = "contract"
        allowed = {k: getattr(builtins, k) for k in (
            "__build_class__", "abs", "all", "any", "bool", "dict", "enumerate", "float",
            "int", "len", "list", "max", "min", "range", "round", "str", "sum", "tuple",
            "zip", "Exception", "ValueError", "isinstance", "sorted", "super", "print")}
        allowed["__import__"] = lambda name, *args: sdk if name == "sdk" else None
        env = {"__builtins__": allowed, "__name__": "strategy"}
        exec(compile(tree, "strategy.py", "exec"), env)
        cls = env.get("Plan")
        if not isinstance(cls, type) or not issubclass(cls, sdk.Strategy) or cls.on_bar is sdk.Strategy.on_bar:
            return diagnostic("CONTRACT", stage)
        plan = cls()
        state_data = {}
        if "state" in req:
            try:
                state_data = sdk.decode_state(req["state"], req["run_id"])
            except (TypeError, ValueError):
                return diagnostic("STATE", "state")
            plan.state = dict(state_data)
        intentions = []
        rng = Random(req["seed"])
        try:
            state = sdk.encode_state(plan.state, req["run_id"])
        except (TypeError, ValueError, OverflowError, RecursionError):
            return diagnostic("STATE", "contract")
        events = replay_events(req) if replay else req["events"]
        for event in events:
            name = event["callback"]
            method = getattr(plan, name)
            args = [sdk.freeze(event["data"])] if event["data"] is not None else []
            params = list(inspect.signature(method).parameters.values())
            if len(params) != 1 + len(args) or any(
                    p.kind != p.POSITIONAL_OR_KEYWORD or p.default is not p.empty for p in params):
                return diagnostic("CONTRACT", "contract", method.__code__.co_firstlineno)
            stage = name
            series = tuple((r["name"], r["instrument"], r["timeframe"], r["period"],
                            sdk.Reading(r["value"], r["timestamp_ms"], r["status"]))
                           for r in event["series"])
            ctx = sdk.Context(req["run_id"], event["now_ms"], tuple(req["instruments"]),
                              sdk.freeze(req["parameters"]), sdk.freeze(event["history"]),
                              sdk.Indicators(series), sdk.freeze(event["positions"]),
                              event["budget"], rng, not replay)
            result = method(ctx, *args)
            if result is not None:
                if not isinstance(result, list) or len(result) > 16 or not all(
                        type(i) is sdk.Intent for i in result):
                    return diagnostic("INTENT", stage, method.__code__.co_firstlineno)
                intentions.extend(vars(i) for i in result)
            try:
                state = sdk.encode_state(plan.state, req["run_id"])
            except (TypeError, ValueError, OverflowError, RecursionError):
                return diagnostic("STATE", stage)
            if replay:
                respond(req, event["seq"], dict(intentions=intentions, state=state))
                intentions = []
        if not replay:
            return dict(intentions=intentions, state=state, callbacks=len(req["events"]))
    except SyntaxError as exc:
        return diagnostic("SYNTAX", "syntax", exc.lineno or 1, max(1, exc.offset or 1))
    except MemoryError:
        return diagnostic("MEMORY", stage)
    except BaseException as exc:
        line = column = 1
        trace = exc.__traceback__
        while trace:
            if trace.tb_frame.f_code.co_filename == "strategy.py":
                line = trace.tb_lineno
                pos = list(trace.tb_frame.f_code.co_positions())[trace.tb_lasti // 2]
                column = (pos[2] or 0) + 1
            trace = trace.tb_next
        return diagnostic("EXCEPTION", stage, line, column)


def read_request():
    data = bytearray()
    while True:
        chunk = os.read(3, 65536)
        if not chunk:
            break
        data.extend(chunk)
        if len(data) > 524289:
            raise ValueError
        if b"\n" in chunk:
            break
    return json.loads(bytes(data).split(b"\n", 1)[0])


def write_reply(payload):
    remaining = memoryview(payload)
    while remaining:
        written = os.write(3, remaining)
        if not written:
            raise RuntimeError
        remaining = remaining[written:]


def respond(req, seq, result):
    reply = dict(protocol=1, run_id=req["run_id"], sdk=1, seq=seq,
                 runtime=sys.version.split()[0], result=result)
    write_reply(json.dumps(reply, allow_nan=False).encode() + b"\n")


def replay_events(req):
    respond(req, 0, "READY")
    seq = 0
    while True:
        event = read_request()
        seq += 1
        if (event["protocol"] != 1 or event["seq"] != seq or
                event["run_id"] != req["run_id"]):
            raise ValueError
        yield event
        if event["callback"] == "on_stop":
            return


if __name__ == "__main__":
    from worker.isolation import restrict
    replay = sys.argv[1:] == ["--replay"]
    restrict(replay=replay)
    req = read_request()
    if replay:
        if req.get("probe"):
            respond(req, 0, "READY")
        else:
            issue = validate(req, True)
            if issue:
                respond(req, -1, issue)
        sys.exit(0)
    result = validate(req)
    reply = dict(protocol=1, run_id=req["run_id"], sdk=1,
                 runtime=sys.version.split()[0], result=result)
    write_reply(json.dumps(reply, allow_nan=False).encode())
