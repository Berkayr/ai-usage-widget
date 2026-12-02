"""Account redaction for terminal output. The shared snapshot stays intact."""

ACCOUNT_FIELDS = ("name", "email", "organization", "organisation", "label")


def public_account(provider):
    account = provider.get("account")
    if isinstance(account, dict):
        return {key: account[key] for key in ACCOUNT_FIELDS
                if isinstance(account.get(key), str) and account[key].strip()} or None
    return account if isinstance(account, str) and account.strip() else None


def private_snapshot(snapshot):
    providers = snapshot.get("providers")
    if not isinstance(providers, list):
        return snapshot

    def redact(value, names, label):
        if isinstance(value, str):
            for name in names:
                value = value.replace(name, label)
            return value
        if isinstance(value, list):
            return [redact(child, names, label) for child in value]
        if isinstance(value, dict):
            return {key: None if key == "account" else redact(child, names, label)
                    for key, child in value.items()}
        return value

    def hide(provider, index):
        if not isinstance(provider, dict):
            return provider
        account = public_account(provider)
        names = account.values() if isinstance(account, dict) else [account] if account else []
        names = sorted(set(names), key=len, reverse=True)
        return dict(redact(provider, names, f"Account {index}"), account=None)

    return dict(snapshot, providers=[hide(p, i) for i, p in enumerate(providers, 1)])
