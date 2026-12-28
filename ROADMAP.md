# Roadmap

In this order. There are no dates.

1. **Contributions and version 0.1.0**, with packages for Fedora and Debian.
2. **Media keys** and the player controls of the desktop (MPRIS, #23).
3. **Selecting several tracks**, with a menu on right click (#24), and showing
   where a file is (#25).
4. **Folders:** browse the collection as it lies on the disk (#26).
5. **Playlists** that survive a restart, a scan, and missing files (#12, #27).
6. **More audio formats** (#28), and MIDI with an optional plugin (#29).
7. **Covers and metadata** from listed sources, on request (#31). Writing them
   into the files only after asking (#32).
8. **New pictures** in the README (#33).
9. Import and export of M3U (#11), a visible queue, and playing from folders
   outside the collection.
10. **Flathub.**

Needs a decision first: choosing the output in the player (#30).

Later: albums, ReplayGain, less motion on request, then bit-perfect output with
a test that proves it.

## Not planned for now

Windows, macOS, Android, video, and an own package repository. The reasons are
in [docs/adr/0006-scope.md](docs/adr/0006-scope.md). Rellura does not rename
files, see [docs/adr/0007-metadata.md](docs/adr/0007-metadata.md).
