"""Account redaction for terminal output. The shared snapshot stays intact."""

from .providers import METADATA

ACCOUNT_FIELDS = ("name", "email", "organization", "organisation", "label")


def public_account(provider):
    account = provider.get("account")
    if isinstance(account, dict):
        return {key: account[key] for key in ACCOUNT_FIELDS
                if isinstance(account.get(key), str) and account[key].strip()} or None
    return account if isinstance(account, str) and account.strip() else None


def private_snapshot(snapshot, *, keep_limit_keys=False):
    """Project public text. Keep raw routing keys only for internal formatters."""
    providers = snapshot.get("providers")
    if not isinstance(providers, list):
        return snapshot

    def hide(provider, index):
        if not isinstance(provider, dict):
            return provider
        label = f"Account {index}"
        pools = {}

        def hide_rows(rows):
            if not isinstance(rows, list):
                return rows
            result = []
            for n, row in enumerate(rows, 1):
                if not isinstance(row, dict):
                    continue
                kind = row.get("kind")
                title = {"session": "5-hour", "weekly": "Weekly"}.get(str(kind), f"Quota {n}")
                copy = dict(row, label=title)
                if "kind" in copy and kind not in ("session", "weekly", "model", "other"):
                    copy["kind"] = "other"
                for key in ("raw_label", "limit_label"):
                    copy.pop(key, None)
                if not keep_limit_keys:
                    copy["id"] = f"quota-{n}"
                    for key in ("limit_identity", "source_window_id", "source_meter_id"):
                        copy.pop(key, None)
                pool = row.get("pool")
                if isinstance(pool, dict):
                    key = str(pool.get("id"))
                    pool_id = "main" if key == "main" else pools.setdefault(key, f"pool-{len(pools) + 1}")
                    copy["pool"] = {"id": pool.get("id") if keep_limit_keys else pool_id,
                                    "label": label if pool_id == "main" else f"{label} · Pool {pool_id[5:]}"}
                result.append(copy)
            return result

        pid = provider.get("id")
        public_id = pid if isinstance(pid, str) and pid in METADATA else f"provider-{index}"
        name = METADATA.get(public_id, {}).get("label", label)
        result = dict(provider, id=public_id, label=name, account=None)
        for key in ("account_id", "account_name", "email", "organization", "organization_id", "organisation",
                    "organisation_id", "plan_name", "plan_tier"):
            result.pop(key, None)
        for key in ("plan", "error"):
            if key in result:
                result[key] = None
        for key in ("windows", "meters", "limit_meters"):
            if key in result:
                result[key] = hide_rows(result[key])
        return result

    return dict(snapshot, providers=[hide(p, i) for i, p in enumerate(providers, 1)])
