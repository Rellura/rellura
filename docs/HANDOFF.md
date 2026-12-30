# Where things stand

30 December 2026. **0.1.0 is released** (29 December). Version 0.2.0 is well under
way, in the order of [ROADMAP.md](../ROADMAP.md). `main` is at `9e32b4e`.

Done on `main`, not yet released: media keys (#23), selecting several tracks (#24),
file details (#25), duplicates (#35), removing a folder (#36), the database in steps
(#12), more formats (#28), MIDI (#29), choosing the output (#30), names on the
buttons, and the animated picture in the README (#33).

## Waiting on local branches, not pushed

Each starts at `main` and merges on its own.

| Branch | What |
|---|---|
| `fix-list-scroll` | The list no longer jumps to the top when a track further down is chosen |
| `fix-output-loss` | A sound test no longer assumes that a move of the stream happened |
| `audio-paths` | The audio tests run only for changes that can affect them |
| `docs-handoff` | This file |

## Known problems

- **A returned output can keep the old name.** In
  `playing_on_works_again_after_the_device_was_back` (default of the system, not a
  chosen output) the music moves back to USB, but GStreamer's list of devices keeps
  naming the speakers as the default and sends nothing more. The window then shows
  the wrong name. It failed 10 of 25 times on four cores with ten tests at once,
  and fails in CI. Not fixed. To see every look at the devices:
  `GST_DEBUG=player-outputs:5`. This also affects whether the Audio check can
  become required.
- The run of the whole gate and of CI does not include these sound tests. They are
  `scripts/test-output-loss.sh` and the Audio workflow.

## Still to build for 0.2.0

| Issue | What | Needs |
|---|---|---|
| #38 | Play the selected tracks next | nothing |
| #37 | Show a file in the file manager | nothing |
| #26 | Browse the collection by folder | nothing |
| #27 | Playlists | #26 for adding folders; adds the next database step |
| #31 | Covers and metadata from listed sources | a crate for HTTPS |
| #32 | Write fetched metadata into files, after asking | #31 |

For #31 the maintainer agreed on 29 December to adding `ureq` and to loading and
storing pictures from the Cover Art Archive. Nothing of it was tried yet. See
[ADR 0007](adr/0007-metadata.md).

The pictures in the README have to be drawn again when the window changes. The
covers for them are only in `target/look-music`, which `cargo clean` deletes.

Before the release: move `changelog.d/` into `CHANGELOG.md`, and raise the version
in the crates. See [BUILDING.md](BUILDING.md).

## Issues to tidy

- Look done, close after a check: #14 (two hours on 28 December, 240 tracks, no
  dropout; the script's wrong exit code is fixed), #19 (the exception is gone from
  `deny.toml` and `cargo deny` passes), #28 (Musepack was tried).
- #23 stays open until the media keys were tried on KDE.
- Also open: #11, #15, #16, #39, #41.

Ideas without an issue yet: say that there is no output instead of playing into
"Dummy Output"; show the cover in the player controls of the desktop; read the tags
of WMA, Matroska, and True Audio (needs `gstreamer-pbutils`).

## Not tried

- Media keys and controls on KDE; buttons on headphones.
- Selecting tracks together with the other views: the selection survives `d` and
  back, the two steps of Esc in duplicates, `i` on a selected track, and all kinds
  of clicks with the path shown.
- A click with the mouse after `fix-list-scroll`; only the test covers it.
- Removing a folder during a long scan, in the window.
- The packages on real devices in a virtual machine. WMA on Debian or Ubuntu.
- An M4A file in the details (the format reads "MP4").

## Choices the maintainer has not confirmed

- Stop keeps the track, play starts it from the beginning. No cover in the desktop
  controls.
- Enter on several selected tracks plays only those.
- Details are read when the panel opens and are not stored.
- Duplicates: at most two seconds apart, tracks without artist or length left out,
  "feat." and "(Remastered)" count as other titles.
- The folder list shows three rows; Enter confirms removing; a removed folder's
  track keeps playing.
- WMA, Matroska, and True Audio show the file name; CAF, `mp4`, and `webm` are left
  out; no embedded cover in `oga`.
- The packages do not recommend the MIDI plugin or a sound font.
- The chosen output is not saved; switching leaves a short gap; a chosen device that
  returns takes the music back.

## Selection

- `crates/ui/src/selection.rs` knows the rows by their id, so a selection survives a
  search and a scan. The menu is `menu.slint`.
- Enter plays several selected tracks alone, and one track with the list from there.
- Tracks that a search hides stay selected. The line above the list counts them.
- Not yet tried in the window together with details, duplicates, and removing a
  folder, see "Not tried".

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
- A lost output counts as gone at once, so play goes to the default. The maintainer
  tried this with Bluetooth headphones.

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

## How changes get in

`main` changes only through pull requests with green `check` and `signoff`, also for
the maintainer. Branch from `origin/main`, see [AGENTS.md](../AGENTS.md). Auto-merge
works with `gh pr merge --auto --squash`, without `--author-email`.

On this computer, `main` is an old local collection of the branches from before they
were merged. Compared with `origin/main`, nothing of it is missing there.
