# strawberry-rs

Desktop player beside Strawberry. GPL-3.0-or-later. Decode stays in GStreamer.
This tree holds the playback contracts the window is not allowed to outrun.

## Build requirements

The GStreamer runtime is not enough to link the engine.

- `gstreamer1-devel`
- `gstreamer1-plugins-base-devel`

Check them with `scripts/check-build-deps.sh`. The contracts in `player-core`
and `player-playlist` build without those packages. The engine and the window
do not. Slint needs fontconfig; without `fontconfig-devel`, run
`scripts/setup-fontconfig-shim.sh` once.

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

Playback runs in process on `playbin3` and the system sink (`Adaptive`). The
next track is handed over before the current one ends, so tracks join without a
gap. A file that cannot be played is named and skipped.

`gui` opens the Slint window and updates every scanned folder in the background.
The collection is `$XDG_DATA_HOME/strawberry-rs/collection.db`, by default below
`~/.local/share`. On first use a `collection.db` in the current directory is
copied there and left as it is. An upgrade writes a backup next to the file first.

The window is always dark, see `docs/adr/0005-dark-only.md`. Covers come from the
tags or from `cover`, `folder`, `front`, or `album` (`.jpg`, `.png`) next to the
file. Titles like `01|Artist - Title` are split for the screen only.

With a light sensor (`iio-sensor-proxy`), text and surfaces get clearer in a
bright room and softer in a dark one. `,` opens the settings to turn this off.
The choice is kept in `$XDG_CONFIG_HOME/strawberry-rs/settings.json`, by default
below `~/.config`.

Playback pauses when the music leaves USB or Bluetooth headphones, also when you
switch the output in the system settings. Space continues on the new output. If
an output misbehaves, `GST_DEBUG=player-outputs:5` shows every device change.

The list only builds the visible rows. Enter plays the selected track
and queues the rows below it. Searching afterwards does not change the queue.
Space pauses, `n` and `p` change the track, left and right seek ten seconds,
`/` focuses search, `?` shows all keys.

## Check

```sh
sh scripts/check.sh
sh scripts/test-output-loss.sh   # unplugs outputs on a private sound server
sh scripts/soak.sh 120 30        # two hours of 30-second tracks, silent
```
