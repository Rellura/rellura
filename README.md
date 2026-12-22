# strawberry-rs

Desktop player beside Strawberry. GPL-3.0-or-later. Decode stays in GStreamer.
This tree holds the playback contracts the window is not allowed to outrun.

## Build requirements

The GStreamer runtime is not enough to link the engine.

- `gstreamer1-devel`
- `gstreamer1-plugins-base-devel`

Check them with `scripts/check-build-deps.sh`. The contracts in `player-core`
and `player-playlist` build without those packages. Linking a GStreamer backend
does not.

## What is gated

`player-core::ui_gate_open` opens after the everyday route scenarios. A two-hour
soak on one sink does not open it.

`NativeExclusive` holds when the sink caps equal the source caps and the graph
has no resampler, volume, equalizer, or ReplayGain element.

A route that forces `NativeExclusive` down to `Adaptive` puts the word `System`
on the Now Playing line.

`cargo deny` covers the Cargo graph. The engine records the host GStreamer
plugin that decoded the file. That plugin is outside Cargo.

`player-playlist` loads a queue from `#EXTINF`, relative paths, and comments.
Nested playlists and character-set detection stay a later compatibility target.

## Decisions

- `docs/adr/0002-engine-port.md`
- `docs/adr/0003-output-profiles.md`
- `docs/adr/0004-toolkit.md`

## Run

```sh
player play track.flac
player play track.flac next.flac
player scan ~/Music
player search ~/Music Artist
player gui
```

`play` uses `gst-launch-1.0` and the system sink (`Adaptive`). Two files use
one `concat` pipeline so the handoff stays inside GStreamer.

`gui` opens the Slint window on `collection.db` in the current directory.
The list only builds the visible rows. Enter plays the selected track,
space pauses, `/` focuses search.

## Check

```sh
cargo test
cargo clippy --all-targets -- -D warnings
scripts/check-build-deps.sh
```
