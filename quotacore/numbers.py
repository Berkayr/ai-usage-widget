"""Shared numeric parsing for quota values."""
from __future__ import annotations

from datetime import datetime, timedelta
from math import isfinite
from typing import Any


MAX_WINDOW_MINUTES = (datetime.max - datetime.min) // timedelta(minutes=1)


def is_uint64(value: Any) -> bool:
    return type(value) is int and 0 <= value < 2**64


def number(value: Any) -> float | None:
    try:
        if isinstance(value, bool):
            return None
        result = float(value)
        return result if isfinite(result) else None
    except (TypeError, ValueError, OverflowError):
        return None
