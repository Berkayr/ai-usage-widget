<h1><img src="docs/assets/logo.svg" height="48" alt=""> AI Usage</h1>

**AI coding quotas and reset times on your desktop.** For developers using Claude Code, Codex or Gemini through Antigravity on Windows and Linux.

<img src="docs/store/demo.webp" width="760" alt="Animated tour of AI Usage quotas and reset countdowns, themes, history, reset credits, desktop integration and Settings">

- See usage, reset countdowns and pace forecasts as you work.
- Review token history with clearly labeled local and account-wide coverage, API price estimates with coverage labels, and daily quota peaks. Export quota history as CSV or JSON.
- Keep quotas and local reset times in a themed desktop widget, tray popup or live terminal panel, or view quotas in a supported desktop panel.

## Install

[**Windows 10/11**](packaging/README.md#windows-with-python-and-slim) · [**Debian / Ubuntu**](docs/desktop-guide.md#install) · [**Fedora**](docs/desktop-guide.md#install) · [**Linux AppImage**](docs/desktop-guide.md#install) · [**Download from GitHub Releases**](https://github.com/Berkayr/ai-usage-widget/releases/latest)

On Windows x64, use the `with-python` setup EXE. Smart App Control can block the unsigned installer. On Linux x64, choose the deb, rpm or AppImage and use Python 3.10 or later. Open AI Usage, choose your providers, and select **Start**. [Install guide](docs/desktop-guide.md#install) · [Uninstall](docs/desktop-guide.md#uninstall) · [Platform matrix](docs/desktop-guide.md#platforms) · [Provider setup](docs/providers.md)

<a href="https://slint.dev"><img src="docs/assets/made-with-slint.png" height="64" alt="Made with Slint"></a>

## Gallery

The screenshots use fictional quota and history data.

![AI Usage beside a code editor, showing session and weekly quotas and reset countdowns for Claude Code, Codex and Gemini](docs/store/hero.png)

![Four themes on a shared dark backdrop, including light Retro LCD and Pastel Pink](docs/store/themes.png)

![Clear Glass widget and history panel showing daily token totals and quota peaks](docs/store/history.png)

![Codex quota card with two reset credits and color-coded expiry countdowns](docs/store/reset-credits.png)

![AI Usage tray popup above an illustrated KDE Plasma 6 panel](docs/store/desktop-integration.png)

![Dark Settings window with the theme picker and sidebar categories](docs/store/settings.png)

## Supported tools

The primary providers are Claude Code, Codex and Gemini through Antigravity. Adapters also cover GitHub Copilot, OpenRouter, DeepSeek and JetBrains AI. Features depend on the enabled source. [Provider matrix](docs/providers.md) · [Troubleshooting](docs/provider-troubleshooting.md)

## Privacy & security

Provider collection is opt-in. The widget and passive panel readers use a local snapshot. Enabled collectors can contact providers using existing CLI logins or credentials. AI Usage has no telemetry and does not import browser cookies. [Security model](docs/security-model.md)

## Documentation

- [Appearance and shapes](docs/desktop-guide.md#make-it-yours) · [History and export](docs/desktop-guide.md#usage-history) · [Settings reference](docs/configuration.md)
- [Linux desktop and panel integrations](docs/linux.md) · [Terminal statusline](docs/statusline.md) · [Collector CLI and snapshot architecture](docs/architecture.md)
- [Source preview](docs/desktop-guide.md#quick-start) · [FAQ](docs/desktop-guide.md#faq) · [CI workflow](.github/workflows/ci.yml)

## Roadmap

AUR and winget packaging, release signing and native desktop testing are tracked in the [desktop guide](docs/desktop-guide.md#roadmap).

## Contributing

Bug reports, fictional provider fixtures and desktop compatibility checks are welcome. [Contribution guide](CONTRIBUTING.md) · [Changelog](CHANGELOG.md) · [Security policy](SECURITY.md)

## License

AI Usage is [MIT licensed](LICENSE). Bundled fonts retain their [upstream licenses](app/src/fonts/README.md). The native Linux widget uses [Slint](https://slint.dev) under its [royalty-free license](https://github.com/slint-ui/slint/blob/v1.19.0/LICENSES/LicenseRef-Slint-Royalty-free-2.0.md); its badge is © SixtyFPS GmbH, [CC BY-ND 4.0](https://creativecommons.org/licenses/by-nd/4.0/). Provider names identify compatible tools and do not imply affiliation.
