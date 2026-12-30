# Changelog

Follows [Keep a Changelog](https://keepachangelog.com).

## Unreleased

### Added

- Several tracks can be selected, with Ctrl and Shift, by mouse and keyboard. A
  right click, the menu key, or Shift and F10 opens a menu to play them or to
  select all.
- Media keys, the lock screen, and the player controls of the desktop reach
  Rellura (MPRIS).
- The key `i` and a button show the details of a file: location, format, sample
  rate, bit depth, and size.
- An option in the settings shows where each file is, below every track.
- The key `d` and a button show likely duplicates: tracks with the same title and
  artist and nearly the same length. Rellura never deletes one.
- The settings list the folders of the collection, and each can be removed from it.
  The files stay on the disk.
- More audio formats are found: Musepack, DSF, WMA, Matroska audio, True Audio,
  Speex, MP2, and the endings `oga`, `m4b`, `aifc`, and `wave`. Most need the
  libav plugin of GStreamer. WMA, Matroska audio, and True Audio show the name of
  the file, because their tags cannot be read yet.
- MIDI files play with the FluidSynth plugin of GStreamer and a sound font. Without
  them the player says what is missing. The same goes for other missing plugins.
- A click on the name of the output, or the key `a`, opens a list to choose another
  one for Rellura only. The rest of the system keeps its output.
- A button shows its name when the pointer rests on it.

### Changed

- One click selects a track. A double click or Enter plays it.

## 0.1.0

### Added

- A button and the key `o` add a folder from the window. Before, this needed the
  terminal.
- The window speaks English and German, following the desktop.
- Packages for Fedora 45, Debian 13, and Ubuntu 26.04.
- Desktop entry, icon, and `scripts/install.sh`.
- `rellura` without a command opens the window.
- The player says when it cannot resume by itself after headphones went away,
  because the PipeWire plugin for GStreamer is missing.

### Changed

- The player is called Rellura, and its command `rellura`. Collection and
  settings are copied from `strawberry-rs` on first use. The old files stay.
- A `collection.db` in the current folder is no longer picked up.

### Fixed

- The name of the output follows the system while nothing plays, and goes away
  when no output is left.
