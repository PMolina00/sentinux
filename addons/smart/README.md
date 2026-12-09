# smart

**English** | [Español](README.es.md)

The examples use a fleet of four hosts: `nodo1` (main kiosk with a physical panel), `nodo2` (second kiosk, with the gallery), `nodo3` (storage server, agent only) and `nodo4` (remote cloud server, agent only). This addon is intended for `nodo3` and works on any host with disks.

S.M.A.R.T. health per disk (`smartctl -H -A -i -j`), temperature, hours, reallocated/pending
sectors and usage of the storage mounts (`/srv/disk1`, `/srv/disk2`, pooled storage at `/srv/pool`).

- It needs `smartmontools` and root. Without `smartctl` it shows "smartctl missing"; it does not fail.
- It does not wake sleeping disks (`-n standby`): it shows the last value seen with "(standby)". `SMART_STANDBY=0` always reads them.
- Alerts: SMART not passing (critical), pending sectors > 0, reallocated sectors that grow
  (kept for `SMART_GROWTH_DAYS`=7 days), temperature >= `SMART_TEMP_WARN`/`SMART_TEMP_CRIT`,
  mount usage >= 90 % / 95 %.
- State in `$SENTINUX_STATE_DIR/smart-state.json` (/run: after a reboot the baseline for "growing" is recalculated).
- Settings through the environment: `SMART_DEVICES`, `SMART_MOUNTS`, `SMART_TEMP_WARN`, `SMART_TEMP_CRIT`,
  `SMART_GROWTH_DAYS`, `SMART_STANDBY`. Tests: `SMART_FIXTURE=<folder with sda.json...>`
  (`fixtures/ok`, `fixtures/bad`), `SMART_NOW`.
- Activate: `touch /etc/sentinux/addons.enabled.d/smart.yaml` (or `addons: [smart]` in hosts.yaml).
