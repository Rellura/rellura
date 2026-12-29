#!/bin/sh
# Tests scripts/package-version.sh with tags of every kind.
set -eu
cd "$(dirname "$0")/.."
version=$(sh scripts/package-version.sh)
check() {
  got=$(sh scripts/package-version.sh "$1" 2> /dev/null) || got=refused
  [ "$got" = "$2" ] || { echo "$1: expected $2, got $got" >&2; exit 1; }
}
check "v$version" "$version"
check "v$version-rc.1" "$version~rc.1"
check "v$version-rc.12" "$version~rc.12"
for wrong in "$version" "v$version-rc." "v$version-rc.1x" "v$version-beta" v99.0.0; do
  check "$wrong" refused
done
echo "package-version.sh: all cases pass"
