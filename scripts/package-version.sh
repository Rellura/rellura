#!/bin/sh
# Prints the version of the packages: package-version.sh [tag]
# A tag has to match the version in crates/ui/Cargo.toml. v0.1.0-rc.1 becomes
# 0.1.0~rc.1, which RPM and dpkg both sort before 0.1.0.
set -eu
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' crates/ui/Cargo.toml | head -n 1)
tag=${1:-}
case "$tag" in
  "" | "v$version") echo "$version" ;;
  "v$version-rc."*[!0-9]* | "v$version-rc.") ;;
  "v$version-rc."*) echo "$version~${tag#"v$version-"}" ;;
esac | grep . || {
  echo "the tag $tag does not match version $version" >&2
  exit 1
}
