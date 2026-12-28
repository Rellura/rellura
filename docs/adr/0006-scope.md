# ADR 0006 — Scope of the public project

Rellura is a player for local music on Linux. This replaces the list of frozen
features in ADR 0001.

## In

Local files, playlists, folders, the media controls of the desktop, and honest
output. The order is in `ROADMAP.md`.

## Parked

- **Windows and macOS.** Noticing lost headphones is built on PipeWire and
  PulseAudio. It would have to be written again and tested on real devices.
- **Android.** Another interface, another way to reach files, and a background
  service. That is a second project.
- **An own package repository.** Its signing key would have to be guarded for
  years. Packages at each release and the usual channels are enough.

## Not now

Streaming services, Subsonic, Jellyfin, Plex, lyrics, scrobbling, tag editing,
transcoding, CD, radio, video, MTP, and iPod.

One of these moves in with a new decision, not with a pull request alone.
[ADR 0007](0007-metadata.md) does this for one part of tag editing.

## Why

One person maintains this. A small player that can be trusted is worth more than
a large one that cannot.
