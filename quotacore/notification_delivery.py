"""Desktop and webhook transports for quota notifications."""
import base64
from datetime import datetime
from http.client import HTTPException
import json
import os
import subprocess
import sys
import threading
from urllib import error, parse, request
from uuid import uuid4
from xml.sax.saxutils import escape

from .notifications import KINDS, WEBHOOK_TARGET_KEY, _quiet, acknowledge, desktop_settings, dry_run, pending_deliveries
from .paths import atomic_json, config_dir, data_path, file_lock, read_json_store, update_secrets
from .providers.common import NoRedirect, close_error

WEBHOOK_KEY = "notification_webhook"
WEBHOOK_TIMEOUT = 5
TEST_EVENT = {"provider": "AI Usage", "window": "Test quota", "used_percent": 70,
              "resets_at": None, "kind": "test"}


def valid_webhook_url(url):
    if (not isinstance(url, str) or not url or len(url) > 4096
            or any(not 33 <= ord(char) <= 126 or char in "\\#" for char in url)):
        return False
    try:
        parts = parse.urlsplit(url)
        port = parts.port
        return (bool(parts.hostname) and parts.username is None and port != 0
                and (parts.scheme == "https" or (parts.scheme == "http" and parts.hostname == "localhost")))
    except ValueError:
        return False


def _webhook_target():
    """Return the saved URL with the opaque id of the destination it belongs to."""
    try:
        data = read_json_store(config_dir() / "secrets.json")
        url = data.get(WEBHOOK_KEY)
        return url if valid_webhook_url(url) else None, data.get(WEBHOOK_TARGET_KEY)
    except (OSError, ValueError, RecursionError):
        return None, None


def saved_webhook():
    return _webhook_target()[0]


def set_webhook(url):
    if url is not None and not valid_webhook_url(url):
        return False
    try:
        def replace(values):
            # Pending alerts carry this id, so a new destination never receives the old one's alerts.
            if url is None:
                values.pop(WEBHOOK_KEY, None)
                values.pop(WEBHOOK_TARGET_KEY, None)
            elif url != values.get(WEBHOOK_KEY):
                values.update({WEBHOOK_KEY: url, WEBHOOK_TARGET_KEY: uuid4().hex})

        update_secrets(replace)
        return True
    except (OSError, ValueError, RecursionError):
        return False


def webhook_payload(event, kind):
    fields = {key: event[key] for key in ("provider", "window", "used_percent", "resets_at", "kind")}
    if event["kind"] == "threshold":
        fields["level"] = event["level"]
    if kind == "json":
        return fields
    text = (f"{fields['provider']} · {fields['window']} · {fields['used_percent']:g}%"
            f" · {fields['resets_at'] or '—'} · {fields['kind']}")
    if "level" in fields:
        text += f" {fields['level']}%"
    return {"text" if kind == "slack" else "content": text}


def send_webhook(url, kind, event):
    if not valid_webhook_url(url) or kind not in ("json", "slack", "discord"):
        return False
    complete = threading.Event()
    success = False

    def post():
        nonlocal success
        try:
            body = json.dumps(webhook_payload(event, kind), ensure_ascii=False).encode("utf-8")
            call = request.Request(url, data=body, headers={"Content-Type": "application/json"}, method="POST")
            opener = request.build_opener(request.ProxyHandler({}), NoRedirect())
            with opener.open(call, timeout=WEBHOOK_TIMEOUT) as response:
                success = 200 <= response.status < 300
        except error.HTTPError as exc:
            close_error(exc)
        except (OSError, ValueError, HTTPException):
            return
        finally:
            complete.set()

    # The socket timeout alone does not bound DNS or a slowly trickling response.
    threading.Thread(target=post, daemon=True).start()
    return complete.wait(WEBHOOK_TIMEOUT) and success


def desktop_message(event):
    kind = event["kind"]
    if kind == "test":
        return "AI Usage · Test notification", "Desktop notifications are working."
    title = f"{event['provider']} · {event['window']}"
    used = f"{event['used_percent']:g}% used."
    if kind == "threshold":
        level = event["level"]
        return title, "Limit reached." if level == 100 else f"{used} {level}% threshold crossed."
    if kind == "forecast":
        return title, "Usage is on pace to run out before reset."
    if kind == "reset":
        return title, "Quota renewed."
    return title, "More than half your quota is unused. It resets within 24 hours."


