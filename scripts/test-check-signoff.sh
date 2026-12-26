#!/bin/sh
# Tests scripts/check-signoff.sh with commits in a temporary repository.
# Exit code: 0 when every case behaves as expected, 1 otherwise.
set -eu
check=$(cd "$(dirname "$0")" && pwd)/check-signoff.sh
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
# Why: the person's own git settings, hooks and signing must not matter here.
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_SYSTEM=/dev/null
export GIT_AUTHOR_NAME=Ada GIT_AUTHOR_EMAIL=ada@example.org
export GIT_COMMITTER_NAME=Ada GIT_COMMITTER_EMAIL=ada@example.org
cd "$dir"
git init -q -b main
git commit -q --allow-empty -m "start, before the rule"
failed=0

# expect <0|1> <what is tested> <commit message>
expect() {
  base=$(git rev-parse HEAD)
  git commit -q --allow-empty -m "$3"
  status=0
  sh "$check" "$base" HEAD > output 2>&1 || status=$?
  if [ "$status" -ne "$1" ]; then
    echo "FAILED: $2 (exit $status, expected $1)" >&2
    cat output >&2
    failed=1
  fi
}

expect 0 "a signed commit passes" "fix: a

Signed-off-by: Ada <ada@example.org>"
expect 0 "other trailers may stand next to it" "fix: b

Co-Authored-By: Tool <tool@example.org>
Signed-off-by: Ada <Ada@Example.org>"
expect 1 "a missing line fails" "fix: c"
expect 1 "somebody else's line fails" "fix: d

Signed-off-by: Bob <bob@example.org>"
expect 1 "mentioning it in the text is not enough" "fix: e

Signed-off-by: Ada <ada@example.org>

is what I should have written."

# One bad commit between good ones is found, and named.
base=$(git rev-parse HEAD)
git commit -q --allow-empty -m "fix: the bad one"
git commit -q --allow-empty -s -m "fix: a good one"
if sh "$check" "$base" HEAD > output 2>&1 || ! grep -q "the bad one" output; then
  echo "FAILED: a bad commit below a good one has to be named" >&2
  failed=1
fi

# An unknown commit is an error, not an empty and therefore green range.
if sh "$check" 0000000000000000000000000000000000000001 HEAD > output 2>&1; then
  echo "FAILED: an unknown base has to fail" >&2
  failed=1
fi

[ "$failed" -eq 0 ] && echo "check-signoff: all cases passed"
exit "$failed"
