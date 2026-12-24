"""Provider responses: the documented one, HTTP failures and every single-field mutation of each."""
import json
from copy import deepcopy

from harness import CONFIG, MTIME, NOW, REPO, STATE, Case

FIXTURES = REPO / "tests/fixtures/providers"
RESPONSES = json.loads((FIXTURES / "responses.json").read_text(encoding="utf-8"))
ALL = ("claude", "codex", "gemini", "copilot", "openrouter", "deepseek", "jetbrains", "zai", "moonshot", "siliconflow",
       "openai_admin", "anthropic_admin")
KEYED = ("openrouter", "deepseek", "zai", "moonshot", "siliconflow", "openai_admin", "anthropic_admin")
URLS = {
    "claude": "api.anthropic.com/api/oauth/usage",
    "copilot": "api.github.com/copilot_internal/user",
    "deepseek": "api.deepseek.com/user/balance",
    "zai": "api.z.ai/api/monitor/usage/quota/limit",
    "moonshot": "api.moonshot.ai/v1/users/me/balance",
    "siliconflow": "api.siliconflow.cn/v1/user/info",
    "openai_admin": "api.openai.com/v1/organization/costs",
    "anthropic_admin": "api.anthropic.com/v1/organizations/cost_report",
}
KEY, CREDITS = "openrouter.ai/api/v1/key", "openrouter.ai/api/v1/credits"
JETBRAINS = ".config/JetBrains/IdeaIC2029.3/options/AIAssistantQuotaManager2.xml"
MUTATIONS = (None, "", "text", -1, 0, 1.5, 100, 1e300, 10**400, True, [], {}, [None], "\ud800", "12.5", " 7 ", "nan")
REMOVED = object()


def enabled(*ids, **extra):
    return {"providers": {name: {"enabled": name in ids, **extra.get(name, {})} for name in ALL}}


def ok(payload):
    return 200, {"Content-Type": "application/json"}, payload


def home(*ids, **extra):
    return {
        CONFIG + "config.json": enabled(*ids, **extra),
        CONFIG + "secrets.json": {name: f"fixture-{name}" for name in KEYED},
        ".claude/.credentials.json": {"claudeAiOauth": {"accessToken": "fixture-token", "subscriptionType": "max",
                                                        "expiresAt": int(NOW * 1000) + 5000}},
        JETBRAINS: (FIXTURES / "jetbrains.xml").read_bytes(),
    }


def codex_lines(limits, usage=None):
    lines = [{"id": 1, "result": {}}, {"id": 2, "result": limits}, {"id": 3, "result": usage or {}}]
    return "".join(json.dumps(line) + "\n" for line in lines)


def place(provider, payload, case_files):
    """The HTTP replies for a payload; providers without HTTP get fixture files instead."""
    if provider == "codex":
        case_files["fixture/codex.jsonl"] = codex_lines(payload)
    elif provider == "gemini":
        case_files[STATE + "gemini-kota.json"] = payload
    elif provider == "claude":
        return {URLS["claude"]: ok(payload["usage"])}
    elif provider == "openrouter":
        return {KEY: ok(payload["key"]), CREDITS: ok(payload["credits"])}
    else:
        return {URLS[provider]: ok(payload)}
    return {}


def paths(value, prefix=()):
    if prefix:
        yield prefix
    items = value.items() if isinstance(value, dict) else enumerate(value) if isinstance(value, list) else ()
    for key, item in items:
        yield from paths(item, (*prefix, key))


def mutate(value, path, replacement):
    result = deepcopy(value)
    parent = result
    for key in path[:-1]:
        parent = parent[key]
    if replacement is REMOVED:
        del parent[path[-1]]
    else:
        parent[path[-1]] = replacement
    return result


def read(name, provider, payload, **options):
    files = {**home(provider), **options.pop("files", {})}
    http = place(provider, payload, files)
    return Case(name, [["write", "--print"]], files, {**http, **options.pop("http", {})}, **options)


