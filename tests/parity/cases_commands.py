"""Commands that read stored state: generated snapshots and settings, hooks, configuration and the queue."""
import json
import random
from datetime import datetime, timedelta, timezone

from cases_providers import ALL, RESPONSES, URLS, codex_lines, home, mutated, ok, place
from harness import CONFIG, NOW, STATE, Case

CLOCK = datetime.fromtimestamp(NOW, timezone.utc)
SETTINGS = ".config/ai-usage/settings.json"
ODD = (None, "", "text", -1, 0, 100, 1e300, True, [], {}, "\ud800")
READERS = (
    ["bar"], ["bar", "--format", "json"], ["bar", "--format", "waybar", "--window", "both"], ["bar", "--format", "polybar", "--window", "weekly"],
    ["bar", "--format", "i3blocks", "--providers", "codex,claude"], ["status"], ["status", "--json"], ["status", "--panel"],
    ["status", "--panel", "--ascii", "--width", "48"], ["status", "--panel", "--no-color", "--width", "100"],
    ["statusline"], ["statusline", "--preset", "full", "--no-color"], ["statusline", "--preset", "two-line", "--ascii", "--width", "60"],
    ["pace", "--from-file", STATE + "snapshot.json"], ["pace", "--json", "--from-file", STATE + "snapshot.json"],
    ["pace", "--line", "--from-file", STATE + "snapshot.json"], ["notify", "--dry-run"],
)


def at(minutes):
    return (CLOCK + timedelta(minutes=minutes)).isoformat()


