"""Compare desktop notifications on a private bus: dbus-run-session python3 tests/parity/desktop.py <binary>.

Needs PyGObject. A stand-in notification service records what each core sends; nothing is shown.
"""
import json
import os
import subprocess
import sys
import tempfile
import threading
from pathlib import Path

from gi.repository import Gio, GLib

sys.path.insert(0, str(Path(__file__).parent))
from cases_commands import at
from harness import NOW, REPO

INTERFACE = """<node><interface name="org.freedesktop.Notifications"><method name="Notify">
<arg type="s" direction="in"/><arg type="u" direction="in"/><arg type="s" direction="in"/><arg type="s" direction="in"/>
<arg type="s" direction="in"/><arg type="as" direction="in"/><arg type="a{sv}" direction="in"/><arg type="i" direction="in"/>
<arg type="u" direction="out"/></method></interface></node>"""
received = []
is_refusing = False


def notify(connection, sender, path, interface, method, arguments, invocation):
    received.append(arguments.unpack())
    if is_refusing:
        invocation.return_dbus_error("org.freedesktop.DBus.Error.Failed", "refused")
    else:
        invocation.return_value(GLib.Variant("(u)", (1,)))


def main(binary):

    global is_refusing
    bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
    event = lambda **changes: {"provider": "OpenAI <Codex> & \"co\"", "window": "5-hour · günlük", "used_percent": 91.5, "resets_at": at(60),
                               "kind": "threshold", "level": 90, **changes}
    events = [event(), event(kind="forecast"), event(kind="reset"), event(level=100, used_percent=100), event(window="x" * 70000)]
    for number, item in enumerate(events):
        item["_id"] = str(number)
    pending = {item["_id"]: {"event": {key: value for key, value in item.items() if key != "_id"}, "channels": ["desktop"]} for item in events}
    settings = {"notifications": {"enabled": True, "threshold": True, "reset": True, "forecast": True}}
    runs = [(["notify", "--test", "--desktop-only"], ""), (["notify", "--deliver", "--report"], json.dumps(events))]
    results = {}
    loop = GLib.MainLoop()

    def compare():
        global is_refusing
        for name, command in {"python": [sys.executable, "-m", "quotacore"], "rust": [binary]}.items():
            results[name] = []
            for service in ("missing", "working", "refusing"):
                is_refusing = service == "refusing"
                if service == "working":
                    owner = Gio.bus_own_name_on_connection(bus, "org.freedesktop.Notifications", Gio.BusNameOwnerFlags.NONE, None, None)
                    bus.call_sync("org.freedesktop.DBus", "/", "org.freedesktop.DBus", "GetId", None, None, 0, -1, None)
                for arguments, stdin in runs:
                    with tempfile.TemporaryDirectory() as home:
                        Path(home, "settings.json").write_text(json.dumps(settings))
                        Path(home, "notification-state.json").write_text(json.dumps({"_pending": pending}))
                        env = {"HOME": home, "QUOTACORE_HOME": home, "PATH": "/usr/bin:/bin", "LANG": "C.UTF-8", "QUOTACORE_TEST_NOW": repr(NOW),
                               "QUOTACORE_TEST_HTTP": "http://127.0.0.1:9", "PYTHONPATH": f"{REPO / 'tests/parity/shim'}:{REPO}",
                               "DBUS_SESSION_BUS_ADDRESS": os.environ["DBUS_SESSION_BUS_ADDRESS"], "PYTHONDONTWRITEBYTECODE": "1"}
                        done = subprocess.run([*command, *arguments], input=stdin.encode(), capture_output=True, env=env, timeout=60)
                        state = Path(home, "notification-state.json").read_text()
                    results[name].append((service, arguments[1], done.returncode, done.stdout.decode(), list(received), state))
                    received.clear()
            Gio.bus_unown_name(owner)
        loop.quit()

    bus.register_object("/org/freedesktop/Notifications", Gio.DBusNodeInfo.new_for_xml(INTERFACE).interfaces[0], notify, None, None)
    threading.Thread(target=compare).start()
    loop.run()
    is_equal = results["python"] == results["rust"]
    # Equal silence is no match: a working service gets the test message and every event.
    for name, runs in results.items():
        counts = [len(run[4]) for run in runs if run[0] == "working"]
        if counts != [1, len(events)]:
            print(f"DIFF {name} sent {counts} notifications to a working service, expected {[1, len(events)]}")
            is_equal = False
    for old, new in zip(results["python"], results["rust"]):
        print("match" if old == new else f"DIFF\n  python: {str(old)[:900]}\n  rust:   {str(new)[:900]}", old[0], old[1], f"exit {new[2]}, {len(new[4])} notifications")
    return 0 if is_equal else 1


if __name__ == "__main__":
    sys.exit(main(str(Path(sys.argv[1]).resolve())))
