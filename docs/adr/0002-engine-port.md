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
count is zero and no route change was recorded. Underruns are measured on the
recorded output, not from a timer: on PipeWire `pulsesink` reports none, not even
after a stall of three seconds.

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
- The same happens after a track of less than about two seconds, because its
  follower is only named when it starts.
- `uridecodebin3` deadlocks when it is stopped while it switches sources. So a
  stop first waits for a running handover, at most 500 ms.
- After a seek the same track can report `STREAM_START` again. The group ID tells
  it apart from the follower.
- A seek that comes while the one before is still under way waits, and the latest
  one wins. A seek that meets the handover opens the track again.
- A corrupt follower lets the current track finish, but `playbin3` then posts no
  end of stream. Playback without progress for 700 ms counts as the end.
- A follower that cannot be opened drops the pipeline to `READY`. The current
  track is opened again at its position.

`crates/engine-gst/tests/playback.rs` compares captured samples across the join,
including a change from 44.1 to 96 kHz.

## Losing the output

When a device disappears, the sound server moves the stream to the next one. The
player pauses instead, so pulled headphones do not continue on the speakers.

- The device is back and is the default again: playback resumes once the sink
  reports that the stream is on it. The server moves the stream a little later than
  the default, and playing in between is heard on the speakers. After two seconds
  the stream is opened again; if that does not help, playback stays paused.
- The user presses play before that: playback uses the current default.
- The sound server itself fails: the track stays loaded and is opened again on
  the next play. No track is skipped, because none is to blame.
- No sound server at all: reported, instead of playing into a discarding sink.

The window sleeps while nothing plays, so every change of the default is an event
(`OutputChanged`). PipeWire offers `auto_null`, a sink that discards the sound,
when no device is left. It counts as no output.

All this needs the device source of `pipewire-gstreamer`. The PulseAudio source of
GStreamer (seen in 1.28.10) asks for the default only when a device comes or goes.
The server moves the default a moment later, so the source is always one change
behind, and misses a change of the default alone. The player then says that it
cannot resume by itself. Our packages require the plugin.

An output chosen in the player is lost and returns by the same rules. While it is
there, `Chosen` in `outputs.rs` presents it to `OutputWatch` as the default. While it
is gone, the default of the system counts, and the music moves back when the device
comes. Changing the output opens the track again at its place, with a short gap.

Headphones that are switched off can stay listed after the server took the music
away. So a loss ends the presence of a chosen output at once, until a source lists it
anew or the user chooses it again. Pressing play then opens the track again on the
default, and does not wait for the server to move the stream.

`pulsesink` (seen in 1.28.10) overwrites its `device` property when the server moves
the stream. So the property is set again before every start.

An analog jack is a port of a card that stays present. Pulling it is not noticed.

`scripts/test-output-loss.sh` checks this on a private sound server, once with the
default output and once with a chosen one, and
`scripts/soak.sh` runs the endurance test there. Neither touches the real one.

## Build

`scripts/check-build-deps.sh` exits non-zero until `pkg-config` sees
`gstreamer-1.0` and `gstreamer-plugins-base-1.0`.
