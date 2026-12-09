#!/bin/sh
# Launched by kmscon on tty1. Shows Sentinux; on exit with q/Esc it offers the normal login.
# kmscon starts this script without a PATH: without one, addons with requires.bins were rejected.
export PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
cd /opt/sentinux || exit 1
/opt/sentinux/sentinux
exec /bin/login -p
