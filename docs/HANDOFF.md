# Where things stand

28 December 2026. Version 0.1.0 is complete in the code: contributions, adding a
folder (#10), the name of the output (#22), returning headphones (#13), packages,
and a workflow for the release. The maintainer publishes it, see
[BUILDING.md](BUILDING.md). Before that, the two-hour run has to pass (#14).

Version 0.2.0 has begun, in the order of [ROADMAP.md](../ROADMAP.md). Done: media
keys (#23). Next: selecting several tracks (#24).

Changes reach `main` on GitHub only through pull requests with green `check` and
`signoff`, also for the maintainer.

## Media keys

- `crates/ui/src/media_controls.rs` offers the player on D-Bus (MPRIS). The window
  hands over what plays with every refresh, and only changes are announced.
- Not offered: raising the window, quitting, covers, shuffle, and repeat.
- Tried with `playerctl` in a headless session. The media keys of GNOME and KDE
  were not tried.

## Packages

- `scripts/build-rpm.sh` and `scripts/build-deb.sh` build them, see
  `docs/BUILDING.md`. `scripts/test-package.sh` tries one in a fresh container.
- The `.deb` is built on Debian 13 and also runs on Ubuntu 26.04.
- Libraries that the window loads while it runs are listed by hand in both
  packages. A new version of Slint can need another one.
- COPR was not tried, because it needs an account.

## Adding a folder

- `crates/ui/src/folder_dialog.rs` asks the portal of the desktop
  (`org.freedesktop.portal.FileChooser`) over `zbus`, on a thread of its own.
- The folder is stored at once, by `Library::add_folder`. `ScanQueue` in `gui.rs`
  starts another scan when a folder came in during one.
- The dialog gets no parent window, so the desktop does not tie the two together.
- The tests use an invented portal. The maintainer tried the window on GNOME, and
  the GTK dialog was tried in a headless session. KDE was not tried.
- A folder cannot be removed yet, see #36.

## Decided

- Name: Rellura. Only a dark design. Titles are tidied on screen only.
- Publisher: DB-RAG UG (haftungsbeschränkt).
- Home: the GitHub organisation <https://github.com/Rellura>. The company has its
  own, `db-rag`.
- Application id: `io.github.rellura.Rellura`. The account part stays lower case,
  as in a domain. The id is in `packaging/`, `scripts/install.sh`, and `gui.rs`.
- The maintainer found no entry for the name in TMview and DPMAregister, and has
  read the README.
- Complaints about conduct go to `conduct@db-rag.de`.
- Metadata may come from the internet, from listed sources only, and goes into
  the files only after asking. Files are never renamed. See
  [ADR 0007](adr/0007-metadata.md).
- Video stays out. "Collections" are playlists.
- A click will select a track, a double click or Enter will play it (#24).
- The player may choose its output, for itself only (#30). The system default
  stays the preset.
- The new features make version 0.2.0, after 0.1.0. The number in the crates
  changes with the release.

## Open

See the [issues](https://github.com/Rellura/rellura/issues). Playlists need #12
first, reading M3U needs #11, and packages need #13. USB audio devices (#39) wait
until the other issues are done.
`deny.toml` holds an exception for a security advisory that has to go again, see
#19.
