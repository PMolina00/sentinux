#!/bin/sh
# Lanzado por kmscon en tty1. Muestra Sentinux; al salir con q/Esc ofrece el login normal.
# kmscon lanza este script sin PATH: sin el, los addons con requires.bins se rechazaban.
export PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
cd /opt/sentinux || exit 1
/opt/sentinux/sentinux
exec /bin/login -p
