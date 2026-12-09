# restic

[English](README.md) | **Español**

Los ejemplos usan una flota de cuatro hosts: `nodo1` (kiosk principal con panel físico), `nodo2` (segundo kiosk, con la galería), `nodo3` (servidor de almacenamiento, solo agente) y `nodo4` (servidor remoto en la nube, solo agente). Este addon está pensado para `nodo3`.

Estado de los respaldos de `nodo3` leyendo systemd (no toca los repositorios restic).

Unidades del ejemplo `nodo3` (todas `oneshot` + timer; los nombres y horarios se adaptan a cada instalación):

| Respaldo | Servicio / timer | Cuándo |
|---|---|---|
| Local (disco `respaldo`) | `respaldo-local.service` / `.timer` | diario 02:30 |
| Nube (Drive, restic+rclone) | `respaldo-nube.service` / `.timer` | diario 00:30 |
| restic genérico (`/etc/restic/repos`) | `restic-backup.service` / `.timer` | diario ~04:20 |
| Verificaciones | `respaldo-local-check`, `respaldo-nube-check`, `restic-check` | semanal (domingo) |
| Resumen nube | `respaldo-nube-estado.timer` (cada 2 min) | escribe `/srv/disk1/media/.sentinux/respaldo-nube.json` |

- Por unidad: "OK N h ago", "Running since ...", "FAILED", "No runs yet" (verificaciones que no han corrido).
- Alertas: `Result` distinto de success (crítica), último éxito > `RESTIC_MAX_AGE_H` (26 h; crítica a 3x),
  verificaciones > `RESTIC_CHECK_AGE_H` (216 h), timer inactivo, JSON de la nube obsoleto (> 15 min) o con estado malo.
- Las unidades que no existen en el host se ignoran: se puede activar en cualquier host.
- Activar: `touch /etc/sentinux/addons.enabled.d/restic.yaml` (o `addons: [restic]` en hosts.yaml). Necesita `systemctl` y `python3`.
- Pruebas: `RESTIC_FIXTURE=fixtures/nodo3.show RESTIC_NUBE_JSON=fixtures/respaldo-nube.json RESTIC_NOW=1794338100 ./run`.

Nota: los textos que imprime el addon (etiquetas y valores del dashboard) están en inglés.
