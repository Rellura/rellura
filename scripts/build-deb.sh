#!/bin/sh
# Builds the .deb on Debian 13: build-deb.sh [tag]
# The result is in target/package. Rust comes from rustup, because the one in
# Debian is too old.
set -eu
cd "$(dirname "$0")/.."
version=$(sh scripts/package-version.sh "${1:-}")
out=$PWD/target/package
work=$(mktemp -d "${TMPDIR:-/tmp}/rellura-deb.XXXXXX")
trap 'rm -rf "$work"' EXIT
root=$work/root
doc=$root/usr/share/doc/rellura
mkdir -p "$out" "$doc" "$root/DEBIAN" "$work/debian"
DESTDIR=$root PREFIX=/usr sh scripts/install.sh
strip "$root/usr/bin/rellura"
{
  echo "Rellura, https://github.com/Rellura/rellura"
  echo "License: GPL-3.0-or-later. Slint, which is built in, is used under version 3"
  echo "only. The text of version 3 is in /usr/share/common-licenses/GPL-3."
  echo
  python3 scripts/third-party-licenses.py
} > "$doc/copyright"
gzip -9n < CHANGELOG.md > "$doc/changelog.gz"
# dpkg-shlibdeps wants a source package around the program.
printf 'Source: rellura\n\nPackage: rellura\nArchitecture: amd64\n' > "$work/debian/control"
libraries=$(cd "$work" && dpkg-shlibdeps -O root/usr/bin/rellura | sed -n 's/^shlibs:Depends=//p')
# Below the libraries: playbin3, the usual formats, the sound output, and the
# source that notices returning headphones. Then what is loaded at run time.
cat > "$root/DEBIAN/control" <<CONTROL
Package: rellura
Version: $version
Architecture: amd64
Maintainer: Rellura <https://github.com/Rellura/rellura/issues>
Section: sound
Priority: optional
Homepage: https://github.com/Rellura/rellura
Installed-Size: $(du -sk "$root/usr" | cut -f1)
Depends: $libraries, hicolor-icon-theme,
 gstreamer1.0-plugins-base, gstreamer1.0-plugins-good, gstreamer1.0-pulseaudio,
 gstreamer1.0-pipewire,
 libegl1, libgl1, libwayland-client0, libwayland-cursor0, libwayland-egl1, libx11-6,
 libx11-xcb1, libxcursor1, libxi6, libxkbcommon0, libxkbcommon-x11-0
Recommends: gstreamer1.0-libav, gstreamer1.0-plugins-bad, pipewire-pulse,
 xdg-desktop-portal
Description: quiet, dark music player for local files
 Rellura plays the music files on your disk without gaps. It pauses when
 headphones go away and resumes when they return. It searches a large collection
 as you type, works with the keyboard alone, and never writes to your music files.
CONTROL
dpkg-deb --root-owner-group --build "$root" "$out/rellura_${version}_amd64.deb"