def payloads():
    yield from ((name, payload) for name, payload in RESPONSES.items() if name != "jetbrains")
    reset = "2030-01-03T00:00:00Z"
    limit = {"kind": "weekly_scoped", "group": "weekly", "percent": 41, "severity": "normal", "resets_at": reset,
             "scope": {"model": {"id": "opus-5", "display_name": "Opus 5"}, "surface": None}, "is_active": True}
    yield "claude", {"usage": {
        "five_hour": {"utilization": 12, "resets_at": reset}, "seven_day_opus": {"utilization": 3, "resets_at": reset},
        "five_hour_haiku": {"utilization": 4}, "iguana": {"utilization": 9.5, "resets_at": 1893800000},
        "limits": [limit, {**limit, "kind": "session", "group": "session", "scope": None}],
        "extra_usage": {"is_enabled": True, "monthly_limit": 5000, "used_credits": 1234.0, "utilization": 24.7, "currency": "EUR"},
        "spend": {"used": {"amount_minor": 1234, "currency": "EUR", "exponent": 2}, "limit": {"amount_minor": 5000, "currency": "EUR",
                  "exponent": 2}, "percent": 24, "enabled": True},
    }}
    yield "codex", {**RESPONSES["codex"], "rateLimitResetCredits": {"availableCount": 2, "credits": [
        {"id": "a", "status": "available", "expiresAt": 1893800000}, {"id": "b", "status": "used", "expiresAt": 1893800001}]},
        "rateLimits": {**RESPONSES["codex"]["rateLimits"], "credits": {"hasCredits": True, "unlimited": False, "balance": "12.50"}}}
    yield "gemini", {**RESPONSES["gemini"], "checked_at": NOW - 60}
    yield "gemini", {"checked_at": NOW - 90, "plan": "Pro", "windows": [
        {"id": "a", "label": "Gemini Pro · 5h", "used_percent": 12.5, "resets_at": reset, "window_minutes": 300},
        {"id": "b", "label": "Claude · weekly", "remaining_fraction": 0.25, "reset_time": reset, "window": "weekly"}]}
    yield "copilot", {"copilotPlan": "pro", "quotaResetDate": "2030-02-01", "quotaSnapshots": {
        "chat": {"entitlement": 50, "remaining": 20, "percentRemaining": 40}}}
    yield "openai_admin", {**RESPONSES["openai_admin"], "has_more": True, "next_page": "page two/&="}
    yield "anthropic_admin", {**RESPONSES["anthropic_admin"], "has_more": True, "next_page": "p2"}


def failures():
    body = {"error": "fixture"}
    for provider in (*URLS, "openrouter"):
        url = KEY if provider == "openrouter" else URLS[provider]
        for name, reply in {
            "401": (401, {}, body), "403": (403, {}, body), "404": (404, {}, body), "500": (500, {}, body),
            "302": (302, {"Location": "/elsewhere"}, body), "429": (429, {}, body),
            "429-seconds": (429, {"Retry-After": "120"}, body), "429-huge": (429, {"Retry-After": "99999999999"}, body),
            "429-date": (429, {"Retry-After": "Mon, 31 Dec 2029 22:05:00 GMT"}, body),
            "204": (204, {}, b""), "empty": (200, {}, b""), "html": (200, {}, b"<html>"), "bom": (200, {}, b"\xef\xbb\xbf{}"),
            "invalid-utf8": (200, {}, b'{"a":"\xff"}'), "huge": (200, {}, b" " * (1024 * 1024) + b"{}"),
            "short": (200, {"Content-Length": "50"}, b"{}"), "nested": (200, {}, b"[" * 100000), "nan": (200, {}, b"NaN"),
        }.items():
            previous = {STATE + "snapshot.json": {"schema": 1, "providers": [
                {"id": provider, "label": "Old", "state": "OK", "stale": False, "captured_at": "2029-12-31T21:00:00+00:00",
                 "windows": [{"id": "w", "label": "5 hour", "kind": "session", "used_percent": 20, "resets_at": None}], "meters": []}]}}
            yield Case(f"failure/{provider}/{name}", [["write", "--print"], ["write", "--print"]],
                       {**home(provider), **previous}, {url: reply})


