#!/bin/sh
# Runs a command against a private PipeWire with two virtual outputs, "usb"
# (the default) and "speakers". Runtime folder, home and D-Bus session are
# temporary and hardware monitoring is off, so the real audio setup is neither
# seen nor changed.
set -eu
if [ "${PRIVATE_AUDIO:-}" != inner ]; then
  dir=$(mktemp -d)
  trap 'rm -rf "$dir"' EXIT
  mkdir -p "$dir/config/wireplumber/wireplumber.conf.d"
  cat > "$dir/config/wireplumber/wireplumber.conf.d/no-hardware.conf" <<'CONF'
wireplumber.profiles = {
  main = {
    hardware.audio = disabled
    hardware.bluetooth = disabled
    hardware.video-capture = disabled
  }
}
CONF
  # Cargo and rustup normally live in the real home.
  env CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}" RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}" \
    HOME="$dir" XDG_CONFIG_HOME="$dir/config" XDG_STATE_HOME="$dir/state" \
    XDG_RUNTIME_DIR="$dir" PIPEWIRE_RUNTIME_DIR="$dir" \
    PULSE_SERVER="unix:$dir/pulse/native" PRIVATE_AUDIO=inner \
    dbus-run-session -- sh "$0" "$@"
  exit
fi
pids=""
trap 'kill $pids 2>/dev/null || true; wait 2>/dev/null || true' EXIT
pipewire > "$HOME/pipewire.log" 2>&1 & pids="$pids $!"
until [ -S "$XDG_RUNTIME_DIR/pipewire-0" ]; do sleep 0.05; done
wireplumber > "$HOME/wireplumber.log" 2>&1 & pids="$pids $!"
pipewire-pulse > "$HOME/pulse.log" 2>&1 & pids="$pids $!"
echo "$!" > "$XDG_RUNTIME_DIR/pulse.pid"
tries=0
until pactl info > /dev/null 2>&1; do
  tries=$((tries + 1))
  if [ "$tries" -gt 100 ]; then
    cat "$HOME"/*.log >&2
    exit 1
  fi
  sleep 0.05
done
pactl load-module module-null-sink sink_name=speakers sink_properties=device.description=Speakers > /dev/null
pactl load-module module-null-sink sink_name=usb 'sink_properties=device.description=USB device.bus=usb' > /dev/null
tries=0
until pactl set-default-sink usb && [ "$(pactl get-default-sink)" = usb ]; do
  tries=$((tries + 1))
  [ "$tries" -lt 100 ] || { echo "no default sink" >&2; exit 1; }
  sleep 0.05
done
"$@"
