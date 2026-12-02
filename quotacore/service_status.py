"""Opt-in, anonymous Statuspage checks shared by collector processes."""
from concurrent.futures import ThreadPoolExecutor
from http.client import HTTPException, HTTPSConnection
import json
import time

from .paths import atomic_json, data_path, file_lock, read_json_store
from .providers.common import read_response

HOSTS = {
    "claude": "status.claude.com", "anthropic_admin": "status.claude.com",
    "codex": "status.openai.com", "openai_admin": "status.openai.com",
    "copilot": "www.githubstatus.com",
}
INTERVAL = 600


def parse_indicator(payload):
    status = payload.get("status") if isinstance(payload, dict) else None
    indicator = status.get("indicator") if isinstance(status, dict) else None
    return indicator if indicator in ("minor", "major", "critical", "maintenance") else None


def fetch_indicator(host, connection=HTTPSConnection):
    try:
        client = connection(host, timeout=5)
        try:
            client.putrequest("GET", "/api/v2/status.json", skip_accept_encoding=True)
            client.putheader("User-Agent", "AI Usage")
            client.endheaders()
            with client.getresponse() as response:
                if response.status == 200:
                    return parse_indicator(json.loads(read_response(response)))
        finally:
            client.close()
    except (OSError, HTTPException, ValueError, RecursionError):
        return None
    return None


def attach_service_status(providers):
    active = [p for p in providers if p["id"] in HOSTS and p["state"] not in ("DISABLED", "NOT_INSTALLED")]
    if not active:
        return
    path = data_path("service-status.json")
    try:
        with file_lock(path):
            try:
                cache = read_json_store(path)
            except (ValueError, RecursionError):
                cache = {}
            hosts = list(dict.fromkeys(HOSTS[p["id"]] for p in active))
            now = time.time()
            due = []
            for host in hosts:
                entry = cache.get(host)
                stamp = entry.get("checked_at") if isinstance(entry, dict) else None
                if type(stamp) not in (int, float) or not now - INTERVAL < stamp <= now:
                    cache[host] = {"checked_at": now, "indicator": None}
                    due.append(host)
            if due:
                # Record the attempt before sending so a terminated collector cannot trigger immediate retries.
                atomic_json(path, cache)
                with ThreadPoolExecutor(max_workers=len(due)) as pool:
                    for host, indicator in zip(due, pool.map(fetch_indicator, due)):
                        cache[host]["indicator"] = indicator
                atomic_json(path, cache)
    except (OSError, ValueError, RecursionError):
        return
    for provider in active:
        entry = cache[HOSTS[provider["id"]]]
        if parse_indicator({"status": entry}):
            provider["service_status"] = entry
