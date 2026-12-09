#!/usr/bin/env bash
# Regenerates the README animation (docs/demo/sentinux.gif) from docs/demo/sentinux.tape.
# Needs vhs (https://github.com/charmbracelet/vhs) with its dependencies (ttyd, ffmpeg).
# Usage, from the repository root: scripts/demo-gif.sh
set -euo pipefail
cd "$(dirname "$0")/.."
command -v vhs > /dev/null || { echo "vhs is not installed: see https://github.com/charmbracelet/vhs" >&2; exit 1; }
cargo build --release --locked
# Local agent that plays the two demo remote nodes (see docs/demo/config.yaml)
./target/release/sentinux --agent --config docs/demo/config.yaml > /dev/null 2>&1 &
agent=$!
trap 'kill "$agent" 2> /dev/null || true' EXIT
vhs docs/demo/sentinux.tape
echo "written: docs/demo/sentinux.gif"
