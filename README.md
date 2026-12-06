# AI Usage

See your AI coding quotas and reset times in a desktop widget for Windows and Linux.

<img src="docs/screenshots/demo.webp" width="740" alt="Fictional Claude Code and Codex quotas in six widget themes, followed by token history and color-coded reset-credit expiries">

- Keep quotas visible beside your editor, in the tray, or in your desktop panel.
- See reset countdowns, forecasts and an even-pace marker where data is available.
- Review token history and daily quota peaks, then export quota history as CSV or JSON.
- Choose from 17 themes and six shapes, including a translucent Clear Glass theme.

## Install

Get the x64 packages from [GitHub Releases](https://github.com/Berkayr/ai-usage-widget/releases/latest).

- **Windows 10/11:** Run the `with-python` setup EXE. The installer is unsigned and Smart App Control can block it.
- **Debian / Ubuntu:** Download the `.deb` and run `sudo apt install ./linux-x86_64-ai-usage_*_amd64.deb`.
- **Fedora:** Download the `.rpm` and run `sudo dnf install ./linux-x86_64-ai-usage-*.rpm`.
- **Other Linux distributions:** Download the AppImage, make it executable and run it. Linux requires Python 3.10+.

On Linux x64, the installer script selects a release package and checks its SHA-256 checksum.

```sh
curl -fsSL https://raw.githubusercontent.com/Berkayr/ai-usage-widget/main/scripts/install.sh | sh
```

Open AI Usage, choose the providers to track, and select **Start**. Install and sign in to the required provider tools first. The desktop guide covers MSI and slim installers, AppImage dependencies, source builds and tested desktops. [Installation details](docs/desktop-guide.md#install) · [Platform matrix](docs/desktop-guide.md#platforms) · [Provider setup](docs/providers.md)

## Theme gallery

![Six widget themes with fictional quotas, including Clear Glass, Dot Matrix, Retro LCD and Pastel](docs/screenshots/themes.png)

Settings offers Auto, Light and Dark appearance, palettes, scale and six shapes. On KDE Wayland, Clear Glass can use compositor blur where supported. The desktop app uses GTK3 layer-shell for fixed placement on supported Wayland compositors and window-manager hints on X11. [Appearance guide](docs/desktop-guide.md#make-it-yours) · [Linux desktop support](docs/linux.md)

## Usage history and reset credits

![The widget beside a token history panel with a daily chart and per-tool totals, showing fictional data](docs/screenshots/history.png)

Open the history panel for token charts and per-tool activity. Quota history includes daily peaks and week comparisons where enough samples exist. Use **Settings → History** to select a layout or export quota history. [History and export](docs/desktop-guide.md#usage-history)

![A fictional Codex quota card with reset-credit expiries highlighted by urgency](docs/screenshots/reset-credits.png)

Codex can show the remaining reset credits and mark approaching expiries with color. Claude Code limit reset grants are opt-in. [Limit settings](docs/desktop-guide.md#show-all-limits)

## Settings and desktop integrations

![Settings window showing the theme picker and sidebar categories](docs/screenshots/settings-dark.png)

Use **Settings** to arrange provider cards, select quota pools and configure the tray popup. Windows also has an optional taskbar strip. Linux integrations include Waybar, GNOME Shell, KDE Plasma, Polybar and i3blocks. A terminal statusline is available for Claude Code and other bars that run commands. [Settings reference](docs/configuration.md) · [Linux integrations](docs/linux.md#shared-panel-data) · [Statusline setup](docs/statusline.md)

## How it compares

| Format | Where you see it | Platforms | Data sources |
| --- | --- | --- | --- |
| AI Usage desktop widget | Desktop, tray or panel | Windows and Linux | Local snapshot populated from enabled provider APIs, CLIs or caches |
| Menu-bar tracker, such as CodexBar | Menu-bar item and popup | macOS for the menu-bar app | Provider quotas and usage sources vary by adapter |
| CLI report, such as ccusage | Terminal or script output | Systems with a supported runtime | Local session logs for token and cost reports |

## Privacy & security

Collection requires provider opt-in. The widget and passive panel readers use a local snapshot. Enabled collectors may contact provider services using existing CLI logins or credentials. AI Usage has no telemetry and does not import browser cookies. Local log access is optional and usage snapshots contain aggregates. The security model covers credentials, optional requests and what stays on disk. [Security model](docs/security-model.md)

## Supported tools

Claude Code, Codex and Antigravity (Gemini) are the primary tools. Adapters also cover GitHub Copilot, OpenRouter, DeepSeek and JetBrains AI, with experimental sources for other balances and API spend. Direct Gemini CLI quota collection is unavailable. The provider matrix lists sources, credentials and fixture versus live coverage. [Providers and limitations](docs/providers.md) · [Troubleshooting](docs/provider-troubleshooting.md)

## Configuration

Settings preview live. Select **Save** to keep changes. The configuration guide documents the settings and snapshot paths, environment overrides and optional notifications. The architecture guide covers the collector CLI and the local snapshot shared by integrations. [Configuration](docs/configuration.md) · [Architecture](docs/architecture.md)

## Uninstall

Turn off **Start at login** first. In Windows 11, open **Settings → Apps → Installed apps → AI Usage → Uninstall**. Windows 10 uses **Apps & features**. Use `sudo apt remove ai-usage` on Debian or Ubuntu, `sudo dnf remove ai-usage` on Fedora, or `sh scripts/install.sh --uninstall` from a checkout for the script-installed AppImage. Settings and usage metadata remain on disk. [Data and integration cleanup](docs/desktop-guide.md#uninstall)

## More documentation

[Source preview with fictional data](docs/desktop-guide.md#quick-start) · [FAQ](docs/desktop-guide.md#faq) · [Experimental Linux command queue](docs/desktop-guide.md#command-queue-on-linux) · [CI workflow](.github/workflows/ci.yml)

## Roadmap

AUR and winget packaging, release signing, more providers, multi-monitor improvements and native desktop testing are tracked in the desktop guide. [Roadmap](docs/desktop-guide.md#roadmap)

## Contributing

Bug reports, fictional provider fixtures and desktop compatibility checks are welcome. Use the issue templates for bugs and the security policy for vulnerabilities. [Contribution guide](CONTRIBUTING.md) · [Changelog](CHANGELOG.md) · [Security policy](SECURITY.md)

## License

AI Usage is MIT licensed. Bundled fonts retain their upstream licenses. Provider names identify compatible tools and do not imply affiliation. [MIT License](LICENSE) · [Font licenses](app/src/fonts/README.md)
