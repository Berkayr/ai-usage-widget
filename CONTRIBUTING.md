# Contributing

Start with an issue describing a reproducible problem or the proposed behavior. For a new provider, document the quota source, authentication boundary, schema and failure modes before implementing an adapter. Use fictional fixture data; never submit raw account exports, tokens, machine names, personal paths, plans tied to a person, or real screenshots.

## Development

See the [architecture overview](docs/architecture.md) for the collector, desktop app, and snapshot lifecycle.

Python 3.10+, Node/npm and Rust are required. Native builds also need the platform's Tauri prerequisites. From the repository root:

```sh
python3 -m unittest discover -s tests
npm --prefix app ci
node --test tests/*.mjs
cargo test --locked --manifest-path app/src-tauri/Cargo.toml
cargo test --locked --manifest-path app/src-tauri/core/Cargo.toml
cargo build --manifest-path app/src-tauri/core/Cargo.toml --features test-hooks
python3 tests/parity/run.py app/src-tauri/target/debug/quotacore-cli
```

The parity suite gives the Python and Rust collectors the same files, programs and server replies, and compares their output and stored files. It takes several minutes; add a name filter such as `quote/`, or set `PARITY_EVERY=10` to run every tenth case. A change to one collector needs the same change in the other.

The Node browser tests require Chrome and rebuild the frontend when the build is missing or stale. To run only the browser regression suite, use `npm --prefix app run test:browser` from the repository root after installing the app dependencies. Set `CHROME_BIN` to override the executable path. See the [browser test commands](docs/tools/README.md).

For native development, also install quotacore into the Python environment used by the launcher; see [packaging](packaging/README.md) for virtual environment setup and discovery.

Keep changes focused. Update user-facing docs when behavior changes. For README visuals, run `node docs/tools/capture-demo.mjs` from the root and inspect the affected images. Use `node docs/tools/screenshots.mjs` for the older gallery and its layout checks. Run `node --test tests/documentation.mjs` to check local documentation links and the gallery space algorithm. Screenshot generation also rejects gallery scenes with an empty content rectangle larger than 12% of the canvas. It uses only headless Chrome and fictional fixtures. Native desktop behavior needs an actual desktop check; a browser illustration cannot validate window positioning or Win32 rendering. Include the platform, validation performed and remaining limits in the pull request.

Provider collection tests must be isolated from real credentials and state. Do not run the real collector merely to verify documentation. Hosted CI runs the Node suite on Linux, builds the frontend on both Linux and Windows, and runs Rust tests on both platforms. See the [release workflow notes](docs/releases.md) for distribution builds.

## Commit messages

Use Conventional Commits: `type(scope): imperative description`, without a final period. Types: `feat`, `fix`, `docs`, `refactor`, `perf`, `test`, `build`, `ci`, `chore`. Useful scopes: `tray`, `linux`, `core`, `theme`, `readme`.

Examples: `fix(linux): preserve corner margin after scaling`, `docs(readme): explain provider authentication`. Use `!` or a `BREAKING CHANGE:` footer for incompatible behavior. Release-please uses these messages to prepare version/changelog pull requests; release publication remains a maintainer action.

The project is licensed under the [MIT License](LICENSE). Do not add proprietary fonts or assets without redistribution rights.
