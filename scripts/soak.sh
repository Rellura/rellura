#!/bin/sh
# Endurance run: scripts/soak.sh [minutes] [seconds per track]
# Plays on a private sound server, so nothing is audible and nothing real changes.
set -eu
cd "$(dirname "$0")/.."
cargo build --locked --release -p player-engine-gst --example soak
exec sh scripts/with-private-audio.sh target/release/examples/soak "${1:-120}" "${2:-30}"
