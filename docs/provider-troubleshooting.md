# Troubleshoot AI Usage

In the widget's right-click menu, open **Settings → Providers** and check that the provider is enabled. Choose **Refresh now** in the right-click menu after fixing the source. In Settings, the **About** tab has an **About / Diagnostics** section with the collector's Python source and version. From a source checkout, inspect the cached provider states with `python3 -m quotacore doctor` on Linux or `py -3 -m quotacore doctor` on Windows. With a deb or rpm install, use `quotacore doctor`. The CLI's `write` command collects enabled providers again.

## Windows installation

Use the x86-64 **with-python** package if you need a bundled runtime, or **slim** if you already have Python 3.10+. Install one package format. When switching editions, uninstall the previous edition first. The setup bundle uses the Microsoft WebView2 bootstrapper if WebView2 is missing. If Windows blocks the installer, check the [Windows install notes](../README.md#install) for SmartScreen and Smart App Control. See [Windows packaging](../packaging/README.md#windows-with-python-and-slim) for the runtime selection order.

## Linux installation

Use the release package for your distribution or the AppImage. All Linux editions use host Python 3.10+ and the relevant host provider CLIs. Check [package dependencies](../packaging/README.md#dependencies) if AI Usage closes at launch. For the AppImage, run the installed executable from a terminal to see startup errors. If it reports missing FUSE, try `APPIMAGE_EXTRACT_AND_RUN=1 ~/.local/bin/ai-usage.AppImage` for an AppImage installed by the script, or the path of the file you downloaded yourself. The AppImage takes the graphics driver libraries from the system: on Debian and Ubuntu, install `libgles2` if the error names `libGLESv2.so.2`, and `libegl1` if it names `libEGL.so.1`. For compositor or panel setup, see [Linux desktop support](linux.md).

| Installer message | Meaning and next step |
| --- | --- |
| `Usage: $0 [--uninstall \| --from-dir DIR]` | The script was called with unsupported arguments. Use no arguments for the latest release, `--from-dir DIR` with a release download directory, or `--uninstall` for a script-installed AppImage. |
| `AI Usage cannot be installed under a home path with a line break or =.` | The script cannot create a desktop launcher for that home path. Use your distribution's package installer for the downloaded package, where available. |
| `AI Usage installer supports x86_64 only (found $ARCH).` | The release packages, including the AppImage, are for x86-64 only. There is none for ARM64. |
| `Warning: python3 3.10+ is required;` or `Warning: Python 3.10+ is required; upgrade it with:` | Python is missing or too old. Follow the package-manager command printed on the same line and restart AI Usage. |
| `curl is required.` | The script needs curl to download assets. Install curl or download the package and checksum file together and use `--from-dir DIR`. |
| `No supported .$EXT installer asset found.` or `No supported .$EXT release asset found.` | The selected package type is missing. Check the release assets and use a compatible package. For `--from-dir DIR`, check that the downloaded package is directly in that directory. |
| `Could not find SHA256SUMS.txt release asset.`, `SHA256SUMS.txt is missing.`, or `SHA256SUMS.txt has no checksum for ${PACKAGE##*/}.` | The checksum file is missing or belongs to a different release. Obtain the package and checksum from the same release. If checksum verification fails, download both again before installing. |

## Collector and refresh messages

| Message | Meaning and next step |
| --- | --- |
| `QUOTACORE_PYTHON must name a working Python 3.10+ executable (no arguments).` | The explicit runtime override failed validation and takes precedence over autodetection. Correct it to the executable path alone or remove the override, then restart the widget. |
| `Bundled Python is damaged. Reinstall the with-Python package.` | Windows found its bundled executable but could not validate it. Reinstall the with-Python edition. |
| `Python 3.10+ was not found. Install the with-Python edition, or install Python and restart the widget.` | Windows could not find a supported interpreter. Install the with-Python package or make system Python 3.10+ available to the widget and restart. |
| `Python 3.10+ was not found. Install python3 with your package manager (Debian/Ubuntu: apt install python3; Fedora: dnf install python3; Arch: pacman -S python), then restart the widget.` | Linux could not find a supported interpreter. Use your distribution's Python package and restart AI Usage. |
| `Packaged quotacore sources are missing. Reinstall the widget.` | The runtime cannot locate the collector's Python files in the package. Reinstall from a complete release package. |
| `Collector could not start`, `Collector job creation failed`, or `Collector job assignment failed` | The widget could not launch the collector or, on Windows, could not supervise its process tree. Restart the widget and check the runtime in **About / Diagnostics**. If the error repeats, include the OS and package edition in the report. |
| `Collector stdout unavailable`, `Collector output unavailable`, `Collector output timed out`, or `Collector timed out or could not be monitored` | The widget could not read the collector's output or supervise it to completion. Check the selected runtime and provider CLI availability, then retry once. If it repeats, identify the affected provider in **Settings → Providers** by refreshing with only that provider enabled. |
| `Collector output exceeds 1 MiB`, `Collector returned invalid JSON`, or `Collector failed; run quotacore doctor for local diagnostics` | The collector's output exceeded the widget limit, was unreadable, or the command failed. Check **About / Diagnostics** or run the passive CLI `doctor` command. Report the exact message and the app version if it persists. |
| `Provider settings unavailable:`, `Provider config worker unavailable`, `Diagnostics worker unavailable`, `Refresh worker unavailable`, or `Unknown provider` | The settings, diagnostics or refresh request failed. Read any collector error appended to the message. Reopen Settings or restart AI Usage and try again. |
| `Unable to update provider configuration.` or `Unable to update the API key store.` | The collector could not save the requested change. Confirm that its [configuration directory](configuration.md#collector-configuration) is writable by the account running the widget. |
| `Unable to load quota data:` or `Refresh failed` | Read the reason appended to the message and use the runtime or provider steps below. A cached snapshot may still be visible. |
| `NO DATA YET`, `NO ACTIVE PROVIDERS`, or `no fresh provider data` | A readable snapshot is missing or there are no visible usable providers. Check the runtime in **About / Diagnostics**, enable an installed source in **Providers**, and refresh. |
| `no new reading`, `no new readings`, or `showing older data` | The source did not supply a new measurement or the widget is retaining an earlier one. Check the source and retry after it updates. |

## Provider states

The snapshot's `state` gives the category of a problem and `error` may give a specific message. Some widget layouts show shorter wording. A missing quota percentage or balance means the latest source did not supply that value. When the snapshot has `stale: true`, the widget may retain older readings, including estimates for expired windows.

| State or widget wording | Meaning and next step |
| --- | --- |
| `DISABLED` | Collection is off for this source. Enable it in **Settings → Providers** if you want to track it. |
| `NOT_INSTALLED` | The CLI or expected local source could not be found. Check the provider's actual lookup location below. |
| `AUTH_REQUIRED`, `Sign-in required`, or `sign-in needed` | Credentials are missing, expired or rejected. Sign in through the source tool or configure the provider-specific API key below. |
| `NO_SUBSCRIPTION` or `No subscription found` | The signed-in Copilot account returned no quota entitlement. Verify which GitHub account is active and check its Copilot plan. |
| `RATE_LIMITED` or `rate limited` | The provider is throttling requests. Wait for any advertised retry interval before refreshing. |
| `SOURCE_UNAVAILABLE`, `Quota unavailable`, or `unavailable` | The collector could not obtain usable data. Check the exact message below for source, HTTP or runtime steps. |
| `SCHEMA_CHANGED` | The source returned a response the current adapter could not interpret. Confirm that the source itself shows quota and check for a compatible update. |
| `STALE` | No current reading was available or the last reading aged out. Refresh the underlying source and then the widget. |
| `No balance data` | OpenRouter can report `OK` without numeric balances. Verify access to key usage and account credits. |

## Subscription and IDE messages

On Windows, Codex and JetBrains use the profile's `AppData\Roaming` directory if `APPDATA` is missing or empty. Gemini uses `AppData\Local` if `LOCALAPPDATA` is missing or empty. Codex also checks the default roaming directory if the configured one has no shim.

| Message | Meaning and next step |
| --- | --- |
| `Claude Code not detected` | The active profile has no `~/.claude` directory. Open Claude Code under the same account as the collector. |
| `Claude credentials unavailable or expired` or `Usage endpoint rejected credentials` | The Claude Code OAuth credentials are unavailable, malformed, expired or rejected by the API. Sign in again through Claude Code. Keep `~/.claude/.credentials.json` private. |
| `Usage endpoint rate limited the request` or `Usage endpoint rate limited the request; retry after {seconds} seconds` | Anthropic throttled the quota endpoint. Wait for the advertised interval before refreshing. |
| `Usage endpoint returned HTTP {code}` or `Usage endpoint unavailable or returned invalid data` | The endpoint failed, timed out or returned unreadable data. Check connectivity and service status, then retry later. |
| `Invalid usage response` or `Usage response contained no recognized quota windows` | Claude returned an unexpected response type or no usable windows. Check usage in Claude Code and update AI Usage if the response has changed. |
| `No current quota source available` or `No quota source available` | Claude has no usable live reading. With an older reading the widget may retain windows. Verify the Claude Code login and, if configured, check that the local quota cache or status line is producing fresh observations. |
| `Codex CLI not detected` | The collector could not find `codex` on PATH or its Windows npm shim under `%APPDATA%\npm`. Check the CLI under the same account as the collector and restart the widget if PATH changed. |
| `Codex app-server unavailable` or `Codex app-server returned invalid data` | The Codex quota RPC could not complete or was rejected or malformed. Open the Codex CLI to confirm sign-in and check whether your CLI version supports the bundled collector. |
| `No quota windows in app-server response` | The Codex request succeeded but contained no recognized limits. Check quota in Codex and update the CLI and AI Usage as appropriate. |
| `agy not detected` | Antigravity CLI was not found. Check PATH, `~/.local/bin/agy` on Linux or `%LOCALAPPDATA%\agy\bin\agy.exe` on Windows. |
| `No recent agy snapshot available` or `Unreadable agy snapshot format` | The Gemini snapshot is missing, unreadable, has no usable windows or is more than seven days old. Check the Antigravity sign-in, run `quotacore refresh-gemini` with DEB/RPM, or `python3 -m quotacore refresh-gemini` on Linux and `py -3 -m quotacore refresh-gemini` on Windows from a source checkout. After success, choose **Refresh now** in AI Usage or run `quotacore write` with the same CLI setup. Failed refreshes preserve the previous file. Use `QUOTACORE_GEMINI_SNAPSHOT` if your snapshot lives outside the collector state directory. |
| Gemini quota updates but the plan label is missing or outdated | The quota refresh may omit the plan. Configure the interactive agy status-line hook as described in [provider setup](providers.md), then refresh the widget after a hook observation with the new plan. After an account or subscription change the label may show the last known plan until the hook reports a new one. A fresh quota timestamp does not establish plan freshness. |
| `GitHub CLI not detected` or `GitHub CLI login to github.com required` | Copilot needs `gh` on PATH and a GitHub.com login. Run `gh auth status --hostname github.com` and, if necessary, `gh auth login --hostname github.com`. |
| `No Copilot quota on this account` | GitHub sent account details without quota snapshots. Check that the active GitHub account has Copilot access. |
| `Unexpected Copilot quota response` or `No recognized Copilot quota values` | GitHub returned an unexpected Copilot response or no recognized quota values. Verify Copilot usage for the signed-in account and check for an AI Usage update. |
| `JetBrains quota file not found` or `JetBrains quota file has an unsupported format` | The latest `JetBrains/*/options/AIAssistantQuotaManager2.xml` under the XDG config directory or Windows roaming directory is missing or has no parseable quota. Open AI Assistant in the signed-in IDE and check its usage display. |

## API keys and HTTP messages

The collector checks the provider's environment variable before its field in the local `secrets.json`. A missing file, invalid JSON or empty value can all produce `API key not configured`. Use a JSON object with nonempty string values. UTF-8 with or without a BOM is supported. Check the [collector configuration paths](configuration.md#collector-configuration) for Windows and Linux.

| Provider | Environment variable / JSON field | Credential or source to check |
| --- | --- | --- |
| OpenRouter | `OPENROUTER_API_KEY` / `openrouter` | Check access to key usage and, separately, account credits. |
| DeepSeek | `DEEPSEEK_API_KEY` / `deepseek` | Check the API account's currency balances. |
| Z.ai | `ZAI_API_KEY` / `zai` | Check access to the Coding Plan and its quota windows. |
| Moonshot / Kimi | `MOONSHOT_API_KEY` / `moonshot` | Use an account for the international API's USD balance. |
| SiliconFlow | `SILICONFLOW_API_KEY` / `siliconflow` | Use an account on the SiliconFlow CN API. |
| OpenAI API spend | `OPENAI_ADMIN_KEY` / `openai_admin` | Use an organization administrator key with access to costs. |
| Anthropic API spend | `ANTHROPIC_ADMIN_KEY` / `anthropic_admin` | Use an administrator key for the organization whose costs you want. |

| Message | Meaning and next step |
| --- | --- |
| `Provider rejected credentials` | The API returned HTTP 401 or 403. Renew the corresponding API key or CLI login and verify account permissions. |
| `Provider rate limited the request` | The API returned HTTP 429. Wait before refreshing and follow any available Retry-After interval. |
| `Provider returned HTTP {code}` or `Provider request unavailable` | The server returned another HTTP error, the connection failed or the response timed out. Check connectivity and the provider's status, then retry later. |
| `Provider returned invalid JSON` | The body was empty, could not be decoded, contained invalid JSON or exceeded the collector's response-size limit. If it persists, report the provider, app version and state. |
| `Unexpected key usage response` or `No numeric balance values returned by key usage or account credits endpoints` | OpenRouter returned an unexpected key-usage response, or neither endpoint supplied a numeric reading. Check the key and account-credit permissions. |
| `Unexpected balance response` or `Unexpected currency balance response` | DeepSeek, Moonshot or SiliconFlow did not supply balance data in the expected format. Check the balance and region in the provider's dashboard. |
| `Provider rejected the request` | Z.ai returned an error in the response body. Verify the API key, Coding Plan and service status. |
| `Unexpected quota response` or `No recognized quota windows` | Z.ai did not supply recognizable Coding Plan quotas. Open the Coding Plan usage view and check for an AI Usage update. |
| `Unexpected costs response` or `Unexpected cost report response` | The OpenAI or Anthropic cost data was malformed or incomplete. Verify the organization and cost-report access. |
| `Missing cost report page cursor` or `Cost report exceeds the page limit` | The cost endpoint advertised more data without a usable cursor or exceeded five pages. Check costs in the provider's billing dashboard and report the provider and app version if it persists. |

When reporting a problem, include the operating system, package edition, app version, provider, state, and exact error message. Keep API keys, raw responses and local account files private.
