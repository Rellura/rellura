# Building and checking

## Packages

Rust 1.96 or newer, a C compiler, and the development files of GStreamer and
fontconfig.

| | Fedora |
|---|---|
| Build | `cargo gcc gstreamer1-devel gstreamer1-plugins-base-devel fontconfig-devel` |
| Play | `gstreamer1-plugins-good pipewire-gstreamer` |

`pipewire-gstreamer` is how Rellura notices that headphones are back. Without it,
music still pauses when they go away, but does not resume by itself, and the name
of the output can be out of date. The player says so when it matters. The package
is called `gstreamer1.0-pipewire` on Debian and Ubuntu, and `gst-plugin-pipewire`
on Arch.

Adding a folder in the window needs `xdg-desktop-portal` with a file chooser,
which GNOME and KDE bring along. Without it, the window names the command for the
terminal.

Other distributions have the same libraries under other names. For Debian 13,
Ubuntu 26.04, and Arch they are listed in `.github/workflows/nightly.yml`. There
the build and the tests are checked, not yet the sound on real devices.
`sh scripts/check-build-deps.sh` says whether GStreamer is found.

Which formats play depends on the GStreamer plugins on your system. A file that
cannot be played is named and skipped.

MIDI needs the FluidSynth plugin and a sound font. On Fedora these are
`gstreamer1-plugins-bad-free-fluidsynth` and `fluid-soundfont-gm`. Both are optional.
Two tests for it are ignored by default, one for a system with them and one without:

```sh
cargo test -p player-engine-gst --test playback midi_is_heard -- --ignored
cargo test -p player-engine-gst --test playback midi_without -- --ignored
```

Without the fontconfig development files, `sh scripts/setup-fontconfig-shim.sh`
writes a small replacement to `.pkg/`.

## Build

```sh
cargo run -p player-ui            # build and open the window
sh scripts/install.sh             # release build into ~/.local
PREFIX=/usr DESTDIR=/tmp/package sh scripts/install.sh   # for packagers
```

## Build packages

```sh
sh scripts/build-rpm.sh           # on Fedora 45, needs rpm-build and zstd
sh scripts/build-deb.sh           # on Debian 13, needs dpkg-dev and rustup
sh scripts/test-package.sh FILE   # in a fresh container only
```

The packages are written to `target/package`. A tag as an argument, such as
`v0.1.0-rc.1`, gives a version that sorts before 0.1.0. Only committed files are
packed. The source RPM holds all crates, so COPR builds it without a network.

Both use `scripts/install.sh`. They carry the licenses of all built-in libraries,
collected by `scripts/third-party-licenses.py`.

`test-package.sh` installs the package with what it requires and nothing else. It
plays a track on a private sound server, listens to the output, opens the window,
and removes the package again:

```sh
podman run --rm --security-opt label=disable -v "$PWD:/w:ro" debian:13 sh /w/scripts/test-package.sh \
  /w/target/package/rellura_0.1.0_amd64.deb
```

## Release

1. The version in every `Cargo.toml` and a section `## <version>` in
   `CHANGELOG.md` have to match the tag. Move the entries of `changelog.d` into
   that section first.
2. The maintainer pushes a tag, first `v0.1.0-rc.1`, later `v0.1.0`.
3. `release.yml` builds the packages, tries them on Fedora, Debian, and Ubuntu,
   and prepares a draft with checksums and a proof of origin.
4. The maintainer installs both packages, and publishes the draft by hand.

`sh scripts/release-notes.sh v0.1.0` prints the text of the draft.

## Check

```sh
sh scripts/check.sh              # format, lints, tests, licenses
sh scripts/test-output-loss.sh   # unplugs outputs on a private sound server
sh scripts/soak.sh 120 30        # two hours of 30-second tracks, silent
```

`check.sh` needs `cargo-deny`. The other two need PipeWire, WirePlumber, and
`pactl`. They start their own sound server: nothing is audible, and your audio
setup is not touched. `check.sh` does not run them.

A test that fails now and then is a finding. Look for the cause.

On GitHub, `.github/workflows` runs the same scripts:

| Workflow | Runs | Required |
|---|---|---|
| `ci.yml` | `check.sh` on Fedora, script lints, sign-off of every commit | yes |
| `audio.yml` | `test-output-loss.sh` | not yet: after 20 green runs out of 20 on one commit |
| `nightly.yml` | build and tests on Debian, Ubuntu, and Arch | no |
| `release.yml` | on a tag: packages, tried on three systems, and a draft of the release | no |

`GST_DEBUG=player-outputs:5 rellura` shows every change of the audio devices.

## Pictures of the window

```sh
cargo run -p player-ui --example look -- target/look en
```

draws the window in every state, with invented music. `de` does it in German.
The picture in the README (`docs/images/window.webp`) crossfades four views with
real album covers. The covers are not part of this repository. To draw the views,
put each cover into a folder of its own as `cover.jpg`, list the tracks in
`tracks.tsv` next to these folders, and pass the folder that holds them:

```sh
cargo run -p player-ui --example look -- target/look en target/look-music
```

This writes `shot-1.png` to `shot-4.png`, for the first four tracks of the list.

## Translations

The window is written in English in `crates/ui/ui/*.slint`. Translations are in
`crates/ui/lang/<code>/LC_MESSAGES/player-ui.po`. The few words that come from
Rust are in `crates/ui/src/text.rs`, which also picks the language. A test fails
when a German text is missing.
