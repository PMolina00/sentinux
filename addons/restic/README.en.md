# restic

**English** | [Español](README.md)

The examples use a fleet of four hosts: `nodo1` (main kiosk with a physical panel), `nodo2` (second kiosk, with the gallery), `nodo3` (storage server, agent only) and `nodo4` (remote cloud server, agent only). This addon is intended for `nodo3`.

Status of the `nodo3` backups, read from systemd (it does not touch the restic repositories).

Units of the `nodo3` example (all `oneshot` + timer; names and schedules are adapted to each installation):

| Backup | Service / timer | When |
|---|---|---|
| Local (`respaldo` disk) | `respaldo-local.service` / `.timer` | daily 02:30 |
| Cloud (Drive, restic+rclone) | `respaldo-nube.service` / `.timer` | daily 00:30 |
| Generic restic (`/etc/restic/repos`) | `restic-backup.service` / `.timer` | daily ~04:20 |
| Checks | `respaldo-local-check`, `respaldo-nube-check`, `restic-check` | weekly (Sunday) |
| Cloud summary | `respaldo-nube-estado.timer` (every 2 min) | writes `/srv/disco1/medios/.sentinux/respaldo-nube.json` |

- Per unit: "OK hace N h" (OK N h ago), "En curso" (running), "FALLÓ" (failed), "Sin ejecuciones aún" (no runs yet; for checks that have not run).
- Alerts: `Result` other than success (critical), last success > `RESTIC_MAX_AGE_H` (26 h; critical at 3x),
  checks > `RESTIC_CHECK_AGE_H` (216 h), inactive timer, cloud JSON stale (> 15 min) or with a bad status.
- Units that do not exist on the host are ignored: it can be activated on any host.
- Activate: `touch /etc/sentinux/addons.enabled.d/restic.yaml` (or `addons: [restic]` in hosts.yaml). It needs `systemctl` and `python3`.
- Tests: `RESTIC_FIXTURE=fixtures/nodo3.show RESTIC_NUBE_JSON=fixtures/respaldo-nube.json RESTIC_NOW=1794338100 ./run`.
