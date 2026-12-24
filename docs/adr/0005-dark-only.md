# ADR 0005 — Dark only

The window has one theme, and it is dark. It does not follow the desktop.

- Two themes double every visual check. The light one had unreadable buttons,
  because the standard widgets followed the desktop and our colours did not.
- Covers are the most colourful thing on screen, and they stand out on dark.

Dark is not easier to read for everyone or in every light. So all text keeps a
contrast of at least 4.5:1 on every surface, including the light a cover throws
on the window. A test in `crates/ui/src/art.rs` reads the values from
`crates/ui/ui/theme.slint` and fails below that.

The contrast can follow the light in the room (`crates/ui/src/room.rs`). The
designed look is the default. It is used in ordinary light, without a sensor,
after a sensor error, and when the option is off. The test covers every level.
The sensor rests while the window is hidden, and the screen brightness is never
changed.

Every colour is in that one file, so a light theme stays possible. A user who
cannot read the dark one would be the reason to add it.
