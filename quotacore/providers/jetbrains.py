"""Read JetBrains quota XML without modifying IDE state."""
import glob
import json
import os
import xml.etree.ElementTree as ET
from pathlib import Path
from stat import S_ISREG
from ..schema import meter_record, provider_record
from .common import failed_record, number, timestamp

META = {"id": "jetbrains", "label": "JetBrains AI", "category": "credits", "auth": "local-file", "experimental": False, "docs_url": "https://www.jetbrains.com/help/ai-assistant/licensing-and-subscriptions.html"}

def quota_files():
    if os.name == "nt":
        base = Path(os.environ.get("APPDATA") or Path.home() / "AppData" / "Roaming") / "JetBrains"
    else:
        config = Path(os.environ.get("XDG_CONFIG_HOME", ""))
        base = (config if config.is_absolute() else Path.home() / ".config") / "JetBrains"
    return [base / path for path in glob.iglob("*/options/AIAssistantQuotaManager2.xml", root_dir=base)]

def detect(): return any(p.is_file() for p in quota_files())

def parse_file(path):
    try:
        root = ET.parse(path).getroot()
        info = refill = None
        for option in root.iter():
            if option.get("name") == "quotaInfo": info = option.get("value")
            if option.get("name") == "nextRefill": refill = option.get("value")
        if not info: return None
        quota = json.loads(info)
        if not isinstance(quota, dict) or quota.get("type") not in (None, "Available"): return None
        detail = quota.get("tariffQuota") if isinstance(quota.get("tariffQuota"), dict) else {}
        used, limit = number(detail.get("current")), number(detail.get("maximum"))
        if used is None or limit is None:
            used, limit = number(quota.get("current")), number(quota.get("maximum"))
        if used is None or limit is None or used < 0 or limit <= 0: return None
        reset = None
        if refill:
            try:
                ref = json.loads(refill)
            except (ValueError, RecursionError):
                ref = None
            reset = timestamp(ref.get("next")) if isinstance(ref, dict) else None
        meters = [meter_record("monthly-credits", "Monthly AI credits", "credits", used=used / 100000, limit=limit / 100000, remaining=max(0, limit-used) / 100000, resets_at=reset)]
        top = quota.get("topUpQuota")
        if isinstance(top, dict) and number(top.get("available")) is not None and number(top.get("available")) >= 0:
            meters.append(meter_record("top-up-credits", "Top-up credits", "credits", remaining=number(top.get("available")) / 100000))
        return meters
    except (OSError, ValueError, ET.ParseError, TypeError, LookupError, RecursionError): return None

def _open_quota(path, flags):
    # A quota path can become a FIFO after the initial stat.
    return os.open(path, flags | getattr(os, "O_NONBLOCK", 0))

def read(prev=None):
    files = []
    for path in quota_files():
        try:
            stat = path.stat()
        except OSError:
            continue
        if S_ISREG(stat.st_mode):
            files.append((path, stat.st_mtime))
    for path, _ in sorted(files, key=lambda item: item[1], reverse=True):
        try:
            with open(path, "rb", opener=_open_quota) as source:
                stat = os.fstat(source.fileno())
                if not S_ISREG(stat.st_mode):
                    continue
                meters = parse_file(source)
        except FileNotFoundError:
            continue
        except OSError:
            return failed_record(META, prev, "SOURCE_UNAVAILABLE", "JetBrains quota file unavailable")
        break
    else:
        if prev and prev.get("meters"):
            return failed_record(META, prev, "SOURCE_UNAVAILABLE", "JetBrains quota file not found")
        return provider_record("jetbrains", META["label"], state="NOT_INSTALLED", error="JetBrains quota file not found", category=META["category"], auth=META["auth"])
    if not meters:
        return failed_record(META, prev, "SCHEMA_CHANGED", "JetBrains quota file has an unsupported format")
    stamp = timestamp(stat.st_mtime)
    return provider_record("jetbrains", META["label"], state="OK", source="local-file", captured_at=stamp, last_success_at=stamp, meters=meters, category=META["category"], auth=META["auth"])