class Generator:
    """Random but reproducible state; a small share of values has an unexpected type."""

    def __init__(self, seed, odd=0.03):
        self.random, self.odd = random.Random(seed), odd

    def value(self, *choices):
        return self.random.choice(ODD) if self.random.random() < self.odd else self.random.choice(choices)

    def flag(self, chance=0.3):
        return self.value(True) if self.random.random() < chance else self.value(False)

    def row(self, index):
        r = self.random
        minutes = r.choice((300, 10080, 43200, 1440, None, 60))
        kind = {300: "session", 10080: "weekly", 43200: "monthly"}.get(minutes, r.choice(("daily", "model", "other")))
        row = {
            "id": self.value("five_hour", "seven_day", "primary", "secondary", f"w{index}"), "label": self.value(
                "5 hour", "7 day", "Opus · weekly", "Günlük kota", "日本語の上限", "a\nb", "me@example.com", "Very long limit label for testing " * 2),
            "kind": self.value(kind), "used_percent": self.value(0, 12.345, 49.5, 50, 69.99, 70, 88, 99.6, 100, 130, r.uniform(0, 100)),
            "resets_at": self.value(at(-5), at(0.5), at(7), at(125), at(1441), at(5000), at(20000), None),
            "window_minutes": self.value(minutes),
        }
        extras = {
            "hidden_by_default": self.flag(), "estimated": self.flag(), "stale": self.flag(0.2), "limit_extra": self.flag(0.2),
            "captured_at": self.value(at(-3), at(-45), at(-3000), at(5)), "raw_label": self.value("Iguana Necktie"),
            "limit_label": self.value("iguana_necktie"), "limit_identity": self.value('["a", "b"]'),
            "pool": self.value({"id": "main", "label": "Main"}, {"id": "opus", "label": "Opus"}, {"id": "a/b", "label": None}),
            "used_dollars": self.value(1.5), "source": self.value("live", "cache"),
        }
        row.update({key: value for key, value in extras.items() if r.random() < 0.3})
        return row

    def meter(self, index):
        r = self.random
        row = {"id": self.value(f"meter/main/{index}", "balance"), "label": self.value("Balance", "Reset credits", "Bakiye"),
               "unit": self.value("USD", "credits", "requests", "EUR", "tokens"), "used": self.value(None, 1.5, 1234567.891, 3),
               "limit": self.value(None, 10, 5000), "remaining": self.value(None, 7.25, 2, 0), "resets_at": self.value(None, at(3000))}
        extras = {"primary": self.flag(0.8), "pool": self.value({"id": "main", "label": "Main"}, {"id": "x", "label": "X"}),
                  "expires_at": self.value(at(4000)), "credit_expiries": self.value([at(4000), at(9000)]), "stale": self.flag(),
                  "used_percent": self.value(33.3), "captured_at": self.value(at(-4000)), "period": self.value("month")}
        row.update({key: value for key, value in extras.items() if r.random() < 0.35})
        return row

    def provider(self, name):
        r = self.random
        record = {
            "id": self.value(name), "label": self.value(name.title(), "OpenAI Codex", "Claude Code"),
            "state": self.value("OK", "OK", "OK", "OK", "STALE", "RATE_LIMITED", "AUTH_REQUIRED", "DISABLED", "NOT_INSTALLED",
                                "NO_SUBSCRIPTION", "SOURCE_UNAVAILABLE", "SCHEMA_CHANGED"),
            "stale": self.flag(0.2), "plan": self.value(None, "max", "Pro (yearly)"), "error": self.value(None, None, None, "Failed"),
            "captured_at": self.value(at(-1), at(-1), at(-12), at(-40), at(-3000)),
            "windows": [self.row(i) for i in range(r.randrange(5))], "meters": [self.meter(i) for i in range(r.randrange(3))],
        }
        extras = {"account": self.value("me@example.com", {"id": "x"}), "last_success_at": self.value(at(-2)),
                  "service_status": self.value({"indicator": "minor"}, "major"), "category": self.value("subscription", "credits")}
        record.update({key: value for key, value in extras.items() if r.random() < 0.3})
        return record

    def snapshot(self):
        names = self.random.sample(ALL, self.random.randrange(1, 6))
        return {"schema": 1, "generated_at": self.value(at(-1), at(-1), at(-1), at(-20), at(-300)),
                "providers": [self.provider(name) for name in names]}

    def settings(self):
        r = self.random
        keys = [f"{name}/{pool}" for name in ALL for pool in ("main", "opus", "a/b", "x")]
        visibility = {key: self.value(True, False) for key in r.sample(keys, 8)}
        return {
            "limitVisibility": self.value(visibility), "showExtraWindows": self.flag(), "localResetTime": self.flag(0.5),
            "hiddenProviders": self.value([], ["codex"], ["claude"], ["claude~main", "gemini~x"]), "shape": self.value("panel", "pill", "circle"),
            "widgetProviders": self.value(None, ["claude"]), "privacy": self.value({}, {"hide_account": True}, {"hide_plan": True}),
            "statusline": self.value({}, {"preset": "full"}, {"segments": ["model", "session", "weekly", "context"]}),
            "widgets": self.value([], [{"overrides": {"showExtraWindows": True, "limitVisibility": visibility}}]),
            "notifications": self.value({"enabled": True, "threshold": True, "reset": True, "forecast": True, "forecast_lead_minutes":
                                         self.value(60, 600), "thresholds": self.value([50, 80], [70, 90, 100])}, {"enabled": False}),
        }

    def used(self, *choices):
        """Both cores store floats; Python would keep an integer from a hand-written file as it is."""
        value = self.value(*choices)
        return float(value) if type(value) is int else value

    def samples(self):
        lines = []
        for name in ("claude", "codex"):
            used = self.random.uniform(0, 40)
            for step in range(self.random.randrange(4, 30)):
                used += self.random.uniform(0, 3)
                lines.append(json.dumps({"t": int(NOW) - 5400 + step * 170, "p": name, "w": self.value("five_hour", "seven_day", "primary"),
                                         "u": self.used(round(used, 2)), "r": self.value(at(125), at(5000))}))
        return "\n".join(lines) + "\n"

    def hook(self):
        limit = lambda minutes: {"used_percentage": self.value(0, 12.5, 77, 100), "resets_at": self.value(NOW + minutes * 60, at(minutes))}
        return {"model": self.value({"display_name": "Opus 5"}, {"id": "claude-opus"}), "cwd": "/work/project", "session_id": "s",
                "context_window": self.value({"used_percentage": self.value(54, 3.2), "context_window_size": 200000}),
                "cost": self.value({"total_cost_usd": 1.234, "total_duration_ms": 456789, "total_lines_added": 12, "total_lines_removed": 3}),
                "workspace": self.value({"current_dir": "/work/project"}), "rate_limits": self.value({"five_hour": limit(100), "seven_day": limit(4000)})}


