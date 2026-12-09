#!/usr/bin/env bash
# ==============================================================================
# Installs Sentinux on ONE host from the published releases (downloads, checks the sha256
# and runs install.sh with sudo). Several hosts can be managed with deploy/sentinux-deploy
# (see deploy/INSTALAR-LADO-SERVIDOR.md).
#
# Usage:
#   curl --proto '=https' --tlsv1.2 -fsSL https://raw.githubusercontent.com/PMolina00/sentinux/main/get-sentinux.sh | bash
#   SENTINUX_VERSION=v0.3.1   pins the version (recommended); without it the latest release is installed.
#
# WARNING: this runs downloaded code as root. Read the script first, or download the package by hand
# and verify it (sha256sum -c, or `gh attestation verify <package> --repo PMolina00/sentinux`).
# ==============================================================================
set -euo pipefail

TMP_DIR=""

# Everything inside a function: if the download of this script is cut short, bash runs nothing.
main() {
    local repo="PMolina00/sentinux" arch base f
    case "$(uname -m)" in
        x86_64 | amd64) arch=x86_64 ;;
        aarch64 | arm64) arch=aarch64 ;;
        *) echo "Unsupported architecture: $(uname -m)" >&2; exit 1 ;;
    esac
    if [ -n "${SENTINUX_VERSION:-}" ]; then
        [[ $SENTINUX_VERSION =~ ^v[0-9A-Za-z.+-]+$ ]] || { echo "Invalid SENTINUX_VERSION: $SENTINUX_VERSION" >&2; exit 1; }
        base="https://github.com/$repo/releases/download/$SENTINUX_VERSION"
    else
        base="https://github.com/$repo/releases/latest/download"
    fi
    f="sentinux-linux-$arch.tar.gz"
    command -v curl > /dev/null 2>&1 || { echo "curl is required." >&2; exit 1; }
    command -v sha256sum > /dev/null 2>&1 || { echo "sha256sum is required." >&2; exit 1; }

    TMP_DIR=$(mktemp -d)
    trap 'rm -rf -- "$TMP_DIR"' EXIT

    echo "Downloading $base/$f"
    curl --proto '=https' --tlsv1.2 -fsSL "$base/$f" -o "$TMP_DIR/$f"
    curl --proto '=https' --tlsv1.2 -fsSL "$base/$f.sha256" -o "$TMP_DIR/$f.sha256"
    (cd "$TMP_DIR" && sha256sum -c "$f.sha256") || { echo "sha256 mismatch: not installing." >&2; exit 1; }

    tar -xzf "$TMP_DIR/$f" -C "$TMP_DIR" --no-same-owner
    (cd "$TMP_DIR/sentinux" && sudo ./install.sh)
    echo "Done. Edit /opt/sentinux/config.yaml, then run: cd /opt/sentinux && sudo sentinux"
}

main "$@"
