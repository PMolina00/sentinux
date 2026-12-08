# respaldo-nube

[English](README.en.md) | **Español**

Los ejemplos usan una flota de cuatro hosts: `nodo1` (kiosk principal con panel físico), `nodo2` (segundo kiosk, con la galería), `nodo3` (servidor de almacenamiento, solo agente) y `nodo4` (servidor remoto en la nube, solo agente). Este addon corre en `nodo1` y lee un resumen que escribe `nodo3`.

Resumen del respaldo cifrado `nodo3` -> Google Drive (restic + rclone). Sustituye
al addon legado `addons.d/respaldo-nube.sh` de un kiosk como `nodo1` (mismo comportamiento).

- Fuente: JSON que nodo3 escribe cada 2 min (`respaldo-nube-estado.timer`) en
  `/srv/disco1/medios/.sentinux/respaldo-nube.json`; nodo1 lo lee por NFS en
  `/mnt/almacen/medios/.sentinux/respaldo-nube.json` (o `RESPALDO_NUBE_SRC`).
- La lectura NFS va en segundo plano con `flock` (NFS "hard"): el addon solo lee
  la caché `$SENTINUX_STATE_DIR/respaldo-nube.json`. Primera pasada: "Esperando datos".
- Si el campo `generado` tiene más de 15 min, aviso "nodo3 no actualiza el respaldo".
- Activar: `touch /etc/sentinux/addons.enabled.d/respaldo-nube.yaml` (o `addons: [respaldo-nube]` en hosts.yaml).
- Tras activarlo ya no hace falta `addons.d/respaldo-nube.sh` (el manifiesto lo tapa; se puede borrar).