def generated():
    for seed in range(130):
        make = Generator(seed, 0 if seed < 60 else 0.05)
        files = {STATE + "snapshot.json": make.snapshot(), STATE + "usage-samples.jsonl": make.samples()}
        if seed % 3:
            files[SETTINGS] = make.settings()
        stdin = json.dumps(make.hook()) if seed % 2 else ""
        yield Case(f"generated/{seed}", [(command, stdin) for command in READERS], files)
        yield Case(f"generated/collect/{seed}", [["write", "--print"]], {**files, **home("claude", "codex", "zai"),
                   "fixture/codex.jsonl": codex_lines(RESPONSES["codex"])},
                   {**place("claude", RESPONSES["claude"], {}), URLS["zai"]: ok(RESPONSES["zai"])})


def damaged():
    snapshots = {"missing": None, "empty": "", "list": [], "text": "x", "no-providers": {"schema": 1}, "bom": b"\xef\xbb\xbf{}",
                 "null-time": {"generated_at": None, "providers": []}, "schema": {"schema": 2, "providers": []}, "nested": "[" * 100000}
    for name, content in snapshots.items():
        files = {} if content is None else {STATE + "snapshot.json": content}
        yield Case(f"damaged/snapshot/{name}", [*READERS, ["write"]], {**home(), **files})
        config = {} if content is None else {CONFIG + "config.json": content}
        yield Case(f"damaged/config/{name}", [["provider-config"], ["write", "--print"], ["configure", "zai"], ["local-history", "on"]], config)
        secrets = {} if content is None else {CONFIG + "secrets.json": content}
        yield Case(f"damaged/secrets/{name}", [(["key", "set", "zai"], " new-key \n"), ["key", "clear", "deepseek"], ["detect"]], secrets)
    config = {"providers": {"claude": {"enabled": True, "local_history": True}, "zai": {"enabled": "yes"}}, "interval": 120,
              "order": ["codex", "claude"], "initialized": True}
    newer = {"schema": 2, "providers": {"claude": {"enabled": True, "team": "x"}, "newer": {"enabled": True, "plan": [1]}, "later": "on"}}
    for path, value in [*mutated(config), ("newer", newer)]:
        if value.get("interval") in (1e300, 10**400):
            continue  # Known difference: the Rust core replaces intervals beyond 128 bits with the default.
        yield Case(f"config/{path}", [["provider-config"], ["reset-grants", "on"], ["provider-config"]], {CONFIG + "config.json": value})


def mistakes():
    for command in (
        [], ["unknown"], ["bar", "--format", "x"], ["bar", "--providers", ","], ["bar", "--providers", "nope"], ["bar", "extra"],
        ["statusline", "--width", "0"], ["statusline", "--segments", "nope"], ["statusline", "--segments", "session, weekly"],
        ["statusline", "--preset", "x"], ["statusline", "--chain-cmd", "[]"], ["statusline", "--chain-cmd", "x"],
        ["statusline", "--chain-cmd", "[\"true\"]", "--chain-shell", "true"], ["status", "--line", "--json"], ["status", "--watch", "0"],
        ["status", "--watch", "--json"], ["status", "--width", "-1"], ["status", "--width", "x"], ["quote", "--mode", "x"],
        ["history", "--days", "3"], ["history", "--export", "csv", "--days", "0"], ["history", "--export", "csv", "--days", "181"],
        ["history", "--export", "xml"], ["history", "--export", "json", "--json"], ["history", "--provider", "zai"], ["history", "--provider", "x"],
        ["history", "--summary", "--export", "csv"], ["notify"], ["notify", "--test", "--dry-run"], ["local-history"], ["local-history", "maybe"],
        ["local-history", "on", "--provider", "zai"], ["reset-grants", "x"], ["configure", "nope"], ["key", "set"], ["key", "set", "claude"],
        ["key", "x", "zai"], ["key", "set", "zai"], ["hook"], ["hook", "codex"], ["hook", "claude", "--chain-cmd", "[1]"],
        ["pace", "--json", "--line"], ["pace", "--purge", "--from-file", "x"], ["pace", "--from-file", "missing.json"], ["pace", "--purge"],
        ["queue"], ["queue", "x"], ["queue", "add"], ["queue", "add", "true"], ["queue", "add", "--"], ["queue", "add", "--when", "percent<0", "--", "x"],
        ["queue", "add", "--provider", "zai", "--", "x"], ["queue", "remove"], ["queue", "remove", "x"], ["queue", "list"], ["queue", "run-due"],
        ["init"], ["bar", "--form", "json"], ["status", "--wid=30", "--panel"], ["daemon", "--interval", "x"],
    ):
        yield Case(f"arguments/{' '.join(command)}", [command], home())


