# ADR 0001 — Charter

`strawberry-rs` is a GPL-3.0-or-later desktop player beside the C++ tree. It is
not a port of `Song`, the streaming clients, or a video player.

## Goals

- Playback. Local files start promptly, play gaplessly, and a long run ends
  without an underrun or a process abort.
- Output. The default profile is `Adaptive`: the system mixer, with no device
  chooser. Advanced profiles name which stage may touch the samples.
- Response. Filtering the library does not run on the audio path.
- Appearance. Cover, type, and transport carry the window. Little chrome.
  Dark and light are both specified. Motion is only on a track change, and it
  honors reduced motion.

## Frozen until those goals hold in daily use

Video, Spotify, Tidal, Qobuz, Subsonic, Jellyfin, Plex, MTP, iPod, Discord,
lyrics, scrobbling, transcoding, CD, and radio.

## Gate

The window follows `ui_gate_open`: the everyday route scenarios. A two-hour
gapless soak on one sink does not open the gate by itself.

## License

Ported behavior keeps the Strawberry copyright notices. `cargo deny` checks the
Cargo graph. The GStreamer plugin that decoded a file is recorded separately,
because host plugins are outside that graph.
