# ADR 0002 — Engine port and gapless transitions

The control port is Rust. Decode and the device stay in GStreamer. Linking that
backend needs `gstreamer1-devel` and `gstreamer1-plugins-base-devel`. The runtime
package `gstreamer1` does not ship the headers.

## States

`Empty` means `stop` ran. `Idle` means a track is loaded and nobody called `stop`.
`Playing` and `Paused` are the running states.

## End of a track

- No preloaded track: the state becomes `Idle`. It does not become `Empty`.
- A preloaded track: that track becomes current and the state stays `Playing`.
  The machine does not pass through `Empty`. That handoff is the gapless transition.

## Route change

A new sink opens a new pipeline. The gap is allowed. `Transport::route_changed`
reports `counts_as_gapless: false`. A gapless soak passes only when the underrun
count is zero and no route change was recorded. Underruns come from the sink's
underrun signal, not from a timer.

The 150 ms budget until the first sample applies to the short buffer class.
The Bluetooth buffer class has its own measurement and does not inherit that target.

## In-process pipeline

One thread owns a `playbin3`. Requests come in through a bounded channel. Events
go out through an unbounded one and are never dropped; position is a snapshot
that is overwritten. Every event names the play request it belongs to, so a late
event from a replaced track is ignored.

- The follower is handed over on `about-to-finish`. The track counts as changed
  on `STREAM_START`, not before.
- A follower changed after the handover starts with a gap.
- A corrupt follower lets the current track finish, but `playbin3` then posts no
  end of stream. Playback without progress for 700 ms counts as the end.
- A follower that cannot be opened drops the pipeline to `READY`. The current
  track is opened again at its position.

`crates/engine-gst/tests/playback.rs` compares captured samples across the join,
including a change from 44.1 to 96 kHz.

Not covered yet: sink loss and return, the underrun count, and the two-hour soak
on real output. `Transport` and `GaplessRecord` hold those rules, but no pipeline
signal feeds them.

## Build

`scripts/check-build-deps.sh` exits non-zero until `pkg-config` sees
`gstreamer-1.0` and `gstreamer-plugins-base-1.0`.
