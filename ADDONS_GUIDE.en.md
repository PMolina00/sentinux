# Sentinux Addons Guide (contract v1)

**English** | [Español](ADDONS_GUIDE.md)

This guide is aimed at anyone who wants to write, activate or deploy addons. It describes contract v1 as implemented by version 0.3.0. The examples use a fleet of four example hosts: `nodo1` (main kiosk), `nodo2` (second kiosk, with the gallery), `nodo3` (storage server, agent only) and `nodo4` (remote cloud server, agent only).

An addon is an **external program** (bash, python, go, a binary...) that Sentinux runs.
There are two kinds:

- **`kind: data`**: prints a JSON with metrics and alerts; it is shown in the
  *ADDONS Y SERVICIOS* (addons and services) card of the kiosk (and, if it runs on a node with an agent, in that node's view).
- **`kind: view`**: a dashboard key **yields the screen** (the entire TTY) to it until it
  finishes; then the kiosk comes back and redraws.

`kind: action` exists in the model but is **not supported yet**: it is rejected with a warning.

> **Without addons, Sentinux behaves exactly as before.** If there are no directories,
> activations or `custom_addons`, the card does not appear.

> **Contract details worth keeping in mind when writing addons:**
> 1. The manifest `env:` accepts **two forms**: a list of names inherited from the kiosk's environment
>    (`env: [ADGUARD_ENV]`) **or** a `name: value` map (`env: {ADGUARD_ENV: /etc/sentinux/adguard.env}`).
>    The map is mostly useful in the host activation.
> 2. New optional field **`max_session_sec`** for views (closes the view when it expires).
> 3. A view does **not** receive `SENTINUX_STATE_DIR` as `HOME` (it keeps the real HOME) and
>    **does** receive `TERM`, `COLORTERM`, `USER`, `LOGNAME`. Data addons receive
>    `HOME=$SENTINUX_STATE_DIR` (see Security).
> 4. Each addon (data **and** view) runs in its **own process group**; a view also
>    becomes the foreground group of the TTY (and the kiosk takes it back on return). When
>    `max_session_sec` expires, the whole group is killed (SIGTERM, 2 s grace, SIGKILL).
> 5. Keys: a single visible ASCII character or `F2`..`F12`. The list of reserved keys is
>    in [Views](#views-kind-view).
> 6. The activation may carry `enabled: false` (equivalent to not existing).

---

## 1. Where They Live and How They Are Activated

```
/opt/sentinux/                         ← lo reemplaza el deploy (igual en todos los hosts)
   addons/<id>/addon.yaml + ejecutable   (catálogo: TODOS los addons)
   addons.d/                             (modo legado: scripts sueltos, api 0; solo kiosk)
/etc/sentinux/                         ← propiedad del host; el deploy no lo pisa
   addons.enabled.d/<id>.yaml            (activación + overrides)
```

**The existence of `/etc/sentinux/addons.enabled.d/<id>.yaml` activates the addon** `<id>` from the
catalog. The file may be empty or contain only comments. If it starts with

```
# gestionado-por: sentinux-deploy
```

it is managed by `sentinux-install addons-sync` (from `deploy/hosts.yaml`) and may be deleted by it;
those without that line are manual activations and the deploy does **not** touch them.

Overrides allowed in the activation (all optional):

```yaml
# /etc/sentinux/addons.enabled.d/adguard.yaml
enabled: true            # false = como si no existiera
interval_sec: 120
timeout_ms: 3000
env: { ADGUARD_ENV: /etc/sentinux/adguard.env }   # o [NOMBRE, ...] para heredar
key: g                   # solo vistas: cambiar la tecla
run_as: sentinux-addon   # (Linux) usuario de ESTE addon; prevalece sobre addons.run_as (ver §6)
max_memory_mb: 512       # datos: tope de memoria virtual (RLIMIT_AS); 0 = sin tope
max_procs: 50            # datos: tope de procesos del usuario (RLIMIT_NPROC); 0/ausente = sin tope
```

The paths are configurable in `config.yaml`:

```yaml
addons:
  enabled: true                               # interruptor general (también en Config)
  enabled_dir: /etc/sentinux/addons.enabled.d # activaciones del host
  catalog_dir: /opt/sentinux/addons           # catálogo
  directory: addons.d                         # modo legado (solo kiosk)
  update_interval_sec: 10                     # intervalo por defecto y cada cuánto se redescubre
  max_concurrency: 2                          # addons ejecutándose a la vez
  # run_as: sentinux-addon                    # (Linux) usuario para los addons; ver Seguridad
  custom_addons: []                           # ver §4
```

Adding or removing an activation does **not** require a restart: it is rediscovered every
`update_interval_sec` seconds.

Precedence if two sources use the same id: activation/manifest > `custom_addons` > `addons.d/`.
The loser is ignored with a warning in the log (useful when migrating: the old `adguard.sh` in
`addons.d/` is overridden by `addons/adguard`). Two scripts in `addons.d/` with the same id
(`foo.sh` and `foo.py`): the first by name wins and the other appears **rejected** on the card.

## 2. The `addon.yaml` Manifest

```yaml
# addon de datos
id: adguard              # [a-z0-9_-], igual al nombre de su carpeta
name: AdGuard Home
version: 1.0.0
api: 1                   # versión del contrato; otra => se ignora con aviso
kind: data               # data | view | action (action: no soportado aún)
command: ["./run"]       # array, sin shell. "./x" = relativo a la carpeta del addon
interval_sec: 60         # 2 .. 86400 (por defecto addons.update_interval_sec)
timeout_ms: 1500         # 100 .. 30000 (por defecto 2000)
max_output_bytes: 16384  # 1024 .. 1048576 (por defecto 16 KiB)
env: [ADGUARD_ENV]       # variables extra (lista = heredar; mapa = valor fijo)
max_memory_mb: 1024      # datos: RLIMIT_AS en MiB (por defecto 1024; 0 = sin tope; 16..65536)
max_procs: 0             # datos: RLIMIT_NPROC (por defecto sin tope; ojo: cuenta TODO el uid)
requires: { bins: [curl], apt: [curl] }   # bins: el núcleo rechaza el addon si falta alguno en PATH
```

```yaml
# addon de vista
id: galeria
name: Galería
api: 1
kind: view
key: g                   # el núcleo rechaza las teclas suyas
command: ["./sentinux-galeria"]
max_session_sec: 3600    # opcional
requires: { bins: [mpv, chafa] }
```

Validation rules (if anything fails, **that** addon is ignored and appears on the card as
`FALLO … rechazado: <reason>`; the rest keep working):

- Valid YAML, `id` equal to the folder and to the activation file name, `api: 1`.
- The relative executable exists inside the folder (it cannot use `..`), has the `+x` bit and
  passes the permissions check (below). An absolute path or a bare name (`python3`)
  is looked up in the allowlisted `PATH`.
- Every executable in `requires.bins` exists in the process `PATH`; if any is missing the addon
  is **rejected** with an actionable reason, e.g. `falta en PATH: smartctl (instalar: apt install
  smartmontools)` (taken from `requires.apt`). Names containing `/` are checked as a path.
- Valid `env` names (`[A-Za-z_][A-Za-z0-9_]*`) without the `SENTINUX_` prefix.
- View: `key` is mandatory, valid, not reserved and not used by another view.
- Unknown fields are ignored (forward compatibility).

## 3. Data Contract v1 (`kind: data`)

The addon prints **a single JSON** to stdout and exits with code 0:

```json
{
  "api": 1,
  "title": "AdGuard Home",
  "status": "ok",
  "metrics": [
    { "label": "Protección", "value": "Activa", "status": "ok" },
    { "label": "Bloqueadas", "value": "1.204 (12,3%)", "status": "ok", "progress_percent": 12.3 }
  ],
  "alerts": [
    { "key": "caido", "title": "AdGuard caído", "message": "El DNS no responde", "severity": "critical" }
  ]
}
```

| Field | Required | Notes |
|---|---|---|
| `title` | no (recommended) | empty ⇒ the manifest `name` is shown |
| `status` | no | `ok` (default), `warning`, `critical`/`error`/`fail`; anything else ⇒ caution |
| `metrics[]` | no | `label`, `value`, `status` (`ok`/`warning`/`critical`/`info`), `progress_percent` (0-100, draws a gauge) |
| `alerts[]` | no | `title`, `message`, `severity` (`critical`/`warning`/`info`), `key` |
| `alert` | no | a single alert (old form); accepted alongside `alerts[]` |
| `id` | no | **comes from the manifest** (or the file name in `addons.d/`) |
| `api` | no | informational |

- **`key` gives the alert a stable identity**: its id is `addon_<id>_<key>`. Without `key`, the
  normalized title is used (`addon_<id>_<normalized_title>`), so a title that changes
  (`"Batería al 9 %"`) generates a new alert on every change: use `key`. For compatibility,
  `id` inside an alert is accepted as a synonym of `key`.
- Limits on what is displayed: title 64 characters, labels 32, values 64, message 300;
  up to 16 metrics and 8 alerts. **All text is sanitized** (ESC, CR, BEL, invisible
  characters and bidi control characters are removed) before reaching the screen.
- If the addon fails (code ≠ 0, timeout, invalid JSON, output too large) the last good data is
  kept **dimmed** with "hace N s" (N s ago) and its alerts remain in force; the card
  returns to normal with the next successful run. An addon that never worked
  shows `FALLO <reason>`.
- If there are more addons than fit, the card rotates through pages every 8 s (indicator `1/3`).

Variables the addon receives:

| Variable | Value |
|---|---|
| `SENTINUX_API` | version of the addon contract (`1`; `0` in `addons.d/`) |
| `SENTINUX_ADDON_ID` | its id |
| `SENTINUX_CONFIG_DIR` | **persistent** configuration directory of the host (the one containing `addons.enabled.d`; normally `/etc/sentinux`). See below |
| `SENTINUX_STATE_DIR` | private (0700) directory, persistent for the duration of the boot: `/run/sentinux/addons/<id>`; if it cannot be created, `$TMPDIR/sentinux-addons-<uid>/<id>`. Use it for caches and locks |
| `HOME` | equal to `SENTINUX_STATE_DIR` (data) |
| `PATH`, `LANG`, `LANGUAGE`, `LC_*` (ALL, CTYPE, MESSAGES, NUMERIC, TIME), `TZ` | inherited if they exist |
| those in `env:` | per the manifest / the activation |

Nothing else from the kiosk's environment reaches the addon (`env_clear`).

**Configuration and state contract** (so that all addons agree):

- **Persistent host configuration** (credentials, paths, thresholds): `$SENTINUX_CONFIG_DIR/<id>.yaml`
  or `$SENTINUX_CONFIG_DIR/<id>.env` (`KEY=value`, mode 600 if it holds secrets). It belongs to root and the
  deploy does not overwrite it (per-host files go in `deploy/hosts/<host>/etc/sentinux/`). The addon
  **reads** it, never writes it. Small settings that are not secrets can go as `env:` in the
  activation (`/etc/sentinux/addons.enabled.d/<id>.yaml`).
- **Volatile state** (caches, locks, the last value seen): `$SENTINUX_STATE_DIR` (0700, under `/run`:
  it does not survive a reboot). The addon must work if the state is empty.
- An addon that wants credentials at another path receives it through `env:` (like `ADGUARD_ENV`), and keeps
  a default value under `$SENTINUX_CONFIG_DIR` (with `/etc/sentinux` if the variable is not set, in
  case it is run by hand).

## 4. `custom_addons` (in config.yaml)

```yaml
addons:
  custom_addons:
    - id: gpu
      name: GPU
      command: ["/usr/local/bin/gpu-status", "--json"]   # o el string viejo: "/usr/local/bin/gpu-status --json"
      interval_sec: 30        # opcionales: interval_sec, timeout_ms, max_output_bytes, env
      enabled: true
    - id: shell
      name: Consola
      kind: view
      key: t
      command: ["/bin/bash", "-l"]
```

The old string form is split on spaces (no quoting); use the array if an argument contains spaces.

## 5. Views (`kind: view`)

When the key is pressed on the dashboard (any tab, with neither the help nor the question box
open) the core:

1. pauses the keyboard reader and waits for it to release the terminal;
2. leaves raw mode and the alternate screen and shows the cursor;
3. runs the program **inheriting the TTY** (stdin/stdout/stderr) and waits;
4. goes back to raw mode and the alternate screen, clears and redraws everything, and resumes the keyboard.

Meanwhile the collectors keep measuring in the background (nothing is drawn). If the program
does not exist, fails (code ≠ 0) or `max_session_sec` expires, the dashboard returns and shows an
error notice in the bottom bar. Time spent in the view counts as activity (the
screensaver does not kick in on return). A Ctrl+C inside the view does not close the kiosk.

The registered keys appear in the bottom bar (if they fit) and in the help (`?`, ADDONS
section).

**Reserved keys** (of the core): `q Q c C s S k j a x p / ? + = - _ space 0-9 h l r R`,
`F1`, and all non-printable ones (Tab, Esc, Enter, arrows...). Ctrl/Alt + key never activate
a view.

Environment of a view: the data allowlist + `TERM`, `COLORTERM`, `NO_COLOR`, `HOME`,
`USER`, `LOGNAME` + `env:` + `SENTINUX_*`. `current_dir` = the addon's folder.

Notes for kmscon / physical kiosk: the TTY is the kiosk's. To play video on DRM it is advisable to
use another VT (`openvt`/`chvt`) and come back; **it is not yet verified under kmscon**. Ctrl+Z in
the view would also stop the kiosk (the terminal is in cooked mode): avoid it in the program.

## 6. Security

For **all** addons (including those in `addons.d/`):

- `env_clear()` + allowlist (§3); null stdin (data); `current_dir` = the addon's folder.
- Bounded stdout (`max_output_bytes`): it is read in chunks and if it goes over, it is cut and the
  addon is killed. stderr: 4 KiB are kept (the first line appears on the card if it fails).
- Per-addon timeout; when it expires the **entire process group** is killed (on Linux each addon,
  data or view, runs in its own group, so processes it launches in the background
  also die), and `kill_on_drop` in case the task is cancelled (configuration reload).
  A process that deliberately detaches (`setsid`, e.g. the child of `openvt -w`) escapes the
  group: the addon must wait for it or clean it up itself.
- **Resource limits** (Linux, manifest data addons): `RLIMIT_AS` = `max_memory_mb`
  (1024 MiB by default; a normal `python3` uses far less) and `RLIMIT_NPROC` = `max_procs`
  (no cap by default: it counts the processes of the whole uid, so it is only useful with a
  dedicated `run_as`). They are set in the child before the `exec`; if the addon exceeds them, it fails (malloc/fork
  return an error) and is shown as one more failure. `custom_addons` and legacy mode carry no
  limits. Without `systemd-run`/cgroups: there is no CPU limit.
- There are never two runs of the same addon at once, and at most `max_concurrency` in total.
- **Permissions** (Linux): the activation file, the activations directory, the catalog, the
  addon folder, its `addon.yaml` and its executable, and in legacy mode the `addons.d/` directory and
  each script, must belong to **root or the process user** and must **not** be writable by
  group or others. Otherwise they are rejected with a visible warning (being able to write there would be equivalent to
  running code as the kiosk). To fix: `chown root: <path> && chmod go-w <path>`.
- **`HOME` = state directory** for data addons: this way they do not read the dotfiles of the kiosk
  user (for example a `~/.netrc` with credentials that `curl` would use on its own) nor clutter /root.
- **`addons.run_as: <user>`** (Linux, optional): uid/gid of that user for all
  addons, **with its supplementary groups** (`initgroups`: a user in `video`/`render` can
  open `/dev/dri`). A specific addon can set a different
  user with `run_as:` in **its activation file**
  (`/etc/sentinux/addons.enabled.d/<id>.yaml`), which takes precedence over the global one; if that user does not
  exist only that addon refuses to start (with the reason on the card). It requires creating the
  user on the host:
  ```sh
  useradd --system --no-create-home --shell /usr/sbin/nologin sentinux-addon
  ```
  and Sentinux must run as root (if it runs neither as root nor as that user, it cannot switch user: the addon is not run and the warning is shown; `run_as` fails closed). If the user does not exist, **no addon is run** and a warning is shown. Note: credential
  files in root's mode 600 (e.g. `/etc/sentinux/adguard.env`) stop being
  readable: give them to the user's group (`chgrp sentinux-addon …; chmod 640 …`).
- The **agent** (`--agent`) only runs `kind: data` addons activated in `/etc/sentinux` or in
  `custom_addons`, **never** `addons.d/` or views; it runs them at an interval (never on
  HTTP request) and publishes the latest result in `/api/status`, optional field `addons`.

## 7. Addons on Remote Nodes

A node with `sentinux --agent` and data addons activated includes them in `/api/status`
(`"addons": [...]`, absent if there are none; it does not change `protocol`). The kiosk:

- sanitizes them (and accepts at most 16 per node) and shows them in the node view (ADDONS
  card below processes and containers);
- turns their alerts into kiosk alerts with id `addon_<node>_<id>_<key>` and title
  `[Node name] …`.

An old kiosk ignores the field; a new kiosk with an old agent simply sees no addons.

## 8. Complete Example

`addons/adguard/` in the repo:

```
addons/adguard/addon.yaml   (manifiesto, ver §2)
addons/adguard/run          (sh + python3; credenciales: $ADGUARD_ENV, $SENTINUX_CONFIG_DIR/adguard.env
                             o, por compatibilidad con el legado, /opt/sentinux/adguard.env)
```

Activating it by hand on a host:

```sh
sudo install -d -m 755 /etc/sentinux/addons.enabled.d
echo 'env: { ADGUARD_ENV: /etc/sentinux/adguard.env }' | sudo tee /etc/sentinux/addons.enabled.d/adguard.yaml
```

or with the deploy: add `adguard` to the host's `addons:` in `deploy/hosts.yaml`.

Test view: `addons/demo-vista/` (key `v`) shows the environment and waits for a key.

Testing a data addon by hand, with the same minimal environment:

```sh
cd /opt/sentinux/addons/adguard
env -i PATH=/usr/bin:/bin SENTINUX_API=1 SENTINUX_ADDON_ID=adguard ./run | python3 -m json.tool
```

## 9. Legacy Mode (`addons.d/`, api 0) and Compatibility

It keeps working so as not to break existing installations, with these rules (**breaking
change**, see CHANGELOG):

- Only files with the **execute bit** (`chmod +x`) are run. Removing the bit is the way
  to disable a script (a warning is noted in the log).
- Hidden files (`.x`), copies (`x~`) and the extensions `.bak .md .env .json .yaml .yml
  .txt .conf .old .orig .swp .tmp .disabled .dist .rej .log` and `*.dpkg-*` are ignored.
- Permissions as in §6; deterministic order by id; id = name up to the first dot, in
  lowercase.
- Timeout 2 s, output 16 KiB, interval `update_interval_sec`, clean environment (§3).
- The payload is interpreted with contract v1 (so `id` is no longer mandatory and `alerts[]`
  works: `ejemplo_ups.sh` and the alerts of `bateria.sh` work again).

### Migrating a Legacy Script to a Manifest

The steps are the same for any host that has loose scripts in `addons.d/`:

1. Create `addons/<id>/` with the script as `run` (`chmod +x`) and an `addon.yaml` (`api: 1`,
   `command: ["./run"]`, the `interval_sec` it needs, `env:` for whatever it read from the environment).
2. Remove the manual cache/`flock` if they only served to avoid running every 10 s: now the
   interval is per addon and two runs never overlap. Save state in
   `$SENTINUX_STATE_DIR`.
3. Move the credentials out of the script into a host file in `/etc/sentinux/` and pass it through
   `env:` in the activation.
4. Activate it (`hosts.yaml` or `/etc/sentinux/addons.enabled.d/<id>.yaml`) and delete the script from
   `addons.d/` (while it exists, it is overridden with a warning).

**Already migrated in the repo:** `adguard` and `respaldo-nube` (from the example scripts
`addons.d/adguard.sh` and `addons.d/respaldo-nube.sh`). The legacy id is the file name up to
the first dot, so it matches the manifest's and v1 **overrides** the legacy one (warning in the
log, no red row). Differences compared to the legacy ones:

| | legacy | v1 |
|---|---|---|
| adguard: cache | `/run/sentinux-adguard.json` 60 s | none: `interval_sec: 60` |
| adguard: credentials | `/opt/sentinux/adguard.env` | `$ADGUARD_ENV` > `$SENTINUX_CONFIG_DIR/adguard.env` > `/opt/sentinux/adguard.env` |
| adguard: failure | exit 3 (do not cache) + `alert` | exit 0 + `alerts[]` with `key: caido`; HTTP timeout 2 s |
| respaldo-nube: cache and lock | `/run/sentinux-respaldo-nube.{json,lock}` | `$SENTINUX_STATE_DIR/respaldo-nube.{json,lock}` |
| respaldo-nube: source | fixed `/mnt/almacen/medios/.sentinux/respaldo-nube.json` | same, or `$RESPALDO_NUBE_SRC` |
| respaldo-nube: stale data warning | `alert` without a key | `alerts[]` with `key: sin_datos` |
| both | run every 10 s (no interval of their own) | `interval_sec` 60 / 30, `timeout_ms` 5000, `api: 1` |

After activating v1 (`addons: [adguard, respaldo-nube]` in `hosts.yaml` for that host) it is enough to delete the
`.sh` files from `addons.d/` (and `/opt/sentinux/adguard.env` can be moved to `/etc/sentinux/`).

## 10. Repo Addons (`addons/` catalog)

| id | kind | purpose | host(s) | requires | configuration |
|---|---|---|---|---|---|
| `adguard` | data | AdGuard Home DNS queries and blocks | nodo1 | `python3` | `adguard.env` (§8) |
| `respaldo-nube` | data | summary of the encrypted backup to Google Drive (reads nodo3's JSON over NFS) | nodo1 | `flock`, `timeout` | `RESPALDO_NUBE_SRC` |
| `restic` | data | status of nodo3's backups (systemd timers and services) | nodo3 | `python3`, `systemctl` | `RESTIC_*` |
| `smart` | data | SMART health per disk and usage of the storage branches | nodo3 (and any) | `python3`, `smartctl` (smartmontools), root | `SMART_*` |
| `galeria` | view (key `g`) | image/video browser that plays with `mpv` on DRM | nodo2 | `mpv`, `openvt` (`kbd`), opt. `chafa`, `ffprobe` | `/etc/sentinux/galeria.yaml` |
| `demo-vista` | view (key `v`) | test of "yielding the screen" | any | `bash`, `stty` | |

**Activate on each host** (by hand or with `addons:` in `deploy/hosts.yaml`, which creates the activation
marked `# gestionado-por: sentinux-deploy`):

```sh
sudo install -d -m 755 /etc/sentinux/addons.enabled.d
sudo touch /etc/sentinux/addons.enabled.d/<id>.yaml      # nodo1: adguard, respaldo-nube
                                                          # nodo3: restic, smart
                                                          # nodo2: galeria
```

The instructions for each one are in `addons/<id>/README.md`. With the agent (nodo3, nodo2,
nodo4) only the data addons run; views exist only in the kiosk.
