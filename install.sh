#!/bin/sh
# Installer for share·lan (share-lan) — macOS, Ubuntu, Fedora, and other Linux.
# Downloads the prebuilt binary from the latest GitHub release. No Python, no
# compiler, no package manager needed.
#
#   curl -LsSf https://raw.githubusercontent.com/harizinside/share-lan/main/install.sh | sh
#
# Set SHARELAN_VERSION (e.g. v0.1.0-rc.1) to install a specific release.

set -eu

REPO="harizinside/share-lan"
INSTALL_DIR="${SHARELAN_INSTALL_DIR:-$HOME/.local/share/sharelan}"
BIN_DIR="${SHARELAN_BIN_DIR:-$HOME/.local/bin}"
OLD_DIR="$HOME/.local/share/lanshare"

err() {
    echo "✗ $1" >&2
    exit 1
}

info() {
    echo "→ $1"
}

need() {
    command -v "$1" >/dev/null 2>&1 || err "$1 is required but was not found."
}

need curl

# macOS ships shasum; most Linux systems ship sha256sum.
if command -v sha256sum >/dev/null 2>&1; then
    sha256() { sha256sum "$1" | awk '{print $1}'; }
elif command -v shasum >/dev/null 2>&1; then
    sha256() { shasum -a 256 "$1" | awk '{print $1}'; }
else
    err "sha256sum or shasum is required but neither was found."
fi

os_name=$(uname -s | tr '[:upper:]' '[:lower:]')
arch=$(uname -m)
case "$os_name" in
    linux)
        asset="sharelan-linux-$arch"
        ;;
    darwin)
        asset="sharelan-macos-$arch"
        ;;
    *)
        err "$os_name is not supported. Windows? Use install.ps1 instead."
        ;;
esac
case "$arch" in
    x86_64 | aarch64 | arm64) ;;
    *) err "$arch is not supported." ;;
esac
# arm64 is what some systems call aarch64
case "$asset" in
    *arm64) asset=$(echo "$asset" | sed 's/arm64/aarch64/') ;;
esac

version="${SHARELAN_VERSION:-}"
if [ -n "$version" ]; then
    base="https://github.com/$REPO/releases/download/$version"
else
    base="https://github.com/$REPO/releases/latest/download"
fi

info "Downloading sharelan ${version:-(latest release)} ($asset)…"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
curl -fsSL -o "$tmp/$asset" "$base/$asset" || err "The download failed: $base/$asset"
curl -fsSL -o "$tmp/SHA256SUMS" "$base/SHA256SUMS" || err "The checksum file is missing."

expected=$(grep -E "[[:space:]]\*?$asset\$" "$tmp/SHA256SUMS" | awk '{print $1}' | head -1)
[ -n "$expected" ] || err "$asset is not listed in SHA256SUMS."
actual=$(sha256 "$tmp/$asset")
if [ "$expected" != "$actual" ]; then
    err "Checksum mismatch - the download was corrupted, nothing was installed."
fi
info "Checksum verified."

mkdir -p "$INSTALL_DIR" "$BIN_DIR"
mv "$tmp/$asset" "$INSTALL_DIR/sharelan"
chmod +x "$INSTALL_DIR/sharelan"
rm -f "$BIN_DIR/sharelan" "$BIN_DIR/lanshare"
ln -sf "$INSTALL_DIR/sharelan" "$BIN_DIR/sharelan"

# The old Python install is replaced by the binary.
if [ -d "$OLD_DIR" ]; then
    info "Removing the old Python installation…"
    rm -rf "$OLD_DIR"
fi

echo ""
echo "✓ sharelan installed at $BIN_DIR/sharelan"

case ":$PATH:" in
    *":$BIN_DIR:"*) ;;
    *)
        echo ""
        echo "  $BIN_DIR isn't on your PATH yet. Add this line to your shell profile"
        echo "  (~/.bashrc, ~/.zshrc, etc.), then open a new terminal:"
        echo ""
        echo "    export PATH=\"$BIN_DIR:\$PATH\""
        ;;
esac

echo ""
echo "  Try: sharelan --help (update: sharelan update)"
