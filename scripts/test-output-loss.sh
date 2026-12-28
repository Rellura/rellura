#!/bin/sh
# Unplugs outputs while music plays. Every test gets its own private sound
# server, so they can run at the same time. All run twice: on the default output
# of the system, and on an output chosen in the player.
set -eu
cd "$(dirname "$0")/.."
cargo test --locked -p player-engine-gst --test output_loss --no-run
tests=$(cargo test --locked -p player-engine-gst --test output_loss -- --ignored --list |
  sed -n 's/: test$//p')
[ -n "$tests" ] || { echo "no tests found" >&2; exit 1; }
failed=0
for chosen in "" 1; do
  if [ -n "$chosen" ]; then export CHOSEN_OUTPUT="$chosen"; fi
  pids=""
  for test in $tests; do
    sh scripts/with-private-audio.sh cargo test --offline --locked -p player-engine-gst \
      --test output_loss -- --ignored --exact --nocapture "$test" &
    pids="$pids $!"
  done
  for pid in $pids; do
    wait "$pid" || failed=1
  done
done
exit "$failed"
