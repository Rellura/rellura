#!/bin/sh
# Unplugs outputs while music plays, on a private sound server.
set -eu
cd "$(dirname "$0")/.."
cargo test --locked -p player-engine-gst --test output_loss --no-run
exec sh scripts/with-private-audio.sh \
  cargo test --offline --locked -p player-engine-gst --test output_loss -- --ignored
