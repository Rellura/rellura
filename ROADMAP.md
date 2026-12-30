# Roadmap

In this order. There are no dates.

## Version 0.1.0

Contributions, adding a folder from the window (#10, done), and packages for
Fedora and Debian.

## Version 0.2.0

1. **Media keys** and the player controls of the desktop (MPRIS, #23, done).
2. **Selecting several tracks**, with a menu on right click (#24, done). Then
   in that menu: play next (#38), and show in the file manager (#37).
3. **Where a file is** (#25, done), and likely duplicates (#35, done).
4. **Folders:** browse the collection as it lies on the disk (#26), and remove a
   folder from the collection (#36, done).
5. **Playlists** that survive a restart, a scan, and missing files (#12, done, and #27).
6. **More audio formats** (#28, done), and MIDI with an optional plugin (#29,
   done).
7. **Choosing the output** in the player (#30, done).
8. **Covers and metadata** from listed sources, on request (#31). Writing them
   into the files only after asking (#32).
9. **New pictures** in the README (#33, done).

## After that

1. Import and export of M3U (#11), a visible queue, and playing from folders
   outside the collection.
2. **Flathub.**

Waiting: how USB audio devices are recognised (#39).

Later: albums, ReplayGain, less motion on request, then bit-perfect output with
a test that proves it.

## Not planned for now

Windows, macOS, Android, video, and an own package repository. The reasons are
in [docs/adr/0006-scope.md](docs/adr/0006-scope.md). Rellura does not rename
files, see [docs/adr/0007-metadata.md](docs/adr/0007-metadata.md).
