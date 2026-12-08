#!/usr/bin/env bash
# Genera THIRD-PARTY-LICENSES.md (avisos de copyright y textos de licencia de las dependencias
# que se compilan en el binario publicado, mas la std de Rust y musl) con cargo-about.
# La CI lo ejecuta antes de armar el paquete del release; tambien sirve en local.
#
# Uso: scripts/third-party-licenses.sh [salida]     (por defecto THIRD-PARTY-LICENSES.md)
# Requiere: cargo install cargo-about --locked --features cli --version 0.9.3
set -euo pipefail

cd "$(dirname "$0")/.."
OUT=${1:-THIRD-PARTY-LICENSES.md}

command -v cargo-about > /dev/null 2>&1 || {
    echo "cargo-about is required: cargo install cargo-about --locked --features cli --version 0.9.3" >&2
    exit 1
}

# --fail: error si alguna dependencia no tiene una licencia aceptada en about.toml
cargo about generate --locked --fail --config about.toml --output-file "$OUT" about.hbs
echo "generated $OUT ($(grep -c '^- \[' "$OUT") crate entries)"
