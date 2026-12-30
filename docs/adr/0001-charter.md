# ADR 0001 — Charter

Rellura, called `strawberry-rs` at first, is a GPL-3.0-or-later desktop player.
It is not a port of `Song`, the streaming clients, or a video player.

## Goals

- Playback. Local files start promptly, play gaplessly, and a long run ends
  without an underrun or a process abort.
- Output. The default profile is `Adaptive`: the system mixer, on the
  output of the system. The player can choose another output, for itself only,
  and never changes the default of the system. The choice lasts until the player is
  closed, so it always starts on the output of the system.
  Advanced profiles name which stage may touch the samples.
- Response. Filtering the library does not run on the audio path.
- Appearance. Cover, type, and transport carry the window. Little chrome.
  Dark only, see ADR 0005. Motion is only on a track change, and it
  honors reduced motion.

## Frozen until those goals hold in daily use

Replaced by ADR 0006.

Video, Spotify, Tidal, Qobuz, Subsonic, Jellyfin, Plex, MTP, iPod, Discord,
lyrics, scrobbling, transcoding, CD, and radio.

## Gate

The window follows `ui_gate_open`: the everyday route scenarios. A two-hour
gapless soak on one sink does not open the gate by itself.

## License

Ported behavior keeps the Strawberry copyright notices. `cargo deny` checks the
Cargo graph. The GStreamer plugin that decoded a file is recorded separately,
because host plugins are outside that graph.
