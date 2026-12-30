# winget manifest

These three files get submitted to
[microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs) once the first Rust release
is out.

1. Publish the release, so the binary and `SHA256SUMS` exist.
2. Copy the SHA-256 of `sharelan-windows-x86_64.exe` from `SHA256SUMS` into
   `InstallerSha256` in `harizinside.ShareLan.installer.yaml`.
3. Set `PackageVersion` in all three files, plus `ReleaseDate` and the tag in the URLs.
4. In a fork of `microsoft/winget-pkgs`, put the three `.yaml` files in
   `manifests/h/harizinside/ShareLan/<version>/`.
5. Run `winget validate --manifest <that folder>` and open a pull request against `master`.

Every new version needs its own pull request. Users then update with
`winget upgrade harizinside.ShareLan`; `sharelan update` points them there.