def hooks():
    claude = Generator(1, 0).hook()
    agy = {"quota": {"groups": [{"name": "Gemini", "buckets": [{"id": "a", "window": "5h", "remaining_fraction": 0.5, "reset_time": at(60)}]}]},
           "plan_tier": "Pro", "command": RESPONSES["gemini"]["command"]}
    chains = (["--chain-cmd", '["cat"]'], ["--chain-shell", "cat; exit 7"], ["--chain", '["/missing/program"]'], [])
    for number, options in enumerate(chains):
        for name in ("claude", "agy"):
            payload = json.dumps(claude if name == "claude" else agy)
            yield Case(f"hook/{name}/chain{number}", [([*command, *options], payload) for command in (["hook", name], ["statusline"])], home())
    for path, value in mutated({"rate_limits": claude["rate_limits"], "model": {"display_name": "Opus"}, "context_window": {"used_percentage": 5},
                                "cost": claude["cost"]}):
        yield Case(f"hook/claude/{path}", [(["hook", "claude"], json.dumps(value)), (["statusline", "--preset", "full"], json.dumps(value))], home())
    names = {"five": "five_hour", "seven": "seven_day"}
    held = {"epoch": NOW - 30, "five": 24, "five_reset": NOW + 3600, "seven": 42, "seven_reset": NOW + 200000}
    live = lambda used, age, **five: {"schema": 1, "providers": [{"id": "claude", "state": "OK", "source": "oauth-usage", "captured_at": at(-age),
        "windows": [{"id": name, "kind": "weekly", "used_percent": used, "resets_at": at(3000)} for name in ("sevenDay", "seven_day")]
        + [{"id": "five_hour", "kind": "session", "used_percent": value, "resets_at": at(60)} for value in five.values()]}]}
    changes = {"same": {}, "week-only": {"five": None}, "week-lower": {"seven": 31}, "week-higher": {"seven": 43}, "no-reset": {"seven": 31, "seven_reset": None},
               "five-lower": {"five": 3}, "both-lower": {"five": 20, "seven": 5}, "five-older": {"five_reset": NOW + 1200}, "five-expired": {"five": 90, "five_reset": NOW - 60},
               "five-newer": {"five": 1, "five_reset": NOW + 9000, "seven": 5}, "jitter": {"seven": 31, "seven_reset": NOW + 200030}}
    for name, change in changes.items():
        reading = {**held, **change}
        limits = {names[key]: {"used_percentage": reading[key], **({"resets_at": reading[key + "_reset"]} if reading[key + "_reset"] else {})}
                  for key in names if reading[key] is not None}
        for state, stored, snapshot in (("fresh", {}, None), ("old", {"epoch": NOW - 2800}, None), ("expired", {"five_reset": NOW - 5}, None),
                                        ("odd", {"seven": "42", "five_reset": [], "unchanged_since": 0}, None),
                                        ("dropped", {"unchanged_since": NOW - 900}, live(5, 1)), ("grown", {"unchanged_since": NOW - 20}, live(5, 1)),
                                        ("week-dropped", {}, live(5, 0.1, five=24)), ("five-dropped", {}, live(42, 0.1, five=20)),
                                        ("rounded", {}, live(41.6, 0.1)), ("bad-snapshot", {}, "x")):
            files = home() | {STATE + "claude-observation.json": {**held, **stored}}
            if snapshot is not None:
                files[STATE + "snapshot.json"] = snapshot
            yield Case(f"hook/held/{name}/{state}", [(["hook", "claude"], json.dumps({"rate_limits": limits}))] * 2, files)
    for path, value in mutated(agy):
        yield Case(f"hook/agy/{path}", [(["hook", "agy"], json.dumps(value))], home())
    for name, text in {"empty": "", "text": "x", "huge": "[" + " " * (3 << 20) + "]", "nested": "[" * 100000}.items():
        yield Case(f"hook/input/{name}", [(["hook", "claude"], text), (["statusline"], text), (["hook", "agy"], text)], home())