def programs():
    codex = "fixture/codex.jsonl"
    error = lambda code: json.dumps({"id": 2, "error": {"code": code, "message": "secret detail"}}) + "\n"
    usage = {"dailyUsageBuckets": [{"startDate": "2029-12-30", "tokens": 1200}, {"startDate": "2029-12-31", "tokens": 34}],
             "summary": {"lifetimeTokens": 99999, "peakDailyTokens": 5000, "currentStreakDays": 3, "longestStreakDays": 9}}
    limits = RESPONSES["codex"]
    for name, text in {
        "history": codex_lines(limits, usage), "reversed": "".join(reversed(codex_lines(limits, usage).splitlines(True))),
        "unauthorized": error(401), "limited": error(429), "error": error(-32603), "garbage": "garbage\n" + codex_lines(limits),
        "only-garbage": "garbage\n", "notification": '{"method":"x","id":2}\n' + codex_lines(limits), "usage-error":
        json.dumps({"id": 2, "result": limits}) + "\n" + error(1).replace('"id": 2', '"id": 3'), "bad-result": '{"id":2,"result":[]}\n',
    }.items():
        yield Case(f"codex/{name}", [["write", "--print"]], {**home("codex"), codex: text})
    for path, usage_value in mutated(usage):
        yield Case(f"codex/usage/{path}", [["write", "--print"]], {**home("codex"), codex: codex_lines(limits, usage_value)})
    for name, xml in {"missing": None, "broken": b"<application", "empty": b"<application/>"}.items():
        files = {**home("jetbrains")}
        files.pop(JETBRAINS) if xml is None else files.update({JETBRAINS: xml})
        yield Case(f"jetbrains/{name}", [["write", "--print"]], files)
    yield Case("jetbrains/ok", [["write", "--print"]], home("jetbrains"))
    agy = RESPONSES["gemini"]
    for name, payload in {"ok": agy, "text": "Not logged in", "empty": "", "list": []}.items():
        yield Case(f"agy/{name}", [["refresh-gemini"], ["write", "--print"]], {**home("gemini"), "fixture/agy.json": payload})
    for program, provider in {"gh": "copilot", "codex": "codex", "claude": "claude"}.items():
        others = tuple(name for name in ("claude", "gh", "codex", "agy") if name != program)
        yield Case(f"missing/{program}", [["write", "--print"], ["detect"]], home(provider), programs=others)
    observation = {"epoch": NOW - 30, "five": 55, "five_reset": NOW + 900, "seven": 12.5, "seven_reset": "2030-01-05T00:00:00Z"}
    for path, value in mutated(observation):
        files = {**home("claude"), STATE + "claude-observation.json": value}
        files.pop(".claude/.credentials.json")
        yield Case(f"claude/observation/{path}", [["write", "--print"]], files)
    for path, value in mutated({"claudeAiOauth": {"accessToken": "t", "expiresAt": NOW * 1000 + 9000, "subscriptionType": "pro"}}):
        files = {**home("claude"), ".claude/.credentials.json": value}
        yield Case(f"claude/credentials/{path}", [["write", "--print"]], files, place("claude", RESPONSES["claude"], {}))
    grants = home("claude", claude={"reset_grants": True})
    yield Case("claude/grants", [["write", "--print"]] * 2, grants, place("claude", RESPONSES["claude"], {}))


def mutated(value):
    yield "none", value
    for path in paths(value):
        for index, replacement in enumerate((*MUTATIONS, REMOVED)):
            yield f"{'.'.join(map(str, path))}={index}", mutate(value, path, replacement)


def cases():
    for number, (provider, payload) in enumerate(payloads()):
        for path, value in mutated(payload):
            if provider == "claude" and not isinstance(value.get("usage", 0), (dict, list)) and "usage" not in value:
                continue
            if provider == "openrouter" and not {"key", "credits"} <= value.keys():
                continue
            yield read(f"response/{provider}{number}/{path}", provider, value)
    yield from failures()
    yield from programs()
    everything = {**home(*ALL)}
    http = {}
    for provider, payload in RESPONSES.items():
        if provider != "jetbrains":
            http.update(place(provider, payload, everything))
    for command in (["write", "--print"], ["snapshot"], ["doctor", "--live"], ["doctor"]):
        yield Case(f"all/{command[0]}{len(command)}", [command], everything, http,
                   known="runtime fields" if command[0] == "doctor" else None)
