"""Shared numeric parsing for quota values."""
from __future__ import annotations

from math import isfinite
from typing import Any


def number(value: Any) -> float | None:
    try:
        if isinstance(value, bool):
            return None
        result = float(value)
        return result if isfinite(result) else None
    except (TypeError, ValueError, OverflowError):
        return None
