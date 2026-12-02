<h1 align="center">AI Usage</h1>
<p align="center">AI Usage shows how much of your Claude Code, Codex and Gemini quotas you’ve used and when they reset on Windows and Linux.</p>
<p align="center">
  <picture>
    <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/hero-light.png">
    <img src="docs/screenshots/hero-dark.png" width="1000" alt="AI Usage logo beside Dot Matrix in the orange Ember palette; fictional data">
  </picture>
</p>
<p align="center"><sub>Dot Matrix · Ember · Vivid · fictional data</sub></p>
<p align="center"><a href="https://github.com/Berkayr/ai-usage-widget/releases/download/v0.2.1/windows-x86_64-with-python-AI.Usage_0.2.1_x64-setup.exe">Windows installer (x64)</a> · <a href="https://github.com/Berkayr/ai-usage-widget/releases/download/v0.2.1/linux-x86_64-ai-usage_0.2.1_amd64.deb">Debian / Ubuntu (.deb, amd64)</a> · Arch (after AUR publication): <code>yay -S ai-usage-widget-bin</code></p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: light)" srcset="docs/assets/logo-light.svg">
    <img src="docs/assets/logo.svg" width="104" alt="AI Usage logo">
  </picture>
</p>
<p align="center">
  <a href="#install">Release downloads</a>
  <a href="#platforms"><img src="docs/assets/platforms.svg" alt="Platforms: Windows and Linux"></a>
  <a href=".github/workflows/ci.yml"><img src="docs/assets/ci.svg" alt="CI workflow configured; hosted run pending"></a>
</p>
<p align="center"><a href="#install">Download</a> · <a href="#quick-start">Quick start</a> · <a href="docs/providers.md">Docs</a></p>

Keep Claude Code, Codex and Gemini quota windows visible while you work. A compact desktop widget shows how much is used, when limits reset, and when a source needs attention. Resize it for a small glanceable display or keep detailed cards beside your editor. Panel integrations share the same local snapshot.

