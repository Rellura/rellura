<p align="center"><img src="logos/Rellura-Logo.svg" alt="Rellura" width="420"></p>

# Rellura

A quiet, dark music player for the files on your disk. For Linux.

![The Rellura window: a list of tracks on the left, a large cover on the right. The background glows warm like the orange cover](docs/images/window.png)

The background takes its light from the cover:

![The same window with another cover. The background is blue like it](docs/images/window-blue.png)

- **No gaps.** The next track is handed over before the current one ends. Live
  albums and mixes play as they were recorded.
- **No surprises on the speakers.** When USB or Bluetooth headphones go away,
  playback pauses. It resumes when they return. An analog jack is not noticed yet.
- **Fast.** The window lists a large collection and searches it as you type.
- **Keyboard first.** Press `?` for all keys. Media keys and the player controls of
  the desktop work too.
- **Your files stay as they are.** Rellura reads music and never writes to it.

English and German, following the language of your desktop.

## Status

Early. It plays, searches, and updates a collection. Playlists are missing, see
the [roadmap](ROADMAP.md).

## Install

Packages for Fedora 45, Debian 13, and Ubuntu 26.04 are on the
[releases page](https://github.com/Rellura/rellura/releases), for x86_64. In the
folder of the download:

```sh
sudo dnf install ./rellura-*.x86_64.rpm   # Fedora
sudo apt install ./rellura_*_amd64.deb    # Debian and Ubuntu
```

Updates do not come by themselves yet.

### From source

On Fedora, in a copy of this repository:

```sh
sudo dnf install cargo gcc gstreamer1-devel gstreamer1-plugins-base-devel \
  gstreamer1-plugins-good pipewire-gstreamer fontconfig-devel
sh scripts/install.sh
```

It installs into `~/.local`, for you only. Rust 1.96 or newer is needed. For other
systems and codecs see [docs/BUILDING.md](docs/BUILDING.md).

## Use

```sh
rellura                # open the window
rellura scan ~/Music   # add a folder without the window
```

In the window, the button with the folder or the key `o` adds a folder. The
window looks for new and changed files each time it opens. Enter plays the
selected track and queues the ones below it. `rellura help` lists the commands
for the terminal.

The collection is kept in `~/.local/share/rellura`, the settings in
`~/.config/rellura`.

## Where it comes from

Rellura is a player of its own, written in Rust with
[Slint](https://slint.dev) and [GStreamer](https://gstreamer.freedesktop.org).
It is not a version of [Strawberry](https://www.strawberrymusicplayer.org) and
not connected to it. A few rules follow Strawberry's code, such as how M3U
playlists are read. Those files name its authors.

## Who publishes it

Rellura is a project of DB-RAG UG (haftungsbeschränkt), a company in Germany.

## Made with AI

Most of the code, tests, and documentation was written with Claude, an AI model
by Anthropic, under the direction of the maintainer, who decides what goes in.  
All commits made this way have to carry a `Co-Authored-By` line.

## Contribute

Reports and changes are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) shows the way
from a fork to a pull request, with all commands. Every commit has to be
[signed off](CONTRIBUTING.md#how-to-sign-off) with `git commit -s`.

## License

[GPL-3.0-or-later](COPYING). Slint is used under GPL version 3, so a built
program is distributed under version 3. The Inter font is under the
[SIL Open Font License](crates/ui/ui/fonts/OFL.txt).

Found a security problem? See [SECURITY.md](SECURITY.md).
