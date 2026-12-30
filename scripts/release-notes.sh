#!/bin/sh
# Prints the text of a release: release-notes.sh <tag>
# How to install, then the changes of this version from CHANGELOG.md.
set -eu
cd "$(dirname "$0")/.."
tag=$1
sh scripts/package-version.sh "$tag" > /dev/null
version=${tag#v}
version=${version%-rc.*}
for fragment in changelog.d/*.md; do
  [ "$fragment" = changelog.d/README.md ] || [ ! -e "$fragment" ] || {
    echo "move $fragment into CHANGELOG.md first" >&2
    exit 1
  }
done
# From the heading of the version to the next one.
changes=$(awk -v heading="## $version" '
  /^## / { inside = ($0 == heading); next }
  inside { print }
' CHANGELOG.md)
[ -n "$changes" ] || {
  echo "CHANGELOG.md has no section \"## $version\"" >&2
  exit 1
}
cat <<TEXT
## Install

Download the package for your system and run, in the folder where it is:

- Fedora 45: \`sudo dnf install ./rellura-*.x86_64.rpm\`
- Debian 13 and Ubuntu 26.04: \`sudo apt install ./rellura_*_amd64.deb\`

Only for x86_64. \`sha256sum --check --ignore-missing SHA256SUMS\` finds a damaged
download, and \`gh attestation verify FILE --repo Rellura/rellura\` shows that a
package was built from this repository.

## Changes
$changes
TEXT
