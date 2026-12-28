"""Local logs and stored quota history."""
import json
import sqlite3
import sys
import tempfile
from pathlib import Path

from cases_commands import SETTINGS, Generator, at
from cases_providers import home, mutated, codex_lines, RESPONSES, place
from harness import NOW, REPO, STATE, Case

PROJECT = ".claude/projects/-work-project/"
GEMINI = ".gemini/antigravity-cli/conversations/"


def claude_entry(minutes=-60, **changes):
    usage = {"input_tokens": 100, "output_tokens": 2000, "cache_read_input_tokens": 50000, "cache_creation_input_tokens": 900,
             "cache_creation": {"ephemeral_5m_input_tokens": 600, "ephemeral_1h_input_tokens": 300}}
    entry = {"type": "assistant", "timestamp": at(minutes), "requestId": "r1", "cwd": "/work/project",
             "message": {"id": "m1", "model": "claude-opus-4-5-20251101", "usage": usage}}
    return {**entry, **changes}


def lines(*entries):
    return "".join(json.dumps(entry) + "\n" for entry in entries)


def claude():
    commands = [["history"], ["history", "--json"], ["history", "--provider", "claude"], ["write", "--print"]]
    for path, value in mutated(claude_entry()):
        yield Case(f"claude-history/{path}", [["history", "--json"]], {PROJECT + "a.jsonl": lines(value)})
    models = ("claude-opus-4-1", "claude-opus-5-5", "claude-opus-4-20250514", "claude-sonnet-4-5", "claude-sonnet-5", "claude-haiku-4-5", "claude-fable-5-1",
              "claude-3-5-haiku-20241022", "claude-3-opus", "claude-3-5-sonnet", "gpt-5", "/home/secret/model", "<synthetic>", "me@example.com", "claude-opus-6")
    entries = []
    for index, model in enumerate(models):
        for day in range(4):
            entry = claude_entry(-60 - 1440 * day * 7 - index * 97, requestId=f"r{index}-{day}")
            entry["message"] = {**entry["message"], "id": f"m{index}", "model": model}
            entry["message"]["usage"] = {**entry["message"]["usage"], "output_tokens": 317 * (index + 1), **({"speed": "fast"} if day == 1 else {})}
            entries.append(entry)
    settings = home("claude", claude={"local_history": True})
    yield Case("claude-history/models", commands, {**settings, PROJECT + "a.jsonl": lines(*entries), PROJECT + "sub/b.jsonl": lines(*entries[:9]),
               ".claude/projects/.hidden/c.jsonl": lines(claude_entry())}, place("claude", RESPONSES["claude"], {}))
    yield Case("claude-history/empty", commands, settings, place("claude", RESPONSES["claude"], {}))
    yield Case("claude-history/garbage", commands, {PROJECT + "a.jsonl": b'{"usage"\n\xff"usage"\n' + lines(claude_entry()).encode() + b'"usage"' + b"x" * (9 << 20) + b"\n"})
    # Clock changes in the test time zone.
    for hour in range(0, 5):
        entry = claude_entry()
        entry["timestamp"] = f"2029-10-28T0{hour}:30:00"
        yield Case(f"claude-history/dst/{hour}", [["history", "--json"]], {PROJECT + "a.jsonl": lines(claude_entry(), {**entry, "requestId": "x"})})


def database(rows, steps):
    with tempfile.TemporaryDirectory() as folder:
        path = Path(folder) / "a.db"
        connection = sqlite3.connect(path)
        connection.execute("CREATE TABLE gen_metadata (idx INTEGER PRIMARY KEY, data BLOB)")
        connection.execute("CREATE TABLE steps (idx INTEGER PRIMARY KEY, metadata BLOB)")
        connection.executemany("INSERT INTO gen_metadata VALUES (?, ?)", list(enumerate(rows, 1)))
        connection.executemany("INSERT INTO steps VALUES (?, ?)", list(steps.items()))
        connection.commit()
        connection.close()
        return path.read_bytes()


def gemini():
    sys.path.insert(0, str(REPO))
    sys.path.insert(0, str(REPO / "tests"))
    from test_gemini_history import gen_blob, step_blob
    good = dict(inp=100, out=20, read=10, write=30)
    seconds = lambda hours: int(NOW - hours * 3600)
    blob = gen_blob([1], thinking=7, **good)
    variants = {
        "ok": ([blob, gen_blob([2, 3], packed=False, **good)], {1: step_blob(seconds(1)), 2: step_blob(seconds(30)), 3: step_blob(seconds(300))}),
        "undated": ([blob, gen_blob([9], **good)], {1: step_blob(), 9: step_blob(seconds(5))}),
        "huge-time": ([blob], {1: step_blob(2**64 - 1)}), "future": ([blob, gen_blob([], **good)], {1: step_blob(seconds(-5))}),
        "huge-count": ([gen_blob([1], inp=2**62)], {1: step_blob(seconds(1))}), "null": ([None, b"", "text", 5, blob], {1: step_blob(seconds(1))}),
        "no-rows": ([], {}),
    }
    for cut in range(0, len(blob), 2):
        variants[f"cut{cut}"] = ([blob[:cut], blob], {1: step_blob(seconds(1))})
    for index in range(0, len(blob)):
        variants[f"flip{index}"] = ([blob[:index] + bytes([blob[index] ^ 0x55]) + blob[index + 1:]], {1: step_blob(seconds(1))})
    for name, (rows, steps) in variants.items():
        yield Case(f"gemini-history/{name}", [["history", "--provider", "gemini", "--json"], ["history", "--provider", "gemini"]], {GEMINI + "a.db": database(rows, steps)})
    settings = home("gemini", gemini={"local_history": True})
    yield Case("gemini-history/collect", [["write", "--print"], ["write", "--print"]], {**settings, STATE + "gemini-kota.json": RESPONSES["gemini"],
               GEMINI + "a.db": database(*variants["ok"]), GEMINI + "b.db": b"not a database", GEMINI + "c.db": b""})


