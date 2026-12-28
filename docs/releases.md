# Release workflow notes

A green build is not an installer acceptance test; install the produced packages before publishing.

[CI](../.github/workflows/ci.yml) builds the frontend and runs Rust tests on Linux and Windows. It also runs the full Python suite and headless browser acceptance on Linux, Python security tests on both platforms, and native window checks under Xvfb on Linux and WebView2 on Windows. The release-please workflow watches `main`, prepares a Conventional Commits version/changelog PR, and creates a version tag when that PR is merged. Enable Actions permissions to create pull requests in the repository settings before using it.

The [release manifest](../.release-please-manifest.json) records the current version. The root Python strategy updates Python metadata. Extra JSON/TOML updaters synchronize the frontend, Tauri and Rust package/lock versions. Review every generated version change before merging.

Installer builds run for pushed `v*` tags. Release-please also dispatches the same build workflow at the released tag using `workflow_dispatch`, because tags created with `GITHUB_TOKEN` do not start another push workflow. This avoids needing a personal access token. Both check out `refs/tags/<tag>`, so a branch with the same name is never built, and share a concurrency group for the tag.

The [build matrix](../.github/workflows/build.yml) targets Windows x86_64 (with embedded Python or slim, each with NSIS and MSI installers) and Linux x86_64 (AppImage, deb and Fedora-targeted rpm). Artifacts get OS/architecture prefixes. After all builds and the Linux installer smoke test pass, the upload job writes `SHA256SUMS.txt` and attaches seven installers to the tag's release. If no release exists, it creates a draft. Reruns can replace matching assets in a draft or finish an upload that has no `SHA256SUMS.txt` yet or an empty one; the old checksum file is removed first and the new one goes last. Once a published release has that file, the workflow refuses to replace its assets, so tag a new release instead. Checksums verify file integrity. Installer signing is pending.

On Linux the build first runs `scripts/pin-linuxdeploy.sh`, which places AppImage tools and the AppImage runtime with fixed SHA-256 digests in Tauri's cache. Tauri downloads a tool only when that file is missing, so recheck the names and digests when upgrading the Tauri CLI.

The Linux smoke test installs and launches the deb and AppImage under Xvfb and installs the rpm in a Fedora container. Before publishing, verify package contents, Python/provider CLI discovery, clean-machine startup, Windows installer and desktop behavior, and native panel configurations. The rpm dependency names target Fedora. AUR and winget publication are separate from this pipeline.

Implementation references: [release-please action](https://github.com/googleapis/release-please-action), [extra version file updaters](https://github.com/googleapis/release-please/blob/main/docs/customizing.md), [Tauri GitHub builds](https://v2.tauri.app/distribute/pipelines/github/).

All external actions are pinned to full commit SHAs; Rust is pinned to 1.99.1 and release builds use `--locked`. Installer builds request GitHub artifact provenance with job-scoped `id-token: write` and `attestations: write`. Private repository builds skip the attestation step. Verify provenance for each downloaded installer against this repository and record the result for that exact filename and release, alongside its checksum result. Windows Authenticode signing requires a separate check.


## Release acceptance

Before tagging, record the exact candidate commit and compare the intended version
with the release manifest, changelog, npm manifest, both npm lock versions, Tauri
manifest, Cargo manifest and its single root package lock entry, Python project
metadata and Python module version. `quotacore` has the same version in its own
manifest and in the `Cargo.lock` of both `app/src-tauri` and `app/native-widget`;
`ai-usage-native` keeps a version of its own. Open the installation and uninstall
links from the candidate README.

For the seven generated installers, record the filename, checksum and provenance
result. Check the four Windows installers independently: both with-python
formats must contain the embedded interpreter and DLL, both slim formats must
omit the embedded runtime, and all four must contain quotacore. Verify startup
and interpreter selection with clean profiles. For Fedora, inspect the RPM
requirements and run the installed widget under Xvfb; check the actual main
widget separately from the Settings and tray windows. Check the AppImage's
system and bundled WebKit paths individually. Test the Gemini plan hook,
plan-preserving refresh and compact plan label with synthetic data in the
downloaded candidate before recording package acceptance.
