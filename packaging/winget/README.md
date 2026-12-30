# winget manifest

The files in this folder are the manifest that gets submitted to
[microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs) once the first
Rust release is out.

## Before submitting

1. Publish the release (tag `v0.1.0`) so the binary and `SHA256SUMS` exist.
2. Copy the SHA256 of `sharelan-windows-x86_64.exe` from `SHA256SUMS`.
3. Replace `REPLACE_WITH_THE_SHA256_FROM_THE_RELEASE` in both YAML files with it.
4. Update `PackageVersion`, `ReleaseDate` and the release tag in the URLs.

## Where the files go

```
manifests/h/harizinside/sharelan/<version>/sharelan.yaml
manifests/h/harizinside/sharelan/<version>/sharelan.locale.en-US.yaml
```

The identifier `harizinside.ShareLan` decides the path: the publisher is the
part before the dot, the package name the part after it, lower-cased.

## Submitting

1. Fork `microsoft/winget-pkgs` and create a branch.
2. Add the two files at the path above.
3. Run the package validator: <https://aka.ms/winget-cli> →
   `winget validate --manifest-directory manifests/h/harizinside/sharelan/<version>`
   (or push the branch and let the automated checks run).
4. Open a pull request against `master`.

The automated checks verify the URL, the checksum, the version format and the
file layout. A maintainer of winget-pkgs merges the pull request, usually
within a day.

## After the merge

`sharelan update` detects a winget installation and points at
`winget upgrade sharelan` instead of replacing the binary itself.
