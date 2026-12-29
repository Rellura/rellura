#!/bin/sh
# Installs a package in a fresh Fedora, Debian, or Ubuntu container, plays a track,
# opens the window, and removes the package: test-package.sh <.rpm or .deb>
# Only for containers. It installs and removes packages of the system as root.
set -eu
cd "$(dirname "$0")/.."
package=$1
if [ ! -e /run/.containerenv ] && [ ! -e /.dockerenv ]; then
  echo "refusing to change a system that is not a container" >&2
  exit 1
fi

if [ "${PACKAGE_TEST:-}" = sound ]; then
  # Runs on the private sound server. The output is recorded while it plays.
  song=$HOME/song.flac
  gst-launch-1.0 -q audiotestsrc num-buffers=100 samplesperbuffer=1000 \
    ! audio/x-raw,rate=48000,channels=2 ! flacenc ! filesink location="$song"
  # The short latency keeps the end of the sound from staying in a buffer.
  parec --device=usb.monitor --raw --format=s16le --latency-msec=20 > "$HOME/heard.raw" &
  recorder=$!
  sleep 0.5
  rellura play "$song"
  kill "$recorder"
  loud=$(tr -d '\0' < "$HOME/heard.raw" | wc -c)
  echo "heard $loud bytes that are not silent"
  [ "$loud" -gt 100000 ]

  weston --backend=headless --socket=package-test > "$HOME/weston.log" 2>&1 &
  until [ -S "$XDG_RUNTIME_DIR/package-test" ]; do sleep 0.05; done
  # `timeout` ends a window that stays open with 124.
  code=0
  WAYLAND_DISPLAY=package-test timeout 5 rellura > "$HOME/window.log" 2>&1 || code=$?
  cat "$HOME/window.log"
  kill %2 2> /dev/null || kill "$!"
  [ "$code" -eq 124 ] || { echo "the window closed with $code" >&2; exit 1; }
  echo "the window stays open"
  exit 0
fi

# The package comes first and alone, so a missing dependency shows.
case "$package" in
  *.rpm)
    dnf -y -q install --setopt=install_weak_deps=False "$package"
    ldd /usr/bin/rellura | grep "not found" && exit 1
    rellura --version
    dnf -y -q install --setopt=install_weak_deps=False dbus-daemon gstreamer1 \
      pipewire pipewire-pulseaudio pulseaudio-utils weston wireplumber
    ;;
  *.deb)
    export DEBIAN_FRONTEND=noninteractive
    apt-get -qq update
    apt-get -qq -y install --no-install-recommends "$(realpath "$package")"
    ldd /usr/bin/rellura | grep "not found" && exit 1
    rellura --version
    apt-get -qq -y install --no-install-recommends dbus dbus-bin gstreamer1.0-tools \
      pipewire pipewire-pulse pulseaudio-utils weston wireplumber
    ;;
  *)
    echo "usage: test-package.sh <.rpm or .deb>" >&2
    exit 2
    ;;
esac
PACKAGE_TEST=sound sh scripts/with-private-audio.sh sh scripts/test-package.sh "$package"
case "$package" in
  *.rpm) dnf -y -q remove rellura ;;
  *.deb) apt-get -qq -y remove --purge rellura ;;
esac
left=$(find /usr -iname '*rellura*')
[ -z "$left" ] || { echo "left behind: $left" >&2; exit 1; }
echo "installed, heard, opened, and removed: $package"
