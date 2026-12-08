#!/usr/bin/env bash
# ==============================================================================
# install.sh: MANUAL installation of Sentinux on ONE host.
#
# To manage several hosts you can instead use deploy/sentinux-deploy (on the build
# machine) + deploy/sentinux-install (on each host); see docs/dev/despliegue.en.md and
# deploy/INSTALAR-LADO-SERVIDOR.en.md.
#
# What it does: copies the binary to /opt/sentinux, creates config.yaml/events.yaml if
# missing (mode 0600, owned by root), copies the example addons to addons.d/ (legacy mode,
# not activated), installs the systemd units WITHOUT enabling them and links the
# "sentinux" command.
# Usage: sudo ./install.sh   (from the package folder, with the "sentinux" binary next to it)
# ==============================================================================
set -euo pipefail

if [ "${EUID:-$(id -u)}" -ne 0 ]; then
    echo "Run it with sudo: sudo ./install.sh" >&2
    exit 1
fi

AQUI=$(cd "$(dirname "$0")" && pwd)
INSTALL_DIR="/opt/sentinux"
BIN_SOURCE="$AQUI/sentinux"
[ -f "$BIN_SOURCE" ] || { echo "Binary 'sentinux' not found next to install.sh" >&2; exit 1; }

echo "== Installing Sentinux into $INSTALL_DIR"
install -d -m 0755 "$INSTALL_DIR" /etc/sentinux /etc/sentinux/addons.enabled.d
# If the folders already existed with another owner, that user could change what root runs
chown root:root "$INSTALL_DIR" /etc/sentinux /etc/sentinux/addons.enabled.d

# Atomic binary install (rename over the target)
install -m 0755 "$BIN_SOURCE" "$INSTALL_DIR/.sentinux.nuevo"
mv -f "$INSTALL_DIR/.sentinux.nuevo" "$INSTALL_DIR/sentinux"
"$INSTALL_DIR/sentinux" --version | head -n1

# config.yaml and events.yaml only if missing. config.yaml may hold tokens: 0600.
for f in config.yaml events.yaml; do
    if [ ! -f "$INSTALL_DIR/$f" ]; then
        install -m 0600 "$AQUI/$f" "$INSTALL_DIR/$f"
        echo "   created $INSTALL_DIR/$f"
    else
        echo "   $INSTALL_DIR/$f already exists: kept"
    fi
done

# Example addons (legacy mode, loose scripts). Copy only; never deletes anything.
if [ -d "$AQUI/addons.d" ]; then
    install -d -m 0755 "$INSTALL_DIR/addons.d"
    # Copied WITHOUT the execute bit: the kiosk runs (as root) every executable script in this
    # folder, and the examples show made-up data. Existing files are left alone.
    for f in "$AQUI"/addons.d/*; do
        [ -f "$f" ] || continue
        [ -e "$INSTALL_DIR/addons.d/$(basename "$f")" ] || install -m 0644 "$f" "$INSTALL_DIR/addons.d/"
    done
    echo "   example addons copied, not enabled (chmod +x $INSTALL_DIR/addons.d/<script> to enable one)"
fi
# Package with v1 addons (addons/<id>/): all are installed; enable them in /etc/sentinux/addons.enabled.d/
if [ -d "$AQUI/addons" ]; then
    install -d -m 0755 "$INSTALL_DIR/addons"
    cp -a "$AQUI/addons/." "$INSTALL_DIR/addons/"
    # The core rejects addons writable by group/others or owned by someone else: do not
    # depend on the umask or on the user who unpacked the package
    chown -R root:root "$INSTALL_DIR/addons"
    chmod -R a-st,go-w "$INSTALL_DIR/addons"
fi

ln -sf "$INSTALL_DIR/sentinux" /usr/local/bin/sentinux

echo "== Brightness permission (/sys/class/backlight): write access for the video group"
UDEV_RULE_FILE="/etc/udev/rules.d/90-backlight.rules"
if [ ! -f "$UDEV_RULE_FILE" ]; then
    cat > "$UDEV_RULE_FILE" << 'RULE'
ACTION=="add", SUBSYSTEM=="backlight", RUN+="/bin/chgrp video /sys/class/backlight/%k/brightness", RUN+="/bin/chmod g+w /sys/class/backlight/%k/brightness"
RULE
    udevadm control --reload-rules || true
    udevadm trigger || true
fi

echo "== systemd units (not enabled)"
for u in sentinux.service sentinux-agent.service; do
    if [ -f "$AQUI/$u" ]; then install -m 0644 "$AQUI/$u" "/etc/systemd/system/$u"; fi
done
systemctl daemon-reload

cat << 'FIN'

Sentinux installed. Next steps (pick what fits this host):

  Edit the configuration:      sudo nano /opt/sentinux/config.yaml   (weather and remote nodes are off)
  Try it on the console:       cd /opt/sentinux && sudo sentinux     (q or Esc to quit)
  Agent in the background:     set agent.api_token in config.yaml, then
                               sudo systemctl enable --now sentinux-agent
  Kiosk on tty1 (screen):      see deploy/kmscon-kiosk.conf and deploy/kiosk.sh (kmscon), or
                               sudo systemctl enable --now sentinux   (plain unit on tty1)

Sentinux runs as root: read SECURITY.md before exposing the agent on a network.
To manage several hosts with sentinux-deploy, see deploy/INSTALAR-LADO-SERVIDOR.en.md.
FIN
