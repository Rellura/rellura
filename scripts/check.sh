#!/bin/sh
# The whole gate: build dependencies, format, lints, tests, licenses.
# A missing tool fails the gate instead of being skipped.
set -eu
cd "$(dirname "$0")/.."
sh scripts/check-build-deps.sh
sh scripts/setup-fontconfig-shim.sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
# The speed test, on the kind of build that people use.
cargo test --locked --release -p player-library --test collection -- --exact \
  fifty_thousand_tracks_filter_within_a_few_frames
if ! command -v cargo-deny >/dev/null 2>&1; then
  echo "missing: cargo-deny (cargo install --locked cargo-deny)" >&2
  exit 1
fi
cargo deny check
