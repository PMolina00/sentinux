#!/usr/bin/env bash
# Generates THIRD-PARTY-LICENSES.md (copyright notices and license texts of the dependencies
# compiled into the published binary, plus Rust's std and musl) with cargo-about.
# CI runs it before assembling the release package; it also works locally.
#
# Usage: scripts/third-party-licenses.sh [output]     (default THIRD-PARTY-LICENSES.md)
# Requires: cargo install cargo-about --locked --features cli --version 0.9.3
set -euo pipefail

cd "$(dirname "$0")/.."
OUT=${1:-THIRD-PARTY-LICENSES.md}

command -v cargo-about > /dev/null 2>&1 || {
    echo "cargo-about is required: cargo install cargo-about --locked --features cli --version 0.9.3" >&2
    exit 1
}

# --fail: error if any dependency has no license accepted in about.toml
cargo about generate --locked --fail --config about.toml --output-file "$OUT" about.hbs
echo "generated $OUT ($(grep -c '^- \[' "$OUT") crate entries)"