def _linux_notification(title, body):
    from ctypes import CDLL, c_char_p, c_int, c_void_p

    gio = CDLL("libgio-2.0.so.0")

    def bind(name, result, *args):
        function = getattr(gio, name)
        function.argtypes, function.restype = args, result
        return function

    connect = bind("g_bus_get_sync", c_void_p, c_int, c_void_p, c_void_p)
    parse_variant = bind("g_variant_parse", c_void_p, c_void_p, c_char_p, c_void_p, c_void_p, c_void_p)
    unref = bind("g_variant_unref", None, c_void_p)
    unref_connection = bind("g_object_unref", None, c_void_p)
    call = bind("g_dbus_connection_call_sync", c_void_p, c_void_p, c_char_p, c_char_p, c_char_p,
                c_char_p, c_void_p, c_void_p, c_int, c_int, c_void_p, c_void_p)
    connection = connect(2, None, None)  # G_BUS_TYPE_SESSION
    if not connection:
        return False
    try:
        summary, text = (json.dumps(escape(value), ensure_ascii=False) for value in (title, body))
        arguments = f"('AI Usage', uint32 0, 'ai-usage', {summary}, {text}, @as [], @a{{sv}} {{}}, 5000)"
        variant = parse_variant(None, arguments.encode("utf-8"), None, None, None)
        if not variant:
            return False
        interface = b"org.freedesktop.Notifications"
        try:
            reply = call(connection, interface, b"/org/freedesktop/Notifications", interface,
                         b"Notify", variant, None, 0, 4000, None, None)
        finally:
            unref(variant)
        if reply:
            unref(reply)
        return bool(reply)
    finally:
        unref_connection(connection)


def _windows_notification(title, body):
    # Encode the XML separately so display text never becomes PowerShell code.
    xml = (f'<toast><visual><binding template="ToastGeneric"><text>{escape(title)}</text>'
           f'<text>{escape(body)}</text></binding></visual></toast>')
    data = base64.b64encode(xml.encode("utf-8")).decode("ascii")
    script = f"""
$ErrorActionPreference = 'Stop'
$null = [Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType=WindowsRuntime]
$null = [Windows.UI.Notifications.ToastNotification, Windows.UI.Notifications, ContentType=WindowsRuntime]
$null = [Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType=WindowsRuntime]
$xml = New-Object Windows.Data.Xml.Dom.XmlDocument
$xml.LoadXml([Text.Encoding]::UTF8.GetString([Convert]::FromBase64String('{data}')))
$toast = [Windows.UI.Notifications.ToastNotification]::new($xml)
$notifier = [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('ai-usage')
if ($notifier.Setting -ne 'Enabled') {{ exit 1 }}
$notifier.Show($toast)
"""
    encoded = base64.b64encode(script.encode("utf-16-le")).decode("ascii")
    powershell = os.path.join(os.environ.get("SystemRoot", r"C:\Windows"),
                              "System32", "WindowsPowerShell", "v1.0", "powershell.exe")
    return [powershell, "-NoProfile", "-NonInteractive", "-EncodedCommand", encoded]


def send_desktop(event):
    title, body = desktop_message(event)
    try:
        if sys.platform.startswith("linux"):
            return _linux_notification(title, body)
        if os.name != "nt":
            return False
        import winreg

        access = winreg.KEY_QUERY_VALUE | winreg.KEY_SET_VALUE
        with winreg.CreateKeyEx(winreg.HKEY_CURRENT_USER, r"Software\Classes\AppUserModelId\ai-usage", 0, access) as app:
            try:
                winreg.QueryValueEx(app, "DisplayName")
            except FileNotFoundError:
                winreg.SetValueEx(app, "DisplayName", 0, winreg.REG_SZ, "AI Usage")
        result = subprocess.run(_windows_notification(title, body), stdin=subprocess.DEVNULL,
                                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                                timeout=5, creationflags=subprocess.CREATE_NO_WINDOW)
        return result.returncode == 0
    except (OSError, subprocess.SubprocessError):
        return False


def _failures(results):
    path = data_path("notification-delivery.json")
    try:
        with file_lock(path):
            try:
                previous = read_json_store(path)
            except (ValueError, RecursionError):
                previous = {}
            failures = [channel for channel, ok in results.items() if not ok and not previous.get(channel)]
            state = dict(previous)
            for channel, ok in results.items():
                if ok:
                    state.pop(channel, None)
                elif channel in failures:
                    state[channel] = datetime.now().astimezone().isoformat()
            if state != previous:
                atomic_json(path, state)
            return failures
    except OSError:
        return [channel for channel, ok in results.items() if not ok]