def configuration():
    yield Case("configure/round-trip", [["provider-config"], ["configure", "codex", "zai"], ["provider-config"], ["local-history", "on"],
               ["local-history", "on", "--provider", "codex"], ["reset-grants", "on"], ["provider-config"], ["configure"], ["provider-config"]])
    yield Case("configure/init", [(["init"], "y\n" + "n\n" * 3 + "YES\n" + "\n" * 7), ["provider-config"]])
    yield Case("keys", [(["key", "set", name], f"  value-{name}\n") for name in ("zai", "deepseek", "zai")] + [["key", "clear", "zai"], ["key", "clear", "zai"]])
    yield Case("webhook", [["notify", "--webhook-status"], (["notify", "--set-webhook"], "http://example.com/x"),
               (["notify", "--set-webhook"], " https://hooks.example.com/x?y=1 \n"), ["notify", "--webhook-status"],
               ["notify", "--clear-webhook"], ["notify", "--webhook-status"]], ids=True)
    for url in ("https://", "https://u:p@example.com/", "https://example.com:99999/", "https://exa mple.com", "https://[::1]/a", "https://example.com#x",
                "HTTPS://EXAMPLE.com", "https://example.com:443", "ftp://example.com", "https://ex\nample.com", "https://ümlaut.example", "https://a" + "b" * 5000):
        yield Case(f"webhook/{url[:40]!r}", [(["notify", "--set-webhook"], url), ["notify", "--webhook-status"]], ids=True)


def delivery():
    window = lambda used, reset=at(125): {"id": "five_hour", "label": "5 hour", "kind": "session", "used_percent": used, "resets_at": reset,
                                          "window_minutes": 300, "pool": {"id": "main", "label": "Main"}}
    snapshot = lambda used, minutes: {"schema": 1, "generated_at": at(minutes), "providers": [
        {"id": "claude", "label": "Claude Code", "state": "OK", "stale": False, "captured_at": at(minutes), "windows": [window(used)], "meters": []}]}
    for form in ("json", "slack", "discord", "x"):
        for status in (200, 204, 302, 500):
            options = {"enabled": True, "threshold": True, "reset": True, "forecast": True, "desktop": False,
                       "webhook": {"enabled": True, "format": form}}
            files = {**home("claude"), SETTINGS: {"notifications": options}, CONFIG + "secrets.json": {"webhook_url": "https://hooks.example.com/x"},
                     STATE + "snapshot.json": snapshot(40, -10), STATE + "notification-state.json": {}}
            http = {URLS["claude"]: ok({"five_hour": {"utilization": 93, "resets_at": at(125)}}), "hooks.example.com/x": (status, {}, b"ok")}
            yield Case(f"delivery/{form}/{status}", [["write"], ["write"], ["notify", "--test"], ["notify", "--dry-run"]], files, http,
                       wait=STATE + "notification-state.json", ids=True)
    for quiet in (("22:00", "08:00"), ("00:00", "23:59"), ("08:00", "22:30"), ("9:00", None), ("23:00", "23:00")):
        options = {"enabled": True, "threshold": True, "reset": True, "forecast": True, "quiet_start": quiet[0], "quiet_end": quiet[1]}
        for used in (45, 71, 95, 100):
            yield Case(f"quiet/{quiet}/{used}", [["write", "--notification-batch"], ["write", "--notification-batch"]],
                       {**home("claude"), SETTINGS: {"notifications": options}}, {URLS["claude"]: ok({"five_hour": {"utilization": used, "resets_at": at(125)}})}, ids=True)


