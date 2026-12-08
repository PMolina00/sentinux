# smart

[English](README.en.md) | **Español**

Los ejemplos usan una flota de cuatro hosts: `nodo1` (kiosk principal con panel físico), `nodo2` (segundo kiosk, con la galería), `nodo3` (servidor de almacenamiento, solo agente) y `nodo4` (servidor remoto en la nube, solo agente). Este addon está pensado para `nodo3` y sirve en cualquier host con discos.

Salud S.M.A.R.T. por disco (`smartctl -H -A -i -j`), temperatura, horas, sectores
reasignados/pendientes y uso de las ramas (`/srv/disco1`, `/mnt/disco2`, mergerfs `/srv/almacen`).

- Necesita `smartmontools` y root. Sin `smartctl` muestra "Falta smartctl" (no falla).
- No despierta discos dormidos (`-n standby`): enseña el último valor visto con "(reposo)". `SMART_STANDBY=0` los lee siempre.
- Alertas: SMART no pasa (crítica), sectores pendientes > 0, sectores reasignados que crecen
  (se mantiene `SMART_GROWTH_DAYS`=7 días), temperatura >= `SMART_TEMP_WARN`/`SMART_TEMP_CRIT`,
  uso de rama >= 90 % / 95 %.
- Estado en `$SENTINUX_STATE_DIR/smart-state.json` (/run: tras reiniciar se recalcula la base de "crecen").
- Ajustes por entorno: `SMART_DEVICES`, `SMART_MOUNTS`, `SMART_TEMP_WARN`, `SMART_TEMP_CRIT`,
  `SMART_GROWTH_DAYS`, `SMART_STANDBY`. Pruebas: `SMART_FIXTURE=<carpeta con sda.json...>`
  (`fixtures/ok`, `fixtures/malo`), `SMART_NOW`.
- Activar: `touch /etc/sentinux/addons.enabled.d/smart.yaml` (o `addons: [smart]` en hosts.yaml).
