"""Platform-aware paths and configuration helpers."""
from __future__ import annotations

import json
import os
import sys
import time
from contextlib import contextmanager
from pathlib import Path
from typing import Any, Callable

IDS = ("claude", "codex", "gemini", "copilot", "openrouter", "deepseek", "jetbrains", "zai", "moonshot", "siliconflow", "openai_admin", "anthropic_admin")
DEFAULT_ORDER = list(IDS)
# Providers with an opt-in local log history permission.
HISTORY_PROVIDERS = ("claude", "codex", "gemini")
PROVIDER_FIELDS = {"enabled", "order", "local_history", "reset_grants"}


def home_dir() -> Path:
    override = os.environ.get("QUOTACORE_HOME")
    if override:
        return Path(override).expanduser()
    if os.name == "nt":
        return Path(os.environ.get("LOCALAPPDATA") or (Path.home() / "AppData" / "Local")) / "quotacore"
    return Path(os.environ.get("XDG_STATE_HOME") or (Path.home() / ".local" / "state")) / "quotacore"


def config_dir() -> Path:
    override = os.environ.get("QUOTACORE_HOME")
    if override:
        return Path(override).expanduser()
    if os.name == "nt":
        return Path(os.environ.get("LOCALAPPDATA") or (Path.home() / "AppData" / "Local")) / "quotacore"
    return Path(os.environ.get("XDG_CONFIG_HOME") or (Path.home() / ".config")) / "quotacore"


def data_path(name: str) -> Path:
    return home_dir() / name


def _read_object(path: Path) -> dict[str, Any]:
    data = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(data, dict):
        raise ValueError("Expected a JSON object")
    return data


def desktop_settings():
    """Read the desktop app settings without initializing or writing them."""
    override = os.environ.get("AI_USAGE_DESKTOP_SETTINGS") or os.environ.get("QUOTACORE_DESKTOP_SETTINGS")
    try:
        if override:
            return _read_object(Path(override).expanduser())
        if os.environ.get("QUOTACORE_HOME"):
            home_settings = config_dir() / "settings.json"
            try:
                return _read_object(home_settings)
            except FileNotFoundError:
                # A separate state directory can still use the desktop configuration.
                pass
        if os.name == "nt":
            root = Path(os.environ.get("APPDATA") or (Path.home() / "AppData" / "Roaming"))
            path = root / "ai-usage" / "settings.json"
        elif sys.platform == "darwin":
            path = Path.home() / "Library" / "Application Support" / "ai-usage" / "settings.json"
        else:
            # The app ignores a relative XDG path, as the specification requires.
            root = Path(os.environ.get("XDG_CONFIG_HOME") or "")
            if not root.is_absolute():
                root = Path.home() / ".config"
            path = root / "ai-usage" / "settings.json"
        return _read_object(path)
    except (OSError, ValueError, TypeError, RecursionError):
        return {}


def setting_enabled(settings, group, key):
    section = settings.get(group)
    return isinstance(section, dict) and section.get(key) is True


class ConfigReadError(ValueError):
    """The existing provider configuration could not be loaded."""


def load_config(detect: dict[str, bool] | None = None, *, strict: bool = False) -> dict[str, Any]:
    path = config_dir() / "config.json"
    try:
        try:
            return normalize_config(_read_object(path), detect)
        except FileNotFoundError:
            # A writer may initialize the file between the first read and the lock.
            with file_lock(path):
                try:
                    return normalize_config(_read_object(path), detect)
                except FileNotFoundError:
                    if path.is_symlink():
                        raise
                    atomic_json(path, normalize_config({}))
    except (OSError, ValueError, RecursionError):
        if strict:
            raise ConfigReadError("Unable to read provider settings. Check config.json and its permissions.") from None
    return normalize_config({})


@contextmanager
def edit_config():
    path = config_dir() / "config.json"
    with file_lock(path):
        saved = read_json_store(path)
        config = normalize_config(saved)
        yield config
        _keep_unknown(saved, config)
        atomic_json(path, config)


