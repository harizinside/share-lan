#!/bin/sh
# Installer for share·lan (share-lan) — macOS, Ubuntu, Fedora, and other Linux.
# Downloads the prebuilt binary from the latest GitHub release. No Python, no
# compiler, no package manager needed.
#
#   curl -LsSf https://raw.githubusercontent.com/harizinside/share-lan/main/install.sh | sh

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
need tar
need sha256sum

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

info "Looking for the latest release…"
tag=""
for candidate in $(curl -fsSL "https://api.github.com/repos/$REPO/releases?per_page=30" \
    | grep -o '"tag_name": *"[^"]*"' \
    | sed 's/.*"tag_name": *"//; s/"$//'); do
    # Only the releases that ship a binary have a SHA256SUMS file.
    if curl -fsSL "https://api.github.com/repos/$REPO/releases/tags/$candidate" \
        | grep -q '"name": *"SHA256SUMS"'; then
        tag="$candidate"
        break
    fi
done
[ -n "$tag" ] || err "No release with a downloadable binary was found yet."

info "Downloading sharelan $tag ($asset)…"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
base="https://github.com/$REPO/releases/download/$tag"
curl -fsSL -o "$tmp/$asset" "$base/$asset" || err "The download failed."
curl -fsSL -o "$tmp/SHA256SUMS" "$base/SHA256SUMS" || err "The checksum file is missing."

expected=$(grep -E "[[:space:]]\*?$asset\$" "$tmp/SHA256SUMS" | awk '{print $1}' | head -1)
[ -n "$expected" ] || err "$asset is not listed in SHA256SUMS."
actual=$(sha256sum "$tmp/$asset" | awk '{print $1}')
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
