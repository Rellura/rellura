# Where things stand

28 December 2026. Steps 1 (ready for the public) and 2 (GitHub and CI) of the
plan are done. The repository is public at <https://github.com/Rellura/rellura>.
Step 3 is running: contributions and version 0.1.0, see
[ROADMAP.md](../ROADMAP.md). It takes six pull requests:

1. Code of conduct and issue forms: done.
2. Add a folder from the window (#10): done.
3. Keep the name of the output up to date while nothing plays (#22): done.
4. Notice returning headphones without the PipeWire plugin (#13): done. The
   cause is in ADR 0002, the player names the missing plugin, and the packages
   require it.
5. Packages for Fedora and Debian: done.
6. A release from a tag: the workflow is ready and was never run.

Before the release, the two-hour run has to pass (#14). The steps are in
[BUILDING.md](BUILDING.md). Version 0.2.0 starts only after the release.

Changes reach `main` only through pull requests with green `check` and `signoff`,
also for the maintainer. This was tried: #7 (a mistake), #8 (no sign-off), and a
direct push were all refused. The first nightly run on other systems was
green.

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
