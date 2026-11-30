# Troubleshoot a provider

Start with the provider's state in the snapshot. A missing percentage or balance means the latest source did not supply a value. If the record has `stale: true`, its numbers come from an earlier read. After fixing the source, run `python3 -m quotacore write` to collect enabled providers again.

## Subscription and IDE sources

On Windows, Codex and JetBrains use the profile's `AppData\Roaming` directory if `APPDATA` is missing or empty. Gemini uses `AppData\Local` if `LOCALAPPDATA` is missing or empty. Codex also checks the profile's default roaming directory if it cannot find the shim under the configured one.

| Provider | Where the collector reads | What to check and how to recover |
| --- | --- | --- |
| Claude Code | `~/.claude/.credentials.json`, then the Anthropic OAuth usage endpoint. A recent status-line observation, the local Claude cache or previous windows can supply a fallback. | `NOT_INSTALLED` means the profile has no `.claude` directory. For `AUTH_REQUIRED`, sign in again through Claude Code under the account running the collector. Missing or malformed credentials, an expired token, and HTTP 401/403 can all produce this state. For `RATE_LIMITED`, wait for the indicated retry interval. An empty or invalid live response can give `SOURCE_UNAVAILABLE`. |
| Codex | The signed-in Codex CLI on PATH, or its Windows npm shim under `%APPDATA%\npm`. The collector asks `codex app-server` for rate limits. | For `NOT_INSTALLED`, verify the CLI is available to the collector. For `SOURCE_UNAVAILABLE`, open Codex under the same account, check its login and retry. CLI timeouts and rejected RPC requests can share this state. `SCHEMA_CHANGED` means a response arrived without recognized quota windows. Check the CLI and collector versions. |
| Gemini / Antigravity | `gemini-kota.json` in collector state, or the path in `QUOTACORE_GEMINI_SNAPSHOT`. Detection looks for `agy` on PATH or, on Windows, `%LOCALAPPDATA%\agy\bin\agy.exe`. | For `NOT_INSTALLED`, check that Antigravity CLI is installed. For `SOURCE_UNAVAILABLE` or `STALE`, confirm the agy login and run `python3 -m quotacore refresh-gemini` followed by `python3 -m quotacore write`. A missing, unreadable or more than seven-day-old snapshot needs a fresh observation. If refresh times out or returns empty output, the previous file is preserved. |
| GitHub Copilot | The GitHub CLI login for `github.com`, then GitHub's Copilot user endpoint. | For `NOT_INSTALLED`, make the GitHub CLI available on PATH. For `AUTH_REQUIRED`, check the github.com login and account permissions. `NO_SUBSCRIPTION` means GitHub returned account details without quota snapshots. Check the account's Copilot plan. |
| JetBrains AI | The newest `JetBrains/*/options/AIAssistantQuotaManager2.xml` under `%APPDATA%` on Windows or the XDG config directory on Linux. | `NOT_INSTALLED` means no quota file was found. Open AI Assistant in the signed-in IDE so it can populate the cache. For `SCHEMA_CHANGED`, check whether the IDE itself shows quota. An empty XML file or malformed quota JSON inside it produces this state. |

## API keys and balances

The collector looks first for the provider's environment variable and then for its field in `secrets.json` in the collector config directory. On Windows the default is `%LOCALAPPDATA%\quotacore`. A missing file, invalid JSON or missing key can all produce `AUTH_REQUIRED`. Check that the file contains a JSON object and that the field holds a nonempty string. UTF-8 with or without a BOM is supported for this file. [Collector configuration](configuration.md#collector-configuration)

| Provider | Environment variable / JSON field | Source and provider-specific recovery |
| --- | --- | --- |
| OpenRouter | `OPENROUTER_API_KEY` / `openrouter` | Reads key usage, then optionally account credits. If key usage is visible but credits are missing, check the key's access to account credits. A missing balance is unknown. |
| DeepSeek | `DEEPSEEK_API_KEY` / `deepseek` | Reads API account currency balances. For `SCHEMA_CHANGED`, check whether the API account returns balance entries with currency and balance fields. |
| Z.ai | `ZAI_API_KEY` / `zai` | Reads Coding Plan quota limits. For `AUTH_REQUIRED`, verify the key has access to the Coding Plan. For `SCHEMA_CHANGED`, check whether that plan reports a usage window. |
| Moonshot / Kimi | `MOONSHOT_API_KEY` / `moonshot` | Reads the international Moonshot API balance in USD. Check that the key belongs to an account on that endpoint. |
| SiliconFlow | `SILICONFLOW_API_KEY` / `siliconflow` | Reads user balance from the SiliconFlow CN API. Check the key against the account on that regional service. |
| OpenAI API spend | `OPENAI_ADMIN_KEY` / `openai_admin` | Reads this month's organization costs. For `AUTH_REQUIRED`, use an organization administrator key with access to cost reports. |
| Anthropic API spend | `ANTHROPIC_ADMIN_KEY` / `anthropic_admin` | Reads this month's organization cost report. For `AUTH_REQUIRED`, check the organization and its administrator key. |

For providers that contact an HTTP endpoint directly, **401/403** means the service rejected the credentials. Renew the key or CLI login named above. **429** produces `RATE_LIMITED`. Wait before refreshing and follow any displayed Retry-After interval. **500 or a timeout** produces `SOURCE_UNAVAILABLE` on a fresh read. Check connectivity and service availability, then retry later. An empty or malformed API-key or Copilot response produces `SCHEMA_CHANGED`. If it persists, report the provider name, collector version and state. Keep credentials and raw responses private.
