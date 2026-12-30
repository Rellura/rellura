# Where things stand

28 December 2026. Version 0.1.0 is complete in the code: contributions, adding a
folder (#10), the name of the output (#22), returning headphones (#13), packages,
and a workflow for the release. The maintainer publishes it, see
[BUILDING.md](BUILDING.md). The two-hour run (#14) on `147507c`
played 240 of 240 tracks without a dropout. It still ended with an error, because
`soak.rs` took the name of the output for a problem. That is fixed, and was checked
with runs of one minute.

Version 0.2.0 has begun, in the order of [ROADMAP.md](../ROADMAP.md). Done:

- media keys (#23)
- selecting several tracks, with a menu (#24)
- where a file is, and its details (#25)
- likely duplicates (#35)
- removing a folder (#36)
- the database in steps (#12)
- more audio formats (#28)
- MIDI (#29)
- choosing the output (#30)
- an animated picture in the README (#33); draw it again when the window changes

Play next (#38), the file manager (#37), folders (#26), and playlists (#27) build
on the selection and can start now.

Not begun: metadata from the internet (#31) needs a crate for HTTPS and an answer about
the rights to the pictures. Writing it into files (#32) needs #31.

Changes reach `main` on GitHub only through pull requests with green `check` and
`signoff`, also for the maintainer.

## Selection

- `crates/ui/src/selection.rs` knows the rows by their id, so a selection survives a
  search and a scan. The menu is `menu.slint`.
- Enter plays several selected tracks alone, and one track with the list from there.
- Tracks that a search hides stay selected. The line above the list counts them.
- In the window it was tried before the merge with details, duplicates, and
  removing a folder, not after.

## Media keys

- `crates/ui/src/media_controls.rs` offers the player on D-Bus (MPRIS). The window
  hands over what plays with every refresh, and only changes are announced.
- Not offered: raising the window, quitting, covers, shuffle, and repeat.
- Tried with `playerctl` in a headless session. The media keys of GNOME and KDE
  were not tried.

## Where a file is

- `read_details` in `crates/library/src/details.rs` reads one file when the panel
  opens, on a thread of its own. Nothing of it is stored.
- The option for the list is `list_shows_paths` in the settings. A long path loses
  its end, the panel shows all of it.
- The arrow keys move between the switches of the settings. A new switch needs a
  row number in `window.slint`.

## Likely duplicates

- `crates/ui/src/duplicates.rs` compares title, artist, and length (up to two
  seconds apart). Tracks without an artist or a length are left out.
- A search in this view shows the whole group as soon as one of its tracks matches.
- The view is a filter of the same list and always shows the paths.

## Database

`STEPS` in `crates/library/src/schema.rs` holds one step per version. An older file
goes through all it is missing in one transaction, with one backup before. The
version is still 1. Playlists (#27) add the next step.

## Audio formats

`AUDIO_EXTENSIONS` in `crates/library/src/scan.rs` lists the endings a scan looks
for. Each was played once from a small file, except Musepack, for which no encoder
was at hand. CAF is left out, because GStreamer cannot open it. `lofty` cannot read
the tags of WMA, Matroska, and True Audio, so these show the name of the file.

MIDI also shows the name of the file. It played, sought, and handed over without a
gap in a Fedora 45 container with FluidSynth and a sound font. `Problem` in
`player.rs` names the decoder that is missing, and the window turns that into a
sentence. Without a sound font the message is the same.

## Choosing the output

- `Player::choose_output` in the engine, `output_list.rs` and `outputs.slint` in the
  window. How it works is in [ADR 0002](adr/0002-engine-port.md).
- The choice is not saved. After a restart the default of the system counts.
- In a narrow window the name of the output is hidden, and only the key `a` opens the
  list.
- The maintainer tried it with Bluetooth headphones and found that play did not fall
  back to the default. That is fixed, but only tried with virtual devices so far.

## Names of the buttons

`tooltip.slint` draws the name of the button under a resting pointer, for every
`IconButton`. The first one waits for half a second, the next one almost not at all. A
button that is switched off shows none.

## Packages

- `scripts/build-rpm.sh` and `scripts/build-deb.sh` build them, see
  `docs/BUILDING.md`. `scripts/test-package.sh` tries one in a fresh container.
- The `.deb` is built on Debian 13 and also runs on Ubuntu 26.04.
- The `.deb` names `rellura@db-rag.de` as its maintainer. The spec has no such
  field, as Fedora wants it.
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
- `Library::remove_folder` takes one out again. Tracks below another folder of the
  collection stay. A scan stores its folder again, so `App::remove_folder` stops a
  running one first and starts it again for the rest.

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
- The new features make version 0.2.0, after 0.1.0. The number in the crates
  changes with the release.

## Open

See the [issues](https://github.com/Rellura/rellura/issues). Playlists need #24
first, reading M3U needs #11, and packages need #13. USB audio devices (#39) wait
until the other issues are done.
