# smart

[English](README.md) | **Español**

Los ejemplos usan una flota de cuatro hosts: `nodo1` (kiosk principal con panel físico), `nodo2` (segundo kiosk, con la galería), `nodo3` (servidor de almacenamiento, solo agente) y `nodo4` (servidor remoto en la nube, solo agente). Este addon está pensado para `nodo3` y sirve en cualquier host con discos.

Salud S.M.A.R.T. por disco (`smartctl -H -A -i -j`), temperatura, horas, sectores
reasignados/pendientes y uso de los puntos de montaje (`/srv/disk1`, `/srv/disk2`, almacenamiento agrupado en `/srv/pool`).

- Necesita `smartmontools` y root. Sin `smartctl` muestra "smartctl missing" (no falla).
- No despierta discos dormidos (`-n standby`): enseña el último valor visto con "(standby)". `SMART_STANDBY=0` los lee siempre.
- Alertas: SMART no pasa (crítica), sectores pendientes > 0, sectores reasignados que crecen
  (se mantiene `SMART_GROWTH_DAYS`=7 días), temperatura >= `SMART_TEMP_WARN`/`SMART_TEMP_CRIT`,
  uso de montaje >= 90 % / 95 %.
- Estado en `$SENTINUX_STATE_DIR/smart-state.json` (/run: tras reiniciar se recalcula la base de "crecen").
- Ajustes por entorno: `SMART_DEVICES`, `SMART_MOUNTS`, `SMART_TEMP_WARN`, `SMART_TEMP_CRIT`,
  `SMART_GROWTH_DAYS`, `SMART_STANDBY`. Pruebas: `SMART_FIXTURE=<carpeta con sda.json...>`
  (`fixtures/ok`, `fixtures/bad`), `SMART_NOW`.
- Activar: `touch /etc/sentinux/addons.enabled.d/smart.yaml` (o `addons: [smart]` en hosts.yaml).

Nota: los textos que imprime el addon (etiquetas y valores del dashboard) están en inglés.
