#!/bin/sh
# Assemble dist/keybeam-<version>-linux-x86_64.tar.gz (+ .sha256).
set -eu

cd "$(dirname "$0")/.."
VERSION=$(sed -n 's/^version = "\([^"]*\)".*/\1/p' Cargo.toml | head -1)
NAME="keybeam-$VERSION-linux-x86_64"
OUT="dist/$NAME"

echo "Building release binary (version $VERSION) ..."
cargo build --release

rm -rf "$OUT"
mkdir -p "$OUT/packaging"
cp target/release/keybeam "$OUT/"
cp packaging/install.sh packaging/keybeam.desktop packaging/keybeam.svg packaging/keybeam.service "$OUT/packaging/"
cp packaging/install.sh "$OUT/install.sh"
cp README.md LICENSE "$OUT/"
chmod +x "$OUT/keybeam" "$OUT/install.sh"
if command -v strip >/dev/null 2>&1; then
    strip "$OUT/keybeam" || true
fi

tar -czf "dist/$NAME.tar.gz" -C dist "$NAME"
(cd dist && sha256sum "$NAME.tar.gz" > "$NAME.tar.gz.sha256")
echo "Wrote dist/$NAME.tar.gz"
sha256sum "dist/$NAME.tar.gz"
du -h "dist/$NAME.tar.gz"