def _keep_unknown(saved: dict[str, Any], config: dict[str, Any]) -> None:
    """Put back what only another version of the app reads."""
    providers = saved.get("providers")
    for key, item in providers.items() if isinstance(providers, dict) else ():
        written = config["providers"].setdefault(key, item)
        if isinstance(item, dict) and written is not item:
            for field, value in item.items():
                if field not in PROVIDER_FIELDS:
                    written.setdefault(field, value)
    for key, value in saved.items():
        config.setdefault(key, value)


def read_json_store(path: Path) -> dict[str, Any]:
    try:
        return _read_object(path)
    except FileNotFoundError:
        if path.is_symlink():
            raise
        return {}


def update_secrets(change: Callable[[dict[str, Any]], None]) -> None:
    path = config_dir() / "secrets.json"
    with file_lock(path):
        values = read_json_store(path)
        if not all(isinstance(item, str) for item in values.values()):
            raise ValueError("Expected string keys")
        change(values)
        atomic_json(path, values)


def update_secret(key: str, value: str | None) -> None:
    def replace(values: dict[str, Any]) -> None:
        if value is None:
            values.pop(key, None)
        else:
            values[key] = value

    update_secrets(replace)


def _config_int(value: Any, default: int) -> int:
    try:
        return int(value)
    except (TypeError, ValueError, OverflowError):
        return default


def normalize_config(data: dict[str, Any], detect: dict[str, bool] | None = None) -> dict[str, Any]:
    source = data.get("providers") if isinstance(data.get("providers"), dict) else {}
    providers = {}
    for key in dict.fromkeys([*DEFAULT_ORDER, *source]):
        item = source.get(key, {})
        if not isinstance(item, dict):
            if key not in IDS:
                continue
            item = {}
        providers[key] = {"enabled": item.get("enabled") is True,
                          "order": _config_int(item.get("order"), len(providers))}
        if key in HISTORY_PROVIDERS and item.get("local_history") is True:
            providers[key]["local_history"] = True
        if key == "claude" and item.get("reset_grants") is True:
            providers[key]["reset_grants"] = True
    interval = max(30, _config_int(data.get("interval"), 300))
    # Legacy files omitted initialized; explicit values must be boolean true.
    initialized = data["initialized"] is True if "initialized" in data else bool(source)
    return {"providers": providers, "interval": interval, "initialized": initialized}


def atomic_json(path: Path, data: Any) -> None:
    with atomic_file(path, "w", encoding="utf-8", newline="\n") as handle:
        json.dump(data, handle, ensure_ascii=False, indent=2)
        handle.write("\n")


@contextmanager
def file_lock(path: Path):
    from .privacy import restrict_file

    path.parent.mkdir(parents=True, exist_ok=True)
    # Keep the lock inode stable when the data file is replaced.
    lock_path = path.with_suffix(path.suffix + ".lock")
    fd = os.open(lock_path, os.O_RDWR | os.O_CREAT, 0o600)
    try:
        restrict_file(lock_path)
        if os.name == "nt":
            import msvcrt
            msvcrt.locking(fd, msvcrt.LK_LOCK, 1)
        else:
            import fcntl
            fcntl.flock(fd, fcntl.LOCK_EX)
        yield
    finally:
        os.close(fd)


@contextmanager
def atomic_file(path: Path, mode: str, **kwargs):
    import tempfile

    path.parent.mkdir(parents=True, exist_ok=True)
    fd, temporary = tempfile.mkstemp(prefix=path.name + ".", suffix=".tmp", dir=str(path.parent))
    try:
        from .privacy import restrict_file
        try:
            restrict_file(Path(temporary))
        except Exception:
            os.close(fd)
            raise
        with os.fdopen(fd, mode, **kwargs) as handle:
            yield handle
            handle.flush()
            os.fsync(handle.fileno())
        for attempt in range(11):
            try:
                os.replace(temporary, path)
                break
            except PermissionError:
                if attempt == 10:
                    raise
                time.sleep(0.1)
    finally:
        try:
            os.unlink(temporary)
        except FileNotFoundError:
            pass
