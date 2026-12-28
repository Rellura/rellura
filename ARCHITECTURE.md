# Architecture

Five crates. An arrow means "uses".

```text
ui ──► engine-gst ──► core
 ├───► library
 ├───► playlist
 └───► core
```

| Crate | Does | Does not |
|---|---|---|
| `crates/core` | Playback states, output profiles, and their rules | Touch files, SQLite, GStreamer, or a window |
| `crates/engine-gst` | Owns the GStreamer pipeline on one thread | Know what a window or a collection is |
| `crates/library` | Scans folders, reads tags, keeps the SQLite collection | Play anything |
| `crates/playlist` | The order of play, and reading M3U | Know what a track in the collection is |
| `crates/ui` | The window, the command line, and connecting the rest | Call GStreamer |

## How a track plays

1. The window copies the visible list into a queue. Searching afterwards does
   not change what plays next.
2. `Controller` asks the engine to play a track and names the one after it.
3. The engine answers with events. Each names the request it belongs to, so a
   late one from an earlier track is ignored.
4. The position is a snapshot that the window reads while music plays.

## Threads

- The window has the main thread and never waits for audio or a disk scan.
- The engine has one thread. GStreamer callbacks only leave notes for it.
- A scan, the covers, the light sensor, the folder dialog, and the media controls
  have one each.

## Data

The collection is one SQLite file with a version number. An upgrade writes a
backup next to it first. A track is identified by its provider and the
provider's id, which is the path for local files.

## Decisions

The reasons are in [docs/adr](docs/adr). Read
[0002](docs/adr/0002-engine-port.md) before you change the engine: it lists the
GStreamer traps that were found the hard way.
