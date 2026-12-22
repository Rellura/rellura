#!/bin/sh
# The GStreamer runtime can be present while the Rust bindings still fail to link.
# gstreamer1-devel and the base plugins ship the pkg-config file and the headers.
set -eu
missing=0
if ! pkg-config --exists gstreamer-1.0; then
  echo "missing: gstreamer1-devel (pkg-config name gstreamer-1.0)" >&2
  missing=1
fi
if ! pkg-config --exists gstreamer-plugins-base-1.0; then
  echo "missing: gstreamer1-plugins-base-devel (pkg-config name gstreamer-plugins-base-1.0)" >&2
  missing=1
fi
if [ "$missing" -ne 0 ]; then
  echo "Install gstreamer1-devel and gstreamer1-plugins-base-devel before linking the engine." >&2
  exit 1
fi
echo "gstreamer1-devel and gstreamer1-plugins-base-devel are present."
