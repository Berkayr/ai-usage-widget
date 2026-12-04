"""Normalize the quota fields in Claude Code's statusline payload."""
from __future__ import annotations

from datetime import datetime, timezone
from typing import Any

MAX_HOOK_INPUT = 1024 * 1024


def parse_claude_limits(payload: Any) -> dict[str, Any] | None:
    if not isinstance(payload, dict):
        return None
    limits = payload.get("rate_limits")
    if not isinstance(limits, dict):
        return None
    output: dict[str, Any] = {"epoch": datetime.now(timezone.utc).timestamp()}
    for source, target in (("five_hour", "five"), ("seven_day", "seven")):
        value = limits.get(source)
        if not isinstance(value, dict):
            continue
        pct = value.get("used_percentage")
        if type(pct) not in (int, float) or not 0 <= pct <= 100:
            continue
        output[target] = float(pct)
        reset = value.get("resets_at")
        if type(reset) in (int, float):
            try:
                datetime.fromtimestamp(reset, timezone.utc)
            except (ValueError, OverflowError, OSError):
                continue  # An invalid reset time does not invalidate the percentage.
            output[target + "_reset"] = float(reset)
    return output if "five" in output or "seven" in output else None
