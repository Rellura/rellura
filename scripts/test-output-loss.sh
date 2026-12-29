#!/bin/sh
# Unplugs outputs while music plays. Every test gets its own private sound
# server, so they can run at the same time.
set -eu
cd "$(dirname "$0")/.."
cargo test --locked -p player-engine-gst --test output_loss --no-run
pids=""
for test in lost_outputs_pause_and_never_skip_a_track \
  returning_headphones_are_never_heard_on_the_speakers \
  a_stream_that_is_kept_on_the_speakers_stays_silent \
  it_pauses_when_the_server_moves_on_before_the_device_is_gone \
  the_name_of_the_output_is_announced_while_paused \
  without_the_pipewire_plugin_it_pauses_and_knows_that_it_cannot_resume; do
  sh scripts/with-private-audio.sh cargo test --offline --locked -p player-engine-gst \
    --test output_loss -- --ignored --exact --nocapture "$test" &
  pids="$pids $!"
done
failed=0
for pid in $pids; do
  wait "$pid" || failed=1
done
exit "$failed"
