"""GitHub Copilot quota reader using the existing gh login."""
import shutil
import subprocess
from ..schema import iso_now, meter_record, provider_record
from .common import failed_record, get_json, number, make_window, timestamp

META = {"id": "copilot", "label": "GitHub Copilot", "category": "credits", "auth": "cli-login", "experimental": True, "docs_url": "https://github.com/settings/copilot"}
MAIN_POOL = {"id": "main", "label": "Copilot"}
URL = "https://api.github.com/copilot_internal/user"

def _gh(): return shutil.which("gh")
def detect(): return _gh() is not None

def _utf8_text(value: object) -> str | None:
    if isinstance(value, str):
        try:
            value.encode("utf-8")
        except UnicodeEncodeError:
            return None
        return value
    return None

def _quota_reset(record):
    for key in ("quota_reset_date", "quotaResetDate"):
        raw = record.get(key)
        normalized = timestamp(raw)
        if normalized is not None:
            return raw, normalized
    return None, None


def read(prev=None):
    exe = _gh()
    if not exe: return provider_record("copilot", META["label"], state="NOT_INSTALLED", error="GitHub CLI not detected", category=META["category"], auth=META["auth"], experimental=True)
    try:
        token_result = subprocess.run([exe, "auth", "token", "--hostname", "github.com"], capture_output=True, text=True, encoding="utf-8", timeout=10, check=False, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        token = token_result.stdout.strip() if token_result.returncode == 0 else ""
    except (OSError, subprocess.SubprocessError):
        return failed_record(META, prev, "SOURCE_UNAVAILABLE", "GitHub CLI unavailable")
    except UnicodeError:
        return failed_record(META, prev, "SCHEMA_CHANGED", "GitHub CLI returned invalid text")
    if not token:
        return failed_record(META, prev, "AUTH_REQUIRED", "GitHub CLI login to github.com required")
    data, state, error, retry = get_json(URL, token)
    if state == "RATE_LIMITED" and retry:
        error = error + "; Retry-After: " + str(retry)[:40]
    if state:
        return failed_record(META, prev, state, error)
    if not isinstance(data, dict):
        return failed_record(META, prev, "SCHEMA_CHANGED", "Unexpected Copilot quota response")
    # The live API uses snake_case; some clients document camelCase. Accept both.
    quota = data.get("quota_snapshots", data.get("quotaSnapshots"))
    if not isinstance(quota, dict):
        if quota is None and any(key in data for key in ("copilot_plan", "copilotPlan", "login")):
            # A valid account response without quota snapshots: no active Copilot plan.
            return provider_record("copilot", META["label"], state="NO_SUBSCRIPTION", source="copilot-usage", error="No Copilot quota on this account", category=META["category"], auth=META["auth"], experimental=True)
        return failed_record(META, prev, "SCHEMA_CHANGED", "Unexpected Copilot quota response")
    account_reset = _quota_reset(data)
    windows, meters = [], []
    for keys, label in ((("premium_interactions", "premiumInteractions"), "Premium interactions"), (("chat",), "Chat")):
        key = keys[0]
        item = next((quota[k] for k in keys if isinstance(quota.get(k), dict)), None)
        if not isinstance(item, dict): continue
        remaining = number(item.get("percent_remaining"))
        if remaining is None:
            remaining = number(item.get("percentRemaining"))
        reset, normalized_reset = _quota_reset(item)
        if normalized_reset is None:
            reset, normalized_reset = account_reset
        if remaining is not None and 0 <= remaining <= 100:
            windows.append(make_window(key, label, 100 - remaining, normalized_reset, None, "other", pool=MAIN_POOL))
        used = number(item.get("credits_used", item.get("creditsUsed")))
        limit = number(item.get("entitlement", item.get("limit")))
        if used is not None or limit is not None:
            balance = number(limit - used) if used is not None and limit is not None else None
            meter_reset = normalized_reset and (_utf8_text(reset) or normalized_reset)
            meters.append(meter_record(key + "-credits", label + " credits", "credits",
                                       used=used, limit=limit, remaining=balance, resets_at=meter_reset))
    if not windows and not meters:
        return failed_record(META, prev, "SCHEMA_CHANGED", "No recognized Copilot quota values")
    for key in ("copilot_plan", "copilotPlan"):
        plan = _utf8_text(data.get(key))
        if plan is not None:
            break
    return provider_record("copilot", META["label"], plan=plan, state="OK", source="copilot-usage", captured_at=iso_now(), last_success_at=iso_now(), windows=windows, meters=meters, category="credits", auth=META["auth"], experimental=True)