def codex():
    event = lambda minutes, total, last: {"timestamp": at(minutes), "type": "event_msg", "payload": {"type": "token_count", "info": {
        "total_token_usage": {"total_tokens": total}, "last_token_usage": {"total_tokens": last}}}}
    meta = {"timestamp": at(-300), "type": "session_meta", "payload": {"source": "cli"}}
    settings = {**home("codex", codex={"local_history": True}), "fixture/codex.jsonl": codex_lines(RESPONSES["codex"])}
    commands = [["write", "--print"], ["write", "--print"]]
    path = ".codex/sessions/2029/12/31/rollout-2029-12-31T10-00-00-0000.jsonl"
    whole = [meta, event(-200, 50, 50), event(-190, 50, 50), event(-100, 90, 40), event(-90, 20, 20), event(-3000, 25, 5), event(5, 100, 1)]
    yield Case("codex-history/ok", commands, {**settings, path: lines(*whole)})
    yield Case("codex-history/exec", commands, {**settings, path: lines({**meta, "payload": {"source": "exec"}}, *whole[1:])})
    yield Case("codex-history/archive", commands, {**settings, path: lines(*whole), path.replace("sessions/2029/12/31", "archived_sessions"): lines(*whole, event(-10, 200, 100))})
    yield Case("codex-history/home", commands, {**settings, "other/" + path[7:]: lines(*whole)}, env={"CODEX_HOME": "~/other"})
    for name in ("rollout-exec.jsonl", "rollout-interactive.jsonl"):
        yield Case(f"codex-history/{name}", commands, {**settings, ".codex/sessions/" + name: (REPO / "tests/fixtures/codex-history" / name).read_bytes()})
    for name, value in mutated(event(-100, 90, 40)):
        yield Case(f"codex-history/{name}", commands[:1], {**settings, path: lines(meta, value, event(-50, 120, 30))})


def stored():
    exports = [["history", "--summary"], ["history", "--export", "csv"], ["history", "--export", "json"], ["history", "--export", "json", "--days", "7", "--provider", "codex"],
               ["history", "--export", "csv", "--out", "export.csv"], ["history", "--export", "csv", "--out", STATE + "usage-samples.jsonl"],
               ["history", "--export", "json", "--out", "missing/export.json"]]
    raw = lambda days, used: json.dumps({"t": NOW - days * 86400, "p": "claude", "w": "five_hour", "u": float(used), "r": at(100)})
    peak = lambda days, used: json.dumps({"date": at(-1440 * days)[:10], "provider": "claude", "window": "five_hour", "peak_used_percent": used, "samples_count": 1})
    rows = {"raw": [raw(0, 0), raw(2, 60)], "daily": [peak(0, 0), peak(2, 60)], "reversed": [peak(2, 60), peak(0, 0)],
            "mixed": [peak(0, 0), peak(2, 60), raw(0, 88), raw(1, 99), raw(2, 60)]}
    for name, content in rows.items():
        yield Case(f"stored/rows/{name}", exports[:4], {**home("claude"), STATE + "usage-samples.jsonl": "\n".join(content) + "\n"})
    for seed in range(40):
        make = Generator(1000 + seed, 0 if seed < 20 else 0.05)
        samples = [json.dumps({"t": NOW - make.random.uniform(0, 8.5 * 86400), "p": make.value("claude", "codex", "zai"), "w": make.value("five_hour", "seven_day"),
                               "u": make.used(round(make.random.uniform(0, 100), 3)), "r": make.value(at(100), at(-100), at(-5000)),
                               **({"account_key": "a" * 8} if make.random.random() < 0.3 else {}), **({"pool": "opus"} if make.random.random() < 0.3 else {}),
                               **({"limit": "b" * 8} if make.random.random() < 0.2 else {}), "captured": True}) for _ in range(120)]
        files = {STATE + "usage-samples.jsonl": "\n".join(samples) + "\n" + ("garbage\n" if seed % 4 == 0 else "")}
        if seed % 5 == 0:
            files[SETTINGS] = {"privacy": {"hide_account": True}}
            files[STATE + "history-export.key"] = bytes(range(32))
        yield Case(f"stored/{seed}", [*exports, ["pace", "--purge"], *exports[:2]], {**home(), **files})
        # A collection folds old samples into daily peaks.
        yield Case(f"stored/fold/{seed}", [["write"], *exports[:2], ["write"], *exports[:3]], {**home("claude"), **files}, place("claude", RESPONSES["claude"], {}))
    yield Case("stored/pace", [["pace"], ["pace", "--json"], ["pace", "--no-log"], ["pace", "--line"]], home("claude"), place("claude", RESPONSES["claude"], {}))


def cases():
    for source in (claude, gemini, codex, stored):
        yield from source()
