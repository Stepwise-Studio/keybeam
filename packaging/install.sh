#!/bin/sh
# Keybeam installer: binary + desktop entry + icon + systemd user unit,
# then binds Alt+Space through GNOME custom keybindings.
#
# Two modes:
#   1. From an extracted release tarball (this script sits next to the
#      `keybeam` binary): installs from the local files.
#   2. Via curl|sh: downloads the latest GitHub release tarball
#      (checksum-verified when a .sha256 asset is published), then
#      installs from it.
set -eu

HERE=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
PREFIX="$HOME/.local"
NO_BIND=0
REPO="Stepwise-Studio/keybeam"

for arg in "$@"; do
    case "$arg" in
        --prefix=*) PREFIX=${arg#--prefix=} ;;
        --no-bind) NO_BIND=1 ;;
        -h|--help)
            echo "Usage: ./install.sh [--prefix DIR] [--no-bind]"
            exit 0 ;;
        *) echo "Unknown option: $arg" >&2; exit 2 ;;
    esac
done

BIN_DIR="$PREFIX/bin"
APPS_DIR="$PREFIX/share/applications"
ICON_DIR="$PREFIX/share/icons/hicolor/scalable/apps"
UNIT_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"

fetch() { # url dest
    if command -v curl >/dev/null 2>&1; then
        curl -fsSL "$1" -o "$2"
    elif command -v wget >/dev/null 2>&1; then
        wget -qO "$2" "$1"
    else
        echo "error: curl or wget is required to download the release" >&2
        exit 1
    fi
}

SRC=""
TMPDIR_WORK=""
if [ -x "$HERE/keybeam" ] && [ -f "$HERE/packaging/keybeam.desktop" ]; then
    SRC="$HERE"
else
    # Bootstrap mode: fetch the latest release tarball.
    TMPDIR_WORK=$(mktemp -d)
    trap 'rm -rf "$TMPDIR_WORK"' EXIT
    API="https://api.github.com/repos/$REPO/releases/latest"
    META="$TMPDIR_WORK/release.json"
    ASSET=$(curl -fsSL "$API" 2>/dev/null \
        | sed -n 's/.*"browser_download_url": *"\([^"]*keybeam-[^"]*-linux-x86_64\.tar\.gz\)".*/\1/p' \
        | head -1) || ASSET=""
    if [ -z "$ASSET" ]; then
        echo "error: could not find a release tarball at $API" >&2
        echo "Download one manually from https://github.com/$REPO/releases" >&2
        exit 1
    fi
    fetch "$ASSET" "$TMPDIR_WORK/pkg.tar.gz"
    SHA_URL="${ASSET}.sha256"
    if fetch "$SHA_URL" "$TMPDIR_WORK/pkg.tar.gz.sha256" 2>/dev/null; then
        (cd "$TMPDIR_WORK" && sha256sum -c pkg.tar.gz.sha256 >/dev/null) \
            || { echo "error: checksum verification failed" >&2; exit 1; }
        echo "Checksum verified."
    fi
    tar -xzf "$TMPDIR_WORK/pkg.tar.gz" -C "$TMPDIR_WORK"
    SRC=$(dirname -- "$(find "$TMPDIR_WORK" -maxdepth 2 -name keybeam -type f | head -1)")
    [ -n "$SRC" ] || { echo "error: release tarball has no keybeam binary" >&2; exit 1; }
fi

for dep in gsettings xdg-open; do
    command -v "$dep" >/dev/null 2>&1 \
        || echo "warning: $dep not found; some Keybeam actions need it" >&2
done

mkdir -p "$BIN_DIR" "$APPS_DIR" "$ICON_DIR" "$UNIT_DIR"
install -m 755 "$SRC/keybeam" "$BIN_DIR/keybeam"
cp "$SRC/packaging/keybeam.desktop" "$APPS_DIR/keybeam.desktop"
cp "$SRC/packaging/keybeam.svg" "$ICON_DIR/keybeam.svg"
sed "s|__BIN__|$BIN_DIR/keybeam|" "$SRC/packaging/keybeam.service" > "$UNIT_DIR/keybeam.service"
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$APPS_DIR" >/dev/null 2>&1 || true
command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -q "$PREFIX/share/icons/hicolor" >/dev/null 2>&1 || true

if [ "$NO_BIND" -eq 0 ]; then
    "$BIN_DIR/keybeam" bind || echo "warning: could not bind Alt+Space; run: keybeam bind" >&2
fi

echo ""
echo "Keybeam installed to $BIN_DIR/keybeam"
echo "Press Alt+Space to open it."
echo "Start at login (optional):"
echo "  systemctl --user link $UNIT_DIR/keybeam.service"
echo "  systemctl --user enable --now keybeam.service"
