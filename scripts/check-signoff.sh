#!/bin/sh
# Checks that every commit is signed off by its author, see CONTRIBUTING.md.
# Usage: sh scripts/check-signoff.sh <base> <head>
# Looks at the commits in <head> that are not in <base>. Merges are skipped.
# Exit codes: 0 all signed off, 1 a commit is not, other: git failed.
set -eu
[ "$#" -eq 2 ] || { echo "usage: check-signoff.sh <base> <head>" >&2; exit 2; }

# Why: assigned first, because a failing git inside the for line would be
# ignored and an empty list would pass.
commits=$(git rev-list --reverse --no-merges "$1..$2" --)
missing=0
for commit in $commits; do
  email=$(git show -s --format=%ae "$commit")
  # %(trailers) reads only the block at the end of the message.
  if ! git show -s --format='%(trailers:key=Signed-off-by,valueonly)' "$commit" |
    grep -qiF "<$email>"; then
    git show -s --format='not signed off by its author: %h %s' "$commit" >&2
    missing=1
  fi
done
if [ "$missing" -ne 0 ]; then
  echo "Read \"License and sign-off\" in CONTRIBUTING.md. Then, if you agree:" >&2
  echo "  git rebase --signoff $1 && git push --force-with-lease" >&2
fi
exit "$missing"