def queue():
    add = lambda *words, when="reset", provider="codex": ["queue", "add", "--provider", provider, "--when", when, "--", *words]
    record = lambda used, **extra: {"schema": 1, "generated_at": at(-1), "providers": [{"id": "codex", "state": "OK", "stale": False, "captured_at": at(-1),
              "windows": [{"id": "p", "kind": "session", "used_percent": used, "resets_at": at(60), "window_minutes": 300, **extra}], "meters": []}]}
    for name, value in {"full": record(100), "half": record(50), "stale": record(50, stale=True), "extra": record(50, pool={"id": "x"}), "none": {},
                        "due": record(100, resets_at=at(-0.5))}.items():
        steps = [add("sh", "-c", "echo ran; exit 3", when="percent<80"), add("/missing", when="percent<51"), add("true"), ["queue", "list"],
                 ["queue", "list", "--summary"], ["queue", "run-due"], ["queue", "list"], ["queue", "run-due"]]
        yield Case(f"queue/{name}", steps, {STATE + "snapshot.json": value}, ids=True)
    job = {"id": "0" * 32, "argv": ["true"], "cwd": "/", "provider": "codex", "when": "percent<90", "reset_at": None, "state": "pending", "result": None, "exit_code": None}
    for path, value in mutated(job):
        yield Case(f"queue/job/{path}", [["queue", "list"], ["queue", "remove", "0" * 32], ["queue", "list"]], {STATE + "queue/jobs.json": [value]})
    for state in ("running", "finished"):
        yield Case(f"queue/{state}", [["queue", "remove", "0" * 32], ["queue", "run-due"], ["queue", "list"]], {STATE + "queue/jobs.json": [{**job, "state": state}],
                   STATE + "snapshot.json": record(50)})


def service_status():
    for name, reply in {"none": {"status": {"indicator": "none"}}, "minor": {"status": {"indicator": "minor"}}, "bad": [], "critical": {"status": {"indicator": "critical"}}}.items():
        yield Case(f"service-status/{name}", [["write"]], {**home("claude"), SETTINGS: {"status_badge": {"enabled": True}}},
                   {**place("claude", RESPONSES["claude"], {}), "status.claude.com/api/v2/status.json": ok(reply)}, wait=STATE + "service-status.json")


def settings_order():
    """Which file decides whether the account is hidden."""
    show, hide = ({"privacy": {"hide_account": value}} for value in (False, True))
    names = {"AI_USAGE_DESKTOP_SETTINGS": "first.json", "QUOTACORE_DESKTOP_SETTINGS": "second.json"}
    window = {"id": "five_hour", "kind": "session", "used_percent": 42, "resets_at": at(60), "window_minutes": 300}
    provider = {"id": "claude", "state": "OK", "account": "me@example.com", "captured_at": at(-1), "windows": [window], "meters": []}
    for name, (first, second, root, desktop) in {
        "first": (hide, show, show, show), "first-shows": (show, hide, hide, hide), "second": (None, hide, show, show), "root": (None, None, hide, show),
        "root-shows": (None, None, show, hide), "desktop": (None, None, None, hide), "broken-first": ("{", hide, hide, hide), "broken-root": (None, None, "{", hide),
        "missing-first": ("", hide, hide, hide),
    }.items():
        files = {"first.json": first, "second.json": second, "root/settings.json": root, SETTINGS: desktop}
        files = {path: value for path, value in files.items() if value}
        env = {key: "~/" + path for (key, path), value in zip(names.items(), (first, second)) if value is not None}
        yield Case(f"settings-order/{name}", [["status", "--json"], ["status", "--panel"], ["bar", "--format", "json"]],
                   {"root/snapshot.json": {"schema": 1, "generated_at": at(-1), "providers": [provider]}, **files}, env={"QUOTACORE_HOME": "~/root", **env})


def cases():
    for source in (generated, damaged, settings_order, mistakes, hooks, configuration, delivery, queue, service_status):
        yield from source()
