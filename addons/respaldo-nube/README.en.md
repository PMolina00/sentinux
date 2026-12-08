# respaldo-nube

**English** | [Español](README.md)

The examples use a fleet of four hosts: `nodo1` (main kiosk with a physical panel), `nodo2` (second kiosk, with the gallery), `nodo3` (storage server, agent only) and `nodo4` (remote cloud server, agent only). This addon runs on `nodo1` and reads a summary written by `nodo3`.

Summary of the encrypted backup `nodo3` -> Google Drive (restic + rclone). It replaces
the legacy addon `addons.d/respaldo-nube.sh` of a kiosk such as `nodo1` (same behavior).

- Source: a JSON file that nodo3 writes every 2 min (`respaldo-nube-estado.timer`) to
  `/srv/disco1/medios/.sentinux/respaldo-nube.json`; nodo1 reads it over NFS at
  `/mnt/almacen/medios/.sentinux/respaldo-nube.json` (or `RESPALDO_NUBE_SRC`).
- The NFS read runs in the background with `flock` (NFS "hard"): the addon only reads
  the cache `$SENTINUX_STATE_DIR/respaldo-nube.json`. First pass: "Esperando datos" (waiting for data).
- If the `generado` field is more than 15 min old, the warning "nodo3 no actualiza el respaldo" (nodo3 is not updating the backup) is shown.
- Activate: `touch /etc/sentinux/addons.enabled.d/respaldo-nube.yaml` (or `addons: [respaldo-nube]` in hosts.yaml).
- After activating it, `addons.d/respaldo-nube.sh` is no longer needed (the manifest overrides it; it can be deleted).
