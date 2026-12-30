#!/bin/sh
# Tests that release-notes.sh does not leave entries of changelog.d out.
set -eu
cd "$(dirname "$0")/.."
tag=v$(sh scripts/package-version.sh)
fragment=changelog.d/zz-test-fragment.md
trap 'rm -f "$fragment"' EXIT
sh scripts/release-notes.sh "$tag" > /dev/null || { echo "refused without fragments" >&2; exit 1; }
printf -- '### Added\n\n- A test entry.\n' > "$fragment"
if sh scripts/release-notes.sh "$tag" > /dev/null 2>&1; then
  echo "wrote notes although a fragment was not collected" >&2
  exit 1
fi
echo "release-notes.sh: all cases pass"