Installers for Windows and Linux are on [GitHub Releases](https://github.com/Berkayr/ai-usage-widget/releases/latest). Gallery values are fictional; provider and desktop validation are listed below.

## Install

Download the latest version from [GitHub Releases](https://github.com/Berkayr/ai-usage-widget/releases/latest).

- **Linux:** `curl -fsSL https://raw.githubusercontent.com/Berkayr/ai-usage-widget/main/scripts/install.sh | sh` or download the `.deb` / `.rpm` / AppImage from GitHub Releases.
- **Windows 10/11:** Download `windows-x86_64-with-python-AI.Usage_*_x64-setup.exe` from GitHub Releases, then choose **Next, Next, Finish**; no Python installation is needed. Windows may show SmartScreen because the installer is not signed yet: choose **More info**, then **Run anyway**. If Smart App Control is on, Windows blocks unsigned installers and offers no such option, so the setup `.exe` may not run until a signed build exists; the `.msi` worked in our Smart App Control tests, but that can change between releases. Install one package type: mixing the NSIS `.exe` and the `.msi` creates two entries in Installed apps.
- **Arch Linux:** use the AppImage until the [binary package recipe](packaging/aur/ai-usage-widget-bin/PKGBUILD) is published on the AUR.

Linux needs host Python 3.10+, provider CLIs and the appropriate GTK/WebKit runtime; AppImage also has host dependencies. Windows slim installers are for users who already have Python 3.10+. Provider tools are installed separately. See [packaging](packaging/README.md) before building or testing a package.

Uninstall after installation: on Windows 11, use **Settings → Apps → Installed apps → AI Usage → Uninstall** (Windows 10: **Apps & features**). On Debian/Ubuntu use `sudo apt remove ai-usage`; on Fedora use `sudo dnf remove ai-usage`. For the script-installed AppImage, run `sh scripts/install.sh --uninstall` from a checkout. Disable **Start at login** first. Configuration and local quota state are separate from the executable; see [their locations](docs/configuration.md) before optionally removing them. Remove panel integrations from their desktop/bar configuration separately. Uninstalling keeps your settings and local usage metadata; on Linux, delete `~/.config/ai-usage`, `~/.config/quotacore`, `~/.local/state/quotacore` and `~/.local/share/ai-usage` to remove them too.

## Quick start

To preview the interface from a source checkout with Node/npm dependencies already installed:

```sh
cd app
npm run dev
```

Open Vite's displayed URL with `?sample` to see fictional data. For a native source build, install Rust and the platform's Tauri prerequisites, run `npm ci` in `app`, then `npm run tauri -- dev`. Authenticate in each provider's own CLI before collecting real quotas. The [provider guide](docs/providers.md) explains setup, and [Linux guide](docs/linux.md) covers panels and placement.

## What you get

- **One view across tools.** Session and weekly windows, percentages and reset countdowns sit together in the [desktop view](docs/screenshots/hero-dark.png).
- **A useful size for your workspace.** Compact rows and detailed cards adapt to the available width: [size gallery](docs/screenshots/sizes.png).
- **Clear failure states.** Cached and unavailable data remain distinguishable; see the [state gallery](docs/screenshots/states.png). Missing quota never becomes a reassuring zero.
- **A shared local core.** Desktop and panel readers use the same snapshot, with [Windows and Linux panel layouts](docs/screenshots/taskbar-light.png).
- **Optional quota pacing.** The CLI labels usage as SAVE, NORMAL, SPARE, LAST_CALL or UNKNOWN; [pacing documentation](docs/pace.md) explains ceilings and stale-data handling.
- **Time to limit in your terminal.** See quota forecasts in Claude Code and terminal status bars. [Statusline setup](docs/statusline.md)

## Make it yours

### Five shapes, the same data

Choose Portrait, Landscape, Square, Circle Dial or Pill in **General → Layout & Position**. Circle and Pill show up to three selected providers; Square pages through additional providers. All five share size presets and provider colors.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/shapes-light.png">
  <img src="docs/screenshots/shapes.png" alt="Five shapes with distinct themes and palettes; fictional data" width="1100">
</picture>
<sub>Dot Matrix / Ember · Terminal / Phosphor · Reactor · Brutalist / Acid · Frosted Glass / Acrylic. Fictional data.</sub>

In **Providers → Provider layout**, reorder or hide widget rows without disabling collection. Choose a featured provider or None; Portrait supports Top / Bottom placement. Changes preview immediately; **Save** keeps them. See [configuration](docs/configuration.md) for shape-specific behavior.

In **Providers → Limits and pools**, choose **Automatic**, **Show** or **Hide** for any quota pool, turn on **Separate box for each pool** to split model pools into their own cards, or choose **Show everything** so new limits appear by themselves.

### A size for every workspace

Keep a compact row beside your editor or expand into detailed cards. Each theme uses the same local data.

![Five presets at 85, 100, 120, 150 and 200 percent](docs/screenshots/sizes.png)
<sub>Small: Terminal · Medium: Dot Matrix · Large: Frosted Glass · X-Large: Brutalist · 2X-Large: Reactor. Fictional data.</sub>

Scale text and spacing together from 50% to 300%, with presets or Ctrl +/− and Ctrl+0. Numbers keep their proportions at every size.

![Three themes at 75, 100 and 150 percent scale](docs/screenshots/scale.png)
<sub>75%: Circular Rings / Ocean · 100%: Dot Matrix / Sakura Pink, Light · 150%: Minimal Pace / Emerald, Light. Vivid, fictional data.</sub>

### Find your signal

Every theme includes 12 palettes. In **Colors**, choose **New palette** or **Duplicate**, name it and edit its Dark and Light colors, then **Save**. **Export** copies palette JSON into the transfer field; paste an exported array there and choose **Import** to reuse it. Contrast warnings help flag unreadable combinations.

Choose a quiet Calm look, colorful Vivid palettes or pure black and white Mono. Seventeen themes change the layout as well as the colors. Theme cards in Settings switch designs immediately; every theme supports Auto, Light and Dark appearance.

![Pink, custom violet, blue glass and acid palette examples](docs/screenshots/palettes.png)
<sub>Dot Matrix / Sakura Pink, Light · Terminal / Studio (custom) · Frosted Glass / Acrylic · Brutalist / Acid. Vivid, fictional data.</sub>

### Show all limits

In **Settings → General → Widget content**, turn on **Show all limits** to inspect additional provider quotas, balances and credits. Open **All limits** or the **more limits** disclosure on the widget. The setting defaults to off and carries forward your previous **Show extra windows** choice. Pool choices under **Settings → Providers → Limits and pools** still apply.

The Codex section shows your available reset credits and the earliest upcoming expiry reported by Codex, with a count badge on wide Portrait cards when space allows.

### Know when data needs attention

Cached data stays marked, sign-in failures ask for attention, and unavailable quotas never become zero. Enabled providers without quota data keep an explanatory card, such as **No subscription found**, with setup guidance. Provider logos identify each source; Portrait cards keep equal heights.

![Terminal and Retro LCD show cached, sign-in and rate-limit states](docs/screenshots/states.png)
<sub>Terminal / Phosphor, Dark · Retro LCD / Liquid Crystal, Light. Vivid, fictional data.</sub>

### Your desktop, your settings

Settings open in a separate, resizable window with sidebar categories including **General**, **Quote**, **Theme**, **Colors**, **Shape & Size**, **Display**, **Providers**, **History** and **About**. Linux adds **Queue** and Windows adds **Taskbar**. The sidebar becomes horizontal tabs in narrow windows. Changes preview live; **Save** keeps them, while **Revert** or **Discard** restores saved settings. Change layout in General, the daily quote in Quote, themes in Theme, palettes and colors in Colors, card shape and size in Shape & Size, placement in Display, collection and card order in Providers, and optional log access in History. Calm uses neutral usage ink below 50%, soft amber from 50% and muted red from 80%. Mono adds hollow warning marks and inverse percentage labels. Choose 10, 20 or 30 meter marks; XS uses 10. Optional monitor scale compensation and the fixed type scale are explained in the [design standard](docs/design-spec.md).

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/settings-light.png">
  <img src="docs/screenshots/settings-dark.png" alt="Appearance settings with sidebar navigation, theme picker and Save/Revert controls; fictional data" width="980">
</picture>
<sub>Appearance settings with sidebar · Light and Dark · fictional data.</sub>

Prefer the familiar? System uses your desktop font, light/dark appearance and system accent where supported. It is the default theme.

![System theme adapts to light and dark desktop appearance](docs/screenshots/system.png)
<sub>System / Desktop · Light and Dark · Calm · fictional data.</sub>

### Tray icon and popup

On Windows and Linux, enable **Settings → General → Tray icon** to put a quota badge or ring in the system tray. Click it for session and weekly limits, resets, available forecasts and recent usage history. **Hide desktop widget (tray only)** keeps the desktop clear while a tray is available. See [Linux tray requirements](docs/linux.md#system-tray).

### Quota notifications

Open **Settings → Notifications** to opt into desktop alerts for quota thresholds, projected exhaustion, resets or unused quota close to reset. Quiet hours can span midnight. **Send test notification** checks desktop delivery while the feature is off. `quotacore notify --dry-run` shows eligible events from the current snapshot without sending them.

An optional HTTPS webhook sends the provider, quota window, used percentage, reset time and event type in JSON, Slack or Discord format. It sends quota metadata without account names or email addresses. The endpoint is stored in local `secrets.json`. [Notification settings and CLI details](docs/configuration.md#notifications)

### Seventeen designs, one snapshot

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/themes-light.png">
  <img src="docs/screenshots/themes.png" alt="Eight portrait themes in the first gallery sheet; fictional data" width="1100">
</picture>
<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/themes-new-light.png">
  <img src="docs/screenshots/themes-new.png" alt="Eight more themes and Compact Strip complete the seventeen-theme gallery; fictional data" width="1100">
</picture>
<sub>All 17 designs across two sheets · alternating Light / Dark · Vivid · fictional data. Open the image for full-size detail.</sub>

| Theme | Character |
| --- | --- |
| System | Familiar desktop typography and continuous meters; the default. |
| Dot Matrix | Dotted meters and bold display numbers. |
| Circular Rings | Concentric quota rings with centered totals. |
| Terminal | Monospaced readouts and ruled sections. |
| Frosted Glass | Soft translucent surfaces and capsule meters. |
| Brutalist | Oversized numbers and strong geometric contrast. |
| Compact Strip | Horizontal rows for a narrow desktop footprint. |
| Retro LCD | Segmented display styling and instrument-like columns. |
| Minimal Pace | Quiet typography and restrained progress marks. |
| Reactor | Instrument-style rings with optional motion. |
| Clear Glass | Transparent glass surfaces that let wallpaper show through. |
| Layer | Stacked panels and prominent provider logos. |
| Aurora | Glossy window frames and luminous segmented meters. |
| Crisp | Clean borders and compact, structured readouts. |
| Pebble | Rounded, tactile surfaces and soft tones. |
| Glyph | Expressive typography and graphic quota marks. |
| Pastel Pink | Rose, Blush and Bubblegum palettes with softly rounded cards. |

[Individual light and dark captures](docs/screenshots/themes/) · [Alternate gallery](docs/screenshots/themes-light.png) · [Mono gallery](docs/screenshots/mono.png) (the original ten designs)

![Clear Glass in dark and light appearance over a colorful gradient wallpaper; fictional data, browser preview](docs/screenshots/glass.png)
<sub>Clear Glass · fictional data · CSS wallpaper and browser transparency preview. Clear Glass and Layer request Acrylic on Windows 11 and Blur on Windows 10; actual desktop composition depends on the OS and needs native validation.</sub>

Windows has an optional taskbar strip with independent provider, window and theme settings. Linux integrations include KDE Plasma, GNOME Shell, Waybar, Polybar and i3blocks. The following taskbar/panel images are HTML illustrations using fictional data; native rendering and desktop compatibility need separate testing.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/taskbar-light.png">
  <img src="docs/screenshots/taskbar-dark.png" alt="Windows 11 taskbar strip layout illustration" width="1100">
</picture>
<sub>Windows taskbar strip · desktop Light / Dark · HTML illustration, fictional data.</sub>

![KDE Breeze compact panel layout illustration](docs/screenshots/kde-panel.png)
<sub>KDE Breeze Light · HTML illustration, fictional data.</sub>
![Waybar compact output illustration](docs/screenshots/waybar.png)
<sub>Waybar Dark · HTML illustration, fictional data.</sub>

See [configuration](docs/configuration.md) for every setting and environment override.

## Usage history

Choose a layout in **Settings → History**:

- **Under each card:** a compact 14-day chart with today and seven-day totals.
- **Click a card:** expand one card for a 30-day chart and Today / 7d / 30d totals; Enter or Space works too.
- **Side panel:** an attached panel with a provider selector and Today, 7 days, 30 days, 3 months and 6 months views; the arrow remembers its open state.

In the side panel, select a day in a multi-day **All tools** chart to see its total and a per-tool breakdown. Use the Left and Right arrow keys, Home or End to move between days. Empty slots are selectable and show **No data**.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/history-light.png">
  <img src="docs/screenshots/history.png" alt="Under-card chart, expanded Claude card and side panel with model shares, heatmap and computer totals; fictional data" width="1400">
</picture>
<sub>Three history layouts · Crisp · fictional data, including invented models and computer totals.</sub>

Claude history comes only from Claude Code logs available on **this computer**, not account-wide activity. **Read Claude Code logs** is off by default and requires Save to enable. It reads local usage records to summarize tokens; it does not store or transmit conversation text or create a separate history database. Aggregated usage metadata is included in the local quota snapshot. Turning permission off stops future reads; refresh replaces the previous snapshot.

Optional extras include **API price equivalents** (estimates, not your subscription bill), model shares, an activity heatmap in the side panel, and computer splitting when logs contain two distinct machine types. Synced logs may include other computers; two computers of the same type cannot be distinguished. Model/activity breakdowns cover available parsed records; charts and price totals follow the selected range.

Codex uses **account-wide** daily totals where available. Enable **Read Codex session logs** and save to fill gaps with this computer’s recorded session tokens. The widget labels local totals. Missing days leave a break in the chart and show **No data** on hover. A recorded zero shows **0**. Antigravity CLI (Gemini) history is opt-in and comes from local conversation logs, without prices; that log format is unofficial and may break. History display is separate from permission to read local logs. See [history configuration](docs/configuration.md#widget-usage-history).

### Quota summaries and export

Open **Settings → History** and select **Side panel** to see a provider’s
14-day average, peak and daily peaks, usage streaks, and week comparison.
The same summary is available in **Click a card** after two measured days.
Use **Export CSV** or **Export JSON** in **Settings → History** to save to
Downloads, or run `quotacore history --export csv --days 14` for standard
output. [Quota history and CLI options](docs/configuration.md#quota-history-and-export)

## Supported tools

| Tool | Status | What is shown |
| --- | --- | --- |
| <img src="app/src/icons/providers/claude.svg" width="20" height="20" alt=""> Claude Code | Beta · fixture-tested only | 5-hour and 7-day quota with optional model windows |
| <img src="app/src/icons/providers/codex.svg" width="20" height="20" alt=""> Codex | Beta · fixture-tested only | CLI app-server quota windows and account token history |
| <img src="app/src/icons/providers/gemini.svg" width="20" height="20" alt=""> Antigravity (Gemini) | Recorded live checks for agy | Local agy quota snapshot and explicit refresh |
| <img src="app/src/icons/providers/copilot.svg" width="20" height="20" alt=""> GitHub Copilot | Beta · fixture-tested only | Premium interactions and chat through an internal endpoint |
| <img src="app/src/icons/providers/openrouter.svg" width="20" height="20" alt=""> OpenRouter | Beta · fixture-tested only | API key usage and optional account credits |
| <img src="app/src/icons/providers/deepseek.svg" width="20" height="20" alt=""> DeepSeek API | Beta · fixture-tested only | Currency balances |
| <img src="app/src/icons/providers/jetbrains.svg" width="20" height="20" alt=""> JetBrains AI | Beta · fixture-tested only | Monthly AI credits and top-ups from the local IDE cache |
| <img src="app/src/icons/providers/zai.svg" width="20" height="20" alt=""> Z.ai GLM Coding Plan | Experimental · fixture-tested only | 5-hour token and monthly tool-call windows |
| <img src="app/src/icons/providers/moonshot.svg" width="20" height="20" alt=""> Moonshot / Kimi | Experimental · fixture-tested only | USD API balance |
| <img src="app/src/icons/providers/siliconflow.svg" width="20" height="20" alt=""> SiliconFlow | Experimental · fixture-tested only | CNY API balance |
| <img src="app/src/icons/providers/openai_admin.svg" width="20" height="20" alt=""> OpenAI API spend | Experimental · fixture-tested only | This month’s organization spend via admin key |
| <img src="app/src/icons/providers/anthropic_admin.svg" width="20" height="20" alt=""> Anthropic API spend | Experimental · fixture-tested only | This month’s organization spend via admin key |

Stable marks recorded live-source checks; beta adapters still need live-account acceptance; experimental adapters have not been tried with a real account. [Sources, credentials and limitations](docs/providers.md) are documented per provider. See [provider troubleshooting](docs/provider-troubleshooting.md) for error states and recovery steps.
Gemini quota support requires Antigravity. Direct Gemini CLI quota collection is pending a documented local quota source. See [provider setup and limitations](docs/providers.md).

![Layer, Crisp and Pastel cards show provider logos, quota windows and a Gemini No subscription found explanation; fictional data](docs/screenshots/providers.png)

The widget marks cached readings as stale and can show sign-in, rate-limit, subscription, source or response-format errors on an enabled provider’s card. Missing measurements appear as unknown. The widget hides disabled providers and providers whose required source is absent at setup.

If the OpenAI or Anthropic spend refresh fails, the stale total can come from an earlier UTC month.

## Platforms

| Environment | Status |
| --- | --- |
| Windows 10/11 | Native widget and strip implemented; live desktop community testing wanted |
| KDE Plasma 6 Wayland | Tested: native layer-shell widget, 16-minute memory run, panel widget in plasmoidviewer |
| KDE X11, GNOME Wayland/X11 | Community testing wanted |
| Ubuntu 24.04 | `.deb` and AppImage install and launch checked in CI under Xvfb; desktop use community testing wanted |
| Fedora | `.rpm` install checked in a CI container; launch and desktop use community testing wanted |
| Hyprland / Sway | Layer-shell and Waybar implemented; community testing wanted |
| Xfce, Cinnamon, MATE, i3 and other X11 desktops | Positioning/panel paths available; community testing wanted |

[Linux details](docs/linux.md) explain the GTK3 layer-shell dependency, GNOME fallback and distribution differences.

## Command queue on Linux

The command queue is experimental and available only on Linux. Add jobs from the
command line, for example with
`python3 -m quotacore queue add -- codex exec "Review the tests"`.
**Settings → Queue** shows read-only job status.

Run the worker as the user who added the jobs. It runs each command from the
directory where it was added, passes its arguments without invoking a shell,
and inherits that user's environment from the worker process. The worker
estimates when to start each job from the saved quota snapshot. The estimate
can be wrong. A job that leaves a background process running blocks later
jobs until that process exits.

The queue does not store or display job output. Jobs write to the
`queue run-due` process's stdout and stderr. The supplied systemd service
discards both streams. The optional timer requires manual installation and
activation. See the [queue setup instructions](docs/plans/queue.md).

## How it works

The widget reads a local JSON snapshot. A separate Python collector calls the enabled providers through their APIs, installed CLIs or local quota caches and writes that snapshot. Panel integrations read the same file; passive reads do not collect quotas. [Set up providers and authentication](docs/providers.md) before enabling real collection.

While provider settings load, the widget keeps its saved layout and shows any available quota readings. If the widget reports a provider settings error, choose **Retry** to load and apply the settings again.

## Privacy & security

If provider setup is still pending, the widget asks which providers to track. All providers stay disabled until you choose **Start**. For CLI setup, use `quotacore init` with a deb or rpm install. From the repository root, run `python3 -m quotacore init` on Linux or `py -3 -m quotacore init` on Windows. New providers default off. The widget reads a local snapshot. Collection can contact provider services using existing credentials: Claude's `~/.claude/.credentials.json`, Codex/agy CLI-managed authentication, GitHub CLI's token, or API keys for OpenRouter, DeepSeek, Z.ai, Moonshot, SiliconFlow, OpenAI Admin and Anthropic Admin from environment variables or local `secrets.json`. JetBrains reads a local quota XML file.

Requests retrieve usage or balances; the collector does not submit prompts or request model completions. Optional Claude and Codex local history read session logs only after explicit permission; conversation text is not retained or sent. Codex account totals are available independently of the log permission. Passive panel reads make no network requests; explicit refresh runs the collector. There is no application telemetry or analytics code. Third-party CLIs retain their own networking behavior. Snapshots, observations and pace history stay local and can contain sensitive usage metadata; do not attach raw files to issues. See the [security model](docs/security-model.md) for credential destinations, plaintext key storage, process limits, retention and verification; [provider data boundaries](docs/providers.md) describe adapter support.

In **Settings → General → Privacy**, **Hide account details** replaces account identity shown in the widget, tray, and Settings preview with labels such as “Account 1”. It also redacts terminal output, including `"account": null` in `quotacore status --json`. This display setting defaults off. The local snapshot on disk retains its original contents.

**Show service status badges** also defaults off. When enabled and saved, the collector checks the public status JSON for active Claude, OpenAI and GitHub Copilot providers at most once per site every 10 minutes. The HTTPS requests use a generic User-Agent and carry no accounts, credentials or cookies. A **Service degraded** badge opens the provider’s public status page in your browser.

### Optional daily quote

Off by default. When on, AI Usage contacts en.wikiquote.org (and wikidata.org) once a day. No account or identifiers are sent.

`quotacore quote --mode mixed --json` explicitly opts into a daily fetch. All modes share `quote-cache.json` in the state directory, including a failed-attempt date to avoid retries until tomorrow. Offline results retain their original date. The daily round batches twelve same-date Wikiquote pages and one Wikidata sitelink lookup; it is at most two HTTP requests, with no redirects, cookies or credentials. Born/died modes fall back to the daily pick when no verified anniversary exists. Source and CC BY-SA 4.0 attribution are accessible from every shape. Pill uses a quote button and full-text dialog because its quota strip has no space for a readable quote.

## FAQ

**Why does this differ from the provider dashboard?** Sources refresh at different times; cached data, different quota windows and API balances are not interchangeable. Check the source and state before comparing.

**What happens when credentials expire?** The source reports an authentication error or marked cached data. Sign in again through the provider's tool; the widget does not renew credentials.

**Does it read my prompts?** It never submits prompts or requests completions. Optional Claude history opens local conversation log files to extract usage metadata; it does not retain or transmit message content. Log access defaults off. Optional status-line hooks extract quota fields from their input; never share raw hook payloads.

**Why won't a corner stick on Wayland?** Fixed placement needs compositor layer-shell support and the GTK3 runtime. GNOME normally uses an ordinary window; choose its panel integration or the documented XWayland option.

**Can I use it without an account?** Open the source preview with `?sample` for fictional data. Real quotas require the corresponding provider credentials; collection stays off until you opt in.

**Are installers available?** Yes, from GitHub Releases. Treat the AUR and Flatpak recipes in `packaging` as previews.

**Can I share my palette?** Export its JSON from Settings. Share only palette colors; snapshots and settings can contain sensitive usage or local metadata.

## Roadmap

v0.1 installers, AUR and winget distribution, release signing, more providers (including Cursor, Kiro, Amp and Grok), multi-monitor improvements and native desktop acceptance across more environments. These are plans, not current integrations.

## Contributing

Bug reports, provider samples with invented data, and desktop compatibility checks are welcome. Read the [changelog](CHANGELOG.md) and [contribution guide](CONTRIBUTING.md), use the issue templates, and report vulnerabilities through [SECURITY](SECURITY.md).

## License

AI Usage is licensed under the [MIT License](LICENSE). Bundled font dependencies retain their own upstream licenses; see the app's font resources. Provider names identify compatible tools and do not imply affiliation.
