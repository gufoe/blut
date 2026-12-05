#!/usr/bin/env bash
# Build release and print the binary size. Profile overrides via env, e.g.
#   CARGO_PROFILE_RELEASE_OPT_LEVEL=s tools/size.sh "opt s"
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --release -q 2>&1 | grep -E "^error" -A5 || true
LC_ALL=C printf '%-28s %6.1f MB\n' "${1:-current}" "$(echo "$(stat -c %s target/release/blut) / 1048576" | bc -l)"
