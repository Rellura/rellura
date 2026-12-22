#!/bin/sh
# Slint links fontconfig through pkg-config. When the runtime library is installed
# but fontconfig-devel is not, this writes a local .pkg/ that .cargo/config.toml
# points at. With fontconfig-devel installed it does nothing.
set -eu
cd "$(dirname "$0")/.."
if pkg-config --exists fontconfig; then
  exit 0
fi
library=""
for candidate in /usr/lib64/libfontconfig.so.1 /usr/lib/x86_64-linux-gnu/libfontconfig.so.1 /usr/lib/libfontconfig.so.1; do
  if [ -e "$candidate" ]; then
    library=$candidate
    break
  fi
done
if [ -z "$library" ]; then
  echo "missing: fontconfig (install fontconfig-devel)" >&2
  exit 1
fi
mkdir -p .pkg/lib/pkgconfig
ln -sfn "$library" .pkg/lib/libfontconfig.so
cat > .pkg/lib/pkgconfig/fontconfig.pc <<'PC'
prefix=/usr
libdir=${pcfiledir}/..
includedir=/usr/include

Name: fontconfig
Description: fontconfig runtime, linked without the devel package
Version: 2.15.0
Libs: -L${libdir} -lfontconfig
Cflags: -I${includedir}
PC
echo "wrote .pkg/ for $library"
