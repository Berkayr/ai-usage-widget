# winget manifests

`manifests/` mirrors the layout of [microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs).
Each version folder holds the three files a submission needs. They validate against the
v1.9.0 JSON schemas in `microsoft/winget-cli/schemas/JSON/manifests`.

The package installs the `with-python` NSIS setup, which runs without a host Python.
Its checksum comes from the release's `SHA256SUMS.txt`.

To submit a version, copy its folder to the same path in a fork of `winget-pkgs` and open
a pull request, or run `wingetcreate submit <folder>` on Windows.
