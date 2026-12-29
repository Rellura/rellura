# Changelog

Follows [Keep a Changelog](https://keepachangelog.com).

## Unreleased

### Added

- A button and the key `o` add a folder from the window. Before, this needed the
  terminal.
- The window speaks English and German, following the desktop.
- Desktop entry, icon, and `scripts/install.sh`.
- `rellura` without a command opens the window.

### Changed

- The player is called Rellura, and its command `rellura`. Collection and
  settings are copied from `strawberry-rs` on first use. The old files stay.
- A `collection.db` in the current folder is no longer picked up.

### Fixed

- The name of the output follows the system while nothing plays, and goes away
  when no output is left.