def _deliver_pending(events, settings, desktop_only):
    webhook = settings.get("webhook")
    webhook_enabled = isinstance(webhook, dict) and webhook.get("enabled") is True
    ids = list(dict.fromkeys(event["_id"] for event in events if isinstance(event.get("_id"), str)))
    results = {}
    quiet = _quiet(settings, datetime.now().astimezone())
    # Serialize transport across collectors without holding the observation lock during I/O.
    with file_lock(data_path("notification-worker")):
        for key in ids:
            deliveries = pending_deliveries([key])
            if not deliveries:
                continue
            _, entry = deliveries[0]
            event = entry["event"]
            if desktop_only:
                channels = [name for name in entry["channels"] if name == "desktop"]
            else:
                channels = entry["channels"]
            for channel in channels:
                # A refresh or visibility change can remove an alert during an earlier delivery.
                current = pending_deliveries([key])
                if not current or channel not in current[0][1]["channels"]:
                    continue
                if settings.get("enabled") is not True or settings.get(event["kind"]) is not True:
                    acknowledge(key, channel)
                    continue
                if channel == "webhook":
                    # Read the destination after the queue: a mismatch belongs to an earlier URL.
                    url, target = _webhook_target() if webhook_enabled else (None, None)
                    if not webhook_enabled or entry.get("webhook_target") != target:
                        acknowledge(key, channel)
                        continue
                if quiet:
                    continue
                if channel == "desktop":
                    ok = send_desktop(event)
                else:
                    ok = bool(url) and send_webhook(url, webhook.get("format", "json"), event)
                if ok:
                    acknowledge(key, channel)
                results[channel] = results.get(channel, True) and ok
    return results


def deliver(events, *, test=False, desktop_only=False):
    if not events:
        return {}
    settings = desktop_settings().get("notifications")
    if not isinstance(settings, dict):
        settings = {}
    if not test and any(isinstance(event, dict) and "_id" in event for event in events):
        results = _deliver_pending(events, settings, desktop_only)
        return {"results": results, "failures": _failures(results)}
    if not test:
        if settings.get("enabled") is not True:
            return {}
        events = [event for event in events if event["kind"] in KINDS and settings.get(event["kind"]) is True]
        if not events:
            return {}
    desktop_results = [send_desktop(event) for event in events]
    results = {"desktop": all(desktop_results)}
    webhook = settings.get("webhook")
    if not desktop_only and isinstance(webhook, dict) and webhook.get("enabled") is True:
        url = saved_webhook()
        results["webhook"] = bool(url) and all([send_webhook(url, webhook.get("format", "json"), event)
                                               for event in events])
    return {"results": results, "failures": list(k for k in results if not results[k]) if test else _failures(results)}


def spawn_delivery(events):
    if not events:
        return
    try:
        detached = ({"creationflags": subprocess.DETACHED_PROCESS | subprocess.CREATE_NEW_PROCESS_GROUP}
                    if os.name == "nt" else {"start_new_session": True})
        command = [sys.executable, "-X", "utf8", "-m", "quotacore", "notify", "--deliver"]
        worker = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.DEVNULL,
                                  stderr=subprocess.DEVNULL, **detached)
        try:
            worker.stdin.write(json.dumps(events).encode("utf-8"))
        finally:
            threading.Thread(target=worker.wait, daemon=True).start()
            worker.stdin.close()
    except OSError:
        print("Unable to start notification delivery.", file=sys.stderr)


def run_command(args):
    if args.dry_run:
        print(json.dumps(dry_run(datetime.now().astimezone()), ensure_ascii=False, indent=2))
        return 0
    if args.webhook_status:
        print(json.dumps({"saved": saved_webhook() is not None}))
        return 0
    if args.set_webhook or args.clear_webhook:
        value = sys.stdin.read(4098).strip() if args.set_webhook else None
        if not set_webhook(value):
            print("Unable to save webhook URL. Use an HTTPS URL.", file=sys.stderr)
            return 2
        print(json.dumps({"saved": value is not None}))
        return 0
    if args.test:
        result = deliver([TEST_EVENT], test=True, desktop_only=args.desktop_only)
    else:
        try:
            events = json.load(sys.stdin)
        except (ValueError, RecursionError):
            return 2
        result = deliver(events)
    if args.report:
        print(json.dumps(result))
        return 0
    for channel in result.get("failures", []):
        print(f"AI Usage {'test ' if args.test else ''}{channel} notification failed.", file=sys.stderr)
    if args.test and not result.get("failures"):
        print("Test notification sent.")
    return int(args.test and bool(result.get("failures")))
