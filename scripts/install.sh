#!/bin/sh
# Installs the release build with its icon and desktop entry.
# PREFIX is ~/.local by default. DESTDIR is for packages.
set -eu
cd "$(dirname "$0")/.."
id=io.github.rellura.Rellura
root="${DESTDIR:-}${PREFIX:-$HOME/.local}"
cargo build --locked --release -p player-ui --bin rellura
install -Dm755 "${CARGO_TARGET_DIR:-target}/release/rellura" "$root/bin/rellura"
install -Dm644 "packaging/$id.desktop" "$root/share/applications/$id.desktop"
install -Dm644 "packaging/$id.svg" "$root/share/icons/hicolor/scalable/apps/$id.svg"
echo "Installed in $root. Make sure $root/bin is in your PATH."
