#!/bin/sh
# Builds the source and the binary RPM on Fedora: build-rpm.sh [tag]
# The result is in target/package. The source RPM holds all crates, so COPR can
# build it without a network. Only committed files are packed.
set -eu
cd "$(dirname "$0")/.."
version=$(sh scripts/package-version.sh "${1:-}")
out=$PWD/target/package
work=$(mktemp -d "${TMPDIR:-/tmp}/rellura-rpm.XXXXXX")
trap 'rm -rf "$work"' EXIT
mkdir -p "$out"
git archive --prefix="rellura-$version/" -o "$work/rellura-$version.tar.gz" HEAD
cargo vendor --locked --quiet "$work/vendor" > /dev/null
tar --zstd -cf "$work/rellura-$version-vendor.tar.zst" -C "$work" vendor
# Written into the spec, so a rebuild elsewhere knows the version too.
sed "s/^%global package_version .*/%global package_version $version/" \
  packaging/rellura.spec > "$work/rellura.spec"
rpmbuild -bs "$work/rellura.spec" --define "_sourcedir $work" --define "_srcrpmdir $out"
rpmbuild --rebuild "$out/rellura-$version-1"*.src.rpm \
  --define "_topdir $work/build" --define "_rpmdir $out"
