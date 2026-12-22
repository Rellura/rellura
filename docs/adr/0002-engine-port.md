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

## Build

`scripts/check-build-deps.sh` exits non-zero until `pkg-config` sees
`gstreamer-1.0` and `gstreamer-plugins-base-1.0`.
