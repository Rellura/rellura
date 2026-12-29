# Built by scripts/build-rpm.sh, which sets the version and packs the crates.
# Nothing is downloaded during the build, so it also works on COPR.
%global package_version 0

# The program is stripped. Without this, a second package with 400 MB of debug
# data is built that nobody asked for.
%global debug_package %{nil}
%global rustflags_debuginfo 0
# There is no changelog here, see CHANGELOG.md.
%global source_date_epoch_from_changelog 0

Name:           rellura
Version:        %{package_version}
Release:        1%{?dist}
Summary:        A quiet, dark music player for local files

# Slint, which is built in, is used under version 3 only. The licenses of all
# libraries are in THIRD-PARTY-LICENSES.txt.
License:        GPL-3.0-or-later AND GPL-3.0-only AND MIT AND Apache-2.0 AND BSD-2-Clause AND BSD-3-Clause AND ISC AND Unicode-3.0 AND Zlib AND OFL-1.1
URL:            https://github.com/Rellura/rellura
Source0:        rellura-%{version}.tar.gz
Source1:        rellura-%{version}-vendor.tar.zst
# Tested on x86_64 only.
ExclusiveArch:  x86_64

BuildRequires:  cargo >= 1.96
BuildRequires:  desktop-file-utils
BuildRequires:  gcc
BuildRequires:  pkgconfig(fontconfig)
BuildRequires:  pkgconfig(gstreamer-1.0)
BuildRequires:  pkgconfig(gstreamer-plugins-base-1.0)
BuildRequires:  python3
BuildRequires:  zstd

Requires:       hicolor-icon-theme
# playbin3, then the usual formats and the sound output.
Requires:       gstreamer1-plugins-base%{?_isa}
Requires:       gstreamer1-plugins-good%{?_isa}
# Without it, returning headphones are not noticed.
Requires:       pipewire-gstreamer%{?_isa}
# Loaded while the program runs, so RPM does not find them.
Requires:       libglvnd-egl%{?_isa}
Requires:       libwayland-client%{?_isa}
Requires:       libwayland-cursor%{?_isa}
Requires:       libwayland-egl%{?_isa}
Requires:       libX11%{?_isa}
Requires:       libX11-xcb%{?_isa}
Requires:       libXcursor%{?_isa}
Requires:       libXi%{?_isa}
Requires:       libxkbcommon%{?_isa}
Requires:       libxkbcommon-x11%{?_isa}
# More formats, and the folder dialog.
Recommends:     gstreamer1-plugin-libav
Recommends:     gstreamer1-plugins-bad-free
Recommends:     xdg-desktop-portal

%description
Rellura plays the music files on your disk without gaps. It pauses when
headphones go away and resumes when they return. It searches a large collection
as you type, works with the keyboard alone, and never writes to your music files.

%prep
%autosetup -a 1
mkdir -p .cargo
cat > .cargo/config.toml <<'CONFIG'
[source.crates-io]
replace-with = "vendored-sources"
[source.vendored-sources]
directory = "vendor"
[net]
offline = true
CONFIG

%build
cargo build --locked --release -p player-ui --bin rellura
python3 scripts/third-party-licenses.py THIRD-PARTY-LICENSES.txt

%install
DESTDIR=%{buildroot} PREFIX=%{_prefix} sh scripts/install.sh

%check
desktop-file-validate %{buildroot}%{_datadir}/applications/io.github.rellura.Rellura.desktop
%{buildroot}%{_bindir}/rellura --version

%files
%license COPYING THIRD-PARTY-LICENSES.txt
%doc README.md CHANGELOG.md
%{_bindir}/rellura
%{_datadir}/applications/io.github.rellura.Rellura.desktop
%{_datadir}/icons/hicolor/scalable/apps/io.github.rellura.Rellura.svg
