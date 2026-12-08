# Deployment

**English** | [Español](despliegue.md)

Development note for anyone who maintains or uses Sentinux's deployment system (`deploy/`). It describes what is already implemented (items O1 to O10 and D1 to D8 of the deployment work): the server-side installer, deployment from the build machine, the package format, drift detection and unit hardening. At the end it lists the project's pending items and what has not yet been tested on real hosts. The runbook for installing the server side by hand is `deploy/INSTALAR-LADO-SERVIDOR.md`.

The examples use a fleet of four hosts: `nodo1` (main kiosk with a physical panel), `nodo2` (second kiosk, with the gallery), `nodo3` (storage server, agent only) and `nodo4` (remote cloud server, agent only, aarch64, over WireGuard). `build` is the machine you compile and deploy from.

## What is there

| File | Purpose |
|---|---|
| `build.rs`, `src/version.rs` | O2: `SENTINUX_GIT_COMMIT` (sha12) and `SENTINUX_BUILD_DATE`; `--version` = `0.3.0+<sha12>` |
| `Cargo.toml` `[profile.release]` | K10: `lto="thin"`, `codegen-units=1`, `strip=true`, `opt-level=3` |
| `rust-toolchain.toml`, `Cargo.lock` | O5: Rust 1.99.1 pinned (the one on the build machine) + musl targets; `Cargo.lock` is no longer ignored |
| `deploy/sentinux-install` | O1: server side (`/usr/local/sbin`, via forced command + `sudo -n`) |
| `deploy/sentinux-deploy` | O3: client side (runs on the build machine): compilation, tarball, canary, addons-sync, `--estado` with drift |
| `deploy/hosts.yaml` | O3: inventory without secrets (nodo1, nodo2, nodo3, nodo4) |
| `deploy/sudoers.d/sentinux-deploy`, `deploy/authorized_keys.example` | security templates |
| `deploy/kmscon-kiosk.conf`, `deploy/kiosk.sh` | unified kiosk (copy of what runs on `nodo2`) |
| `deploy/sentinux-drift-check` | O9/V1: drift and downed-agent warning for the feed (nodes from `hosts.yaml`) |
| `deploy/units/` | D3: units and drop-ins that the package installs (agent + full hardening); `.ejemplos` = not shipped |
| `deploy/hosts/<host>/{units,etc,retirar}` | D3/D6: units, `/etc` files and retirements specific to each host |
| `deploy/test-install.sh` | simulated tests for `sentinux-install`, `sentinux-deploy --validar-hosts` and `sentinux-drift-check` (100 checks) |
| `sentinux-agent.service` | the same unit in ONE file (for `install.sh`); `sentinux.service`: kiosk, moderate hardening (not deployed) |
| `install.sh`, `get-sentinux.sh` | O10: manual installation of one host (`get-sentinux.sh` downloads a release, verifies its sha256 and invokes `install.sh`); a fleet is deployed with `sentinux-deploy` |
| `.github/workflows/ci.yml` | `cargo deny`, gitleaks, DCO, musl x86_64+aarch64 build on tags |

## O2 Traceability

`build.rs` takes the commit from, in order: the `SENTINUX_GIT_COMMIT` environment variable (set by `sentinux-deploy`
because it compiles from a `git archive`, without `.git`), `git rev-parse HEAD`, or `"unknown"`. It only accepts 7-40 hex characters.
The date uses `SOURCE_DATE_EPOCH` if present (reproducible build), otherwise the clock; civil UTC calendar computed
without dependencies. `version::version_string()`, `version::GIT_COMMIT`, `version::BUILD_DATE` and `version::VERSION`
are the constants the protocol must read (`/api/version`).

## K10 Release profile (measured)

Measured on the build machine (aarch64, native `cargo build --release` compilation):

| | Size |
|---|---|
| Before (default profile) | 8,547,816 B |
| After (`lto=thin`, `codegen-units=1`, `strip`) | 4,921,648 B (-42 %) |
| musl aarch64 with the new profile (the one that is deployed) | 4,921,112 B |

`panic = "abort"` is not used: the kiosk catches panics from tokio tasks (`JoinError`) and the panic hook
restores the terminal; with `abort`, any panic in a collector would kill the whole kiosk and leave the TTY broken.
Build time on the build machine: ~1m15s per target (no cache). Runtime CPU/RAM usage was not measured.

## O5 Source of truth

- `Cargo.lock` removed from `.gitignore` (it was already tracked; this is an application). `sentinux-deploy` compiles with `--locked`.
- `rust-toolchain.toml`: `channel = "1.99.1"` (the `rustc` of the build machine), targets `x86_64/aarch64-unknown-linux-musl`.
  When compiling inside the tree, rustup automatically installs toolchain 1.99.1 (an effect of the rule).
- `.gitattributes` forces LF line endings on all text (if edited from Windows,
  a script with CRLF does not start on Linux).

## Artifact format (tarball)

`sentinux-<commit12>-<arch>.tar.gz` (gzip of a tar), top-level contents:

```
MANIFEST
sentinux                    binario musl estático
addons/<id>/addon.yaml      TODOS los addons v1, iguales en todos los hosts
addons/<id>/...             ejecutable(s) y datos del addon
```

Compiled addons: if `addons/<id>/` has a `Cargo.toml` (today only `galeria`), `sentinux-deploy` compiles it with
`--locked` (its `Cargo.lock` is in the repo) for each musl target with the same linkers as the core, in
`$CACHE/target-addon-<id>`, and the package contains only `addon.yaml`, `*.example.yaml`, `README.md` and the binary (name
= `name` from `[package]`, mode 0755); never `src/` or `Cargo.*`. The whole stage is produced without group/other write permission.
`sentinux-deploy --paquete x86_64[,aarch64]` only compiles and assembles the tarballs (no hosts, no key, no network).

In addition to the above, the package carries `units/` (from `deploy/units`, without what is listed in `deploy/units/.ejemplos`), `hosts/`
(all of `deploy/hosts`: `hosts/<host>/units/...`, `hosts/<host>/etc/...`, `hosts/<host>/retirar`) and `hosts.yaml` (the copy
read by `sentinux-drift-check`). `sentinux-install` installs them as follows: `units/` and `hosts/<host>/units/` to
`/etc/systemd/system` (see "Managed units"), `hosts/` to `/opt/sentinux/hosts/` and `hosts.yaml` to `/opt/sentinux/hosts.yaml`.

`MANIFEST` (UTF-8 text):

```
sentinux-manifest 1
commit=<7-40 hex>
version=0.3.0
arch=x86_64|aarch64
fecha=YYYY-MM-DD

<sha256>  sentinux
<sha256>  addons/adguard/addon.yaml
<sha256>  units/sentinux-agent.service
<sha256>  hosts/nodo2/etc/sentinux/galeria.yaml
<sha256>  hosts.yaml
...
```

Rules enforced by `sentinux-install` (everything else is rejected): exact first line; `key=value` keys
`[a-z_]+`; checksum lines `64hex␣␣path`; paths only `sentinux`, `hosts.yaml`, `addons/<id>/...`, `units/...` or `hosts/<host>/...` without `..`; the set of extracted
files must be **identical** to the listing (no extras, none missing); only files and directories (no symlinks or
devices); `commit` matches the requested one (first 7 hex); `arch` matches `uname -m`. The tarball is reproducible
(order, mtime=`SOURCE_DATE_EPOCH`, owner 0): the same commit gives the same sha256 (verified with two consecutive runs).

**Bare binary** (compatibility): if the artifact is an ELF, only the binary is installed; addons are not touched.
An artifact that is neither a tarball nor an ELF is rejected.

The minisign signature covers the whole artifact. It is passed as an argument (`--firma <base64 of the .minisig>`), not through stdin.
The server script only requires a signature if `/etc/sentinux/deploy.pub` exists (and then it **fails closed**: without minisign
or without a signature, it does not install).

## O1 `sentinux-install`

Subcommands: `estado`, `instalar <sha256> <commit> [--firma b64] [--instalar-deps] [--host id] [--sin-unidades]`,
`revertir [--sin-unidades]`, `limpiar [--heredados [--si]]`, `addons-sync <lista|-> [--instalar-deps]`,
`config-sync [--host id]`, `esperado <commit>`, `salud-url`, `permisos [--corregir]`.

Remote invocation: `command="sudo -n /usr/local/sbin/sentinux-install --ssh \"$SSH_ORIGINAL_COMMAND\""` in
`authorized_keys`. `sudo` does not preserve `SSH_ORIGINAL_COMMAND`, so the command is passed as ONE argument already quoted
by the login shell; `--ssh` validates it (only `A-Za-z0-9 ._,=+/@:-`, no `$`, `;`, quotes or backticks) and splits it with
`read -a` (no glob expansion). There is no `eval`. The sudoers rule allows the script with any argument, so the
validation is inside the script: **the script must be root:root 0755**.

Flow of `instalar`:
1. Validates arguments (sha256 = 64 lowercase hex; commit = 7-40 lowercase hex).
2. Takes a `flock` on `/opt/sentinux/.lock`; reads stdin into a tmp file in `/opt/sentinux` (limit 64 MiB).
3. Compares the artifact's sha256; verifies the signature if `/etc/sentinux/deploy.pub` exists.
4. Inspects/extracts/verifies against `MANIFEST`; smoke test `sentinux --version` of the **new** binary (wrong architecture
   or broken libc aborts before anything is touched).
5. Saves the current state as `releases/<previous_commit12>/` (binary + addons + VERSION + **the systemd units that this
   deployment is going to touch**, in `units/` and `units.ausentes`); if there was no VERSION, `sin-version-<sha12>`. Appends the name to
   `releases/.historial`.
6. Installs by `rename` (binary, then the `addons` directory; the latter is two renames with a window of microseconds
   without `addons/`), `hosts/` and `hosts.yaml`, writes `VERSION` (`commit`, binary `sha256`, `artefacto`, `version`, `arch`, `instalado`).
7. Units: compares (sha256) each unit/drop-in of the package with the installed one and writes only those that change;
   `daemon-reload` if there were changes. `--sin-unidades` skips this.
8. Restarts according to role (`sentinux-agent.service` and/or `kmsconvt@tty1.service` or `sentinux.service`). **A `restart` that
   fails does not abort** (otherwise `set -e` would leave the host half-done): it still goes through the health check and, if that fails, rollback.
9. Health check for 10 s (1 check/s) and requires 3 consecutive successes at the end (so a looping `Restart=always` does not pass):
   agent = unit active + `GET <health URL>` (200; 401/403 also count as alive); kiosk = unit active + process
   `/opt/sentinux/sentinux` without arguments. If it fails: **automatic rollback** to the saved release (binary, addons **and
   units**), `daemon-reload`, restart and a new check, exit 1.
10. Retention: the 3 most recent releases are kept.

**Health URL (D1).** Order: `$SENTINUX_HEALTH_URL` > `/etc/sentinux/health-url` (one line `http://host:port/path`) >
`agent.bind_address`/`agent.port` from `/opt/sentinux/config.yaml` (bind `0.0.0.0`, `::` or empty = `127.0.0.1`; it only understands
`agent:` as a block, with indented `bind_address:`/`port:`) > `http://127.0.0.1:9095/health`. On nodo4 the agent listens on
`10.0.0.4`, so there is no longer a false rollback without touching the environment. `sentinux-install salud-url` prints the one it would use.

**Release history (D5).** `releases/.historial` lists the names in installation order (the last line is the
most recent). `revertir` picks the most recent one in the history that is not the active one; retention and the `releases` field of `estado`
use the same order (releases with no entry, older than this feature, go after by mtime). A `cp -a` or a `touch` no longer matters.

`revertir` saves the current state as a release and applies the previous one (also restoring its units); running it twice returns
to the starting point.
`limpiar` applies retention, deletes temporary leftovers and **lists (without deleting)** the loose legacy copies.
`limpiar --heredados` (D8) lists what it would delete: the loose ELF binaries `/opt/sentinux/sentinux-*` and `sentinux.bak*` (never the
active one, nor `sentinux-tokens*`, nor anything that is not ELF) and the `config.yaml.bak*` except the 3 newest; **only with `--si`**
does it delete, and then it leaves `config.yaml*`/`*.env` at 0600 (`permisos --corregir`).

### Managed units (D3)

`deploy/units/` is the source: `sentinux-agent.service` (with `RuntimeDirectory=sentinux`, `RuntimeDirectoryPreserve=yes`,
`StateDirectory=sentinux`) and `sentinux-agent.service.d/hardening.conf`. Anything specific to a host goes in
`deploy/hosts/<host>/units/<same relative path>` (if the path matches, the host's file replaces the common one). Today:
`nodo4/.../10-wireguard.conf` (`After=`/`Wants=wg-quick@wg0.service`) and `nodo3/.../zz-recursos.conf` (`MemoryMax=768M`, not
measured, for restic; the `zz-` prefix is necessary: systemd applies drop-ins in alphabetical order and this one must come **after**
`hardening.conf`; a test checks it). The agent unit is only installed if the host has the `agent` role (or already had it).
Only `*.service`/`*.timer` and `*.service.d/*.conf` names are accepted. Anything not in the package is not touched (a unit
that you retire from the repo is not deleted on its own). `deploy/units/.ejemplos` lists what does NOT ship (today `sentinux-drift-check.{service,timer}`).

`hardening.conf`: what was already there by hand (`NoNewPrivileges`, `ProtectSystem=strict`, `ReadWritePaths=-/var/lib/sentinux`,
`ProtectHome=read-only`, `PrivateTmp`, `ProtectKernelTunables`, `ProtectControlGroups`, `RestrictSUIDSGID`, `LockPersonality`)
plus `ProtectKernelModules`, `ProtectKernelLogs`, `ProtectClock`, `ProtectHostname`, `RestrictNamespaces`, `RestrictRealtime`,
`RestrictAddressFamilies=AF_UNIX AF_INET AF_INET6 AF_NETLINK`, `SystemCallArchitectures=native`,
`SystemCallFilter=@system-service @setuid`, `MemoryMax=256M`, `TasksMax=256` and `CapabilityBoundingSet=CAP_DAC_READ_SEARCH
CAP_DAC_OVERRIDE CAP_SYS_PTRACE CAP_KILL CAP_SETUID CAP_SETGID CAP_SYS_RAWIO` (the justification for each one is commented in the
file). No `PrivateDevices` (smartctl) and no `CAP_NET_BIND_SERVICE` (the port is > 1024). `systemd-analyze security`
gives 3.4 OK. **Risks still to be tested on a real host**: NVMe through smartctl needs `CAP_SYS_ADMIN` (a host-specific drop-in);
`MemoryMax=256M` against restic (which is why nodo3 gets 768M); addons with `run_as` depend on `@setuid` + `CAP_SETUID/SETGID`.
The `sentinux-agent.service` in the root is the same thing in a single file for `install.sh` (a test checks that it contains the
drop-in's lines).

### Per-host files (`config-sync`, D6)

`sentinux-install config-sync --host <h>` (called by `sentinux-deploy` after `addons-sync`) copies
`/opt/sentinux/hosts/<h>/etc/<path>` to `/etc/<path>` **only if the destination does not exist or its first line is**
`# gestionado-por: sentinux-deploy`. A destination without the mark is never overwritten: it is reported as `SIN MARCA` ("no mark"; the exit code is 0). The
package file must carry the mark on its first line or it is rejected. `hosts/<h>/retirar` lists `/etc` paths to remove
(`<path> [sha256:<hash>]`): they are moved to `/opt/sentinux/retirados/` (0600) only if they carry the mark or their hash matches; otherwise it only
warns. Today: `nodo2/etc/sentinux/galeria.yaml` (with `vo: sdl`; the `--vo=sdl` options are no longer in `mpv_extra`) and retire
`/etc/tmpfiles.d/sentinux-galeria.conf` (hash `c813395f…`, the content that was on `nodo2`). **First time on nodo2**: the
manual `galeria.yaml` exists without the mark, so it is not touched; for the deploy to adopt it, move it
(`sudo mv /etc/sentinux/galeria.yaml /etc/sentinux/galeria.yaml.manual`) and run `sentinux-deploy --hosts nodo2`, or add the
mark by hand. The `/run/sentinux/addons/galeria.yaml` symlink that tmpfiles used to create survives until the next boot; it does no harm.

Roles: they are detected through systemd; they can be forced with `/etc/sentinux/roles` (words `agent`, `kiosk`).
With no detected role it installs but restarts nothing and runs no health check.

### Test variables

`SENTINUX_ROOT`, `SENTINUX_ETC`, `SENTINUX_UNITDIR` (`/etc/systemd/system`), `SENTINUX_ETCROOT` (`/etc`),
`SENTINUX_DRY_SYSTEMD=1` (does not run systemctl or apt; prints `[DRY] ...`),
`SENTINUX_ROLES`, `SENTINUX_DRY_UNITS`, `SENTINUX_DRY_HEALTH=ok|fail`, `SENTINUX_DRY_RESTART_FAIL=<n>` (the first n
`restart` calls fail), `SENTINUX_DRY_ENABLED`, `SENTINUX_HEALTH_SECS`, `SENTINUX_HEALTH_TICK`,
`SENTINUX_HEALTH_URL`, `SENTINUX_ARCH`, `SENTINUX_ALLOW_SCRIPT=1` (only with DRY, accepts a bare binary that is not an ELF).
With `DRY=1`, `PATH` is not forced and root is not required.

## Per-host addon activation (§7)

- The package installs all addons in `/opt/sentinux/addons/<id>/` (replaced entirely on each deployment).
- Activation lives in `/etc/sentinux/addons.enabled.d/<id>.yaml`. `addons-sync <list>` creates only the missing ones with
  this content and **never** overwrites an existing one:
  ```
  # gestionado-por: sentinux-deploy
  enabled: true
  ```
  The core treats the **existence** of the file as activation; `enabled: true` is informational and
  overrides can be added below it. For the deploy to stop managing one, remove the first line.
- It only deletes regular files (not symlinks) whose first line is exactly the mark and whose id is no longer in the list.
  Those created by hand are reported ("activación manual", i.e. manual activation) and not touched. An id with no folder in the package returns an error (exit 1).
- Dependencies: it reads `requires.bins` (and optionally `requires.apt`) from `addon.yaml` with an `awk` that understands
  `requires: { bins: [a, b] }`, `bins: [a, b]` and dash lists. It **only warns** if any are missing (`command -v`). With
  `--instalar-deps` it installs via apt, with `--no-install-recommends`, only the packages from `requires.apt` (or, if absent,
  the names in `requires.bins`) that are in the script's closed list `APT_PERMITIDOS=" curl mpv chafa jq kbd "`;
  others are reported and not installed. Extending the list = editing the script in the repo and reinstalling it (on purpose).
  Assumed contract with the addon system: I only use `id` (folder name), `requires.bins` and `requires.apt`.

## O3 `sentinux-deploy`

It replaces the previous script that was installed at `~/.local/bin/sentinux-deploy` on the build machine; it keeps `--ref`, `--hosts`, `--sin-tests`,
`--forzar`, `--estado`, `--revertir`, `--init`. What is new: it reads `deploy/hosts.yaml` **from the commit being deployed**
(`git show <ref>:deploy/hosts.yaml`; if it does not exist, the one next to the script), includes nodo2, per-host architecture,
exports `SENTINUX_GIT_COMMIT` and `SOURCE_DATE_EPOCH`, builds one tarball per architecture, deploys in canary order
(`canario:` in hosts.yaml or `--canario`; if the first host fails it does not continue, unless `--sin-canario`), runs `addons-sync`
on all selected hosts (including those that already had the commit: this is how it corrects drift), creates the local git tag
`deploy/<host>` for each successful host, `--firmar`, `--instalar-deps`, `--sin-addons`.

`--estado` prints a table and exits with **3 if there is drift**: commit different from the target (`--ref`, main by default),
no `VERSION`, extra active addons (marking the manual ones) or missing ones, missing dependencies of active addons and
`sentinux-agent` not `enabled` at boot (the `habilitadas` field of `estado`; only for hosts with the `agent` role).

After installing and `addons-sync`, it runs `config-sync --host <h>` on each host and, if everything went well, writes the commit to
nodo4 (`sentinux-install esperado <commit>` → `/etc/sentinux/commit-esperado`; host from `$SENTINUX_DRIFT_HOST`, `nodo4` by default). It passes
`--host <h>` to `instalar` (needed for the per-host drop-ins). New flags: `--sin-unidades`, `--sin-config`,
`--validar-hosts <file>`.

Parsing of `hosts.yaml`: `awk`, "one host per line in flow style" format. **It is now validated before use**
(`validar_hosts_yaml`, also `sentinux-deploy --validar-hosts deploy/hosts.yaml`): only `canario:`, `hosts:` and lines
`  nombre: { arch:, ssh:, roles:, addons: }` on ONE line; it rejects unknown keys, repeated keys, duplicate hosts,
missing `arch`/`ssh`, quotes and multi-line structures (with the line number) instead of silently losing hosts. It uses neither
`yq` nor python. The `estado` JSON is emitted in a fixed format (one key per line, one addon per line) so that it can be read with `sed`.

### Tested

With a fake `ssh` that redirects to `sentinux-install` in a temporary tree: real musl compilation
for aarch64 and x86_64, package, installation on a simulated host (`nodo4`), second run with no changes, `--estado` with drift on the other hosts,
x86_64 canary failing the smoke test on an aarch64 host and stopping the deployment. **Still to be tested** (not tested): real SSH, `ssh-agent`
with a passphrase, minisign signature, `--instalar-deps`, real systemd restart, the real forced command.

## O9/V1 Drift in the kiosk (`sentinux-drift-check`)

Designed for a timer on nodo4 (`deploy/units/sentinux-drift-check.{service,timer}`, every 10 min, example with sandbox; manual
installation, see the runbook). **The nodes come from `hosts.yaml`** (copy in `/opt/sentinux/hosts.yaml`, shipped in the package): the hosts with
the `agent` role. URLs and tokens do not go there (no private IPs or secrets): `/etc/sentinux/drift-nodos`, lines `name url [token_file]`.
An agent in `hosts.yaml` without a line shows up as `sin_configurar` (warning); a `drift-nodos` line that is not in `hosts.yaml` is ignored
with a warning (without `hosts.yaml`, all are used, the previous mode). It queries `GET /api/version` (if that fails, `GET /health` ⇒ `vivo_sin_version`) and
atomically writes `/var/lib/sentinux/drift.json`:

```json
{"version":1,"generated_at":"...","esperado":"<sha12>","nodos":[{"nombre":"nodo3","commit":"...","version":"0.3.0","estado":"ok"}],
 "notifications":[{"id":"drift-nodo3","time":"...","title":"nodo3 desfasado","body":"...","severity":"warning","source":"deploy"}]}
```

It detects: downed agent (`critical`), different commit (`warning`), node without a URL (`warning`) and node without `/api/version` (`info`). It exits with 3 if
there is anything other than `info`. The agent's JSON is read with `python3` (at any depth) or `jq`, and only if neither is present with
`sed`; empty lists do not break under `set -u` in old bash 4.x.
**Limit: "unit not `enabled`" CANNOT be known over HTTP** (an agent that is alive but has no `systemctl enable` responds the same). It is covered
by `sentinux-deploy --estado` over SSH (`habilitadas` in `sentinux-install estado`). If it is wanted in the feed, that datum would have to be added to
`/api/version` or to a file written by the deploy (backlog).

`notifications` has exactly the shape of `FeedNotification` (`src/models/feed.rs`), so **integrating it with
`build_feed.py`** amounts to: read `drift.json` if it exists and is recent (< 30 min) and add its `notifications` list to the feed's
before writing `feed.json`. This does not modify `nodo4` or `build_feed.py`.
Expected commit: `--esperado`, or `/etc/sentinux/commit-esperado` (**now written by `sentinux-deploy`** after an error-free deployment), or the
most frequent one among the nodes. Tested with toy HTTP servers (test-install.sh): up to date, drifted, without `/api/version`, down,
without URL, empty list.

## Preparing the build machine in 5 steps (D2)

Steps to get the build machine ready when its clone of the repository is out of date, has an old `sentinux-deploy`, or lacks the SSH alias of some host (for example `sx-nodo2`).
1. **Repo up to date**, without network access to GitHub: on the machine where the repository is, `git bundle create /tmp/sentinux.bundle --all` and
   `scp /tmp/sentinux.bundle build:/tmp/`; on the build machine
   `cd ~/proyectos/sentinux && git fetch /tmp/sentinux.bundle 'refs/heads/*:refs/remotes/bundle/*' && git checkout main && git merge --ff-only bundle/main`
   (or `git clone /tmp/sentinux.bundle ~/proyectos/sentinux` if it does not exist). Check `git log -1`.
2. **Install the repo's script** (not the old one): `install -m 0755 ~/proyectos/sentinux/deploy/sentinux-deploy ~/.local/bin/sentinux-deploy`
   (make sure `~/.local/bin` is in the `PATH` before any old copy; `type -a sentinux-deploy`).
3. **`sx-nodo2`** in the build machine's `~/.ssh/config`, copying the `sx-nodo3` block (same `ProxyJump`, `IdentityFile ~/.ssh/sentinux_deploy`,
   `IdentitiesOnly yes`, `User deploy`) and changing `Host sx-nodo2` and `HostName` to nodo2's IP. Check `ssh sx-nodo2 estado | head -3`.
4. **Key and tools**: `sentinux-deploy --init` if `~/.ssh/sentinux_deploy` does not exist; `cargo --version` (musl toolchain via
   `rust-toolchain.toml`) and `sentinux-deploy --validar-hosts ~/proyectos/sentinux/deploy/hosts.yaml`.
5. **Test without touching servers**: `sentinux-deploy --paquete x86_64,aarch64` (compiles and assembles the tarballs; prints the paths) and
   `sentinux-deploy --estado` (drift table over SSH; exits with 3 if there is drift; a host without `sentinux-install` shows up as SIN ACCESO, i.e. no access).

## Unit hardening

It now lives in `deploy/units/` (see "Managed units (D3)") and is installed by `sentinux-install`; the full table of directives and the
reasoning behind the capabilities are in `hardening.conf`. `sentinux.service` (standalone kiosk) keeps the previous moderate hardening
and is **not** deployed: on nodo1/nodo2 the kiosk runs through the `kmsconvt@tty1` drop-in (`deploy/kmscon-kiosk.conf`) and this hardening
does not cover it. `ProtectKernelTunables` was not added to the kiosk because it writes the brightness to `/sys/class/backlight`.

**Test first** (pending: none of this has been run on a real host): 1) nodo3 (agent only, canary); 2) nodo4; 3) nodo2 (agent + kiosk).
Look at `journalctl -u sentinux-agent -b` for `status=31/SYS` (blocked syscall), new "Permission denied" or OOM. If an addon
needs a filtered syscall, add a host drop-in with `SystemCallFilter=` or adjust the common one.

## Kiosk (`kmscon`)

`deploy/kmscon-kiosk.conf` and `deploy/kiosk.sh` are copies of what runs on `nodo2`. `nodo1` differs
in the path (`kmscon` without a path) and in two comment lines of `kiosk.sh`; the runbook explains how to make them match.

## CI

- Jobs with stable names (required checks on `main`): `fmt`, `clippy`, `tests` (core and `addons/galeria`, `--locked`,
  toolchain from `rust-toolchain.toml`), `scripts` (`bash -n`, `shellcheck -S warning`, `deploy/test-install.sh`),
  `cargo-deny` (advisories, licenses, bans, sources for both manifests; accepted advisories are ignored by id with a reason in
  `deny.toml`), `gitleaks` (secret scan of the history and the tree) and `dco` (pull requests only: `Signed-off-by` on every commit).
- `build-musl` (only `v*` tags): matrix x86_64 (`musl-gcc`) and aarch64 (`aarch64-linux-gnu-gcc` as linker/CC), with
  `SENTINUX_GIT_COMMIT=${{ github.sha }}`; generates `THIRD-PARTY-LICENSES.md` (`scripts/third-party-licenses.sh`, cargo-about), uploads artifacts `sentinux-linux-<arch>.tar.gz` (+ `.sha256`) and a `release` job publishes them.
- **Pending confirmation**: the cross-compilation of `ring` to aarch64 musl with
  Ubuntu's glibc gcc on a real tag; on the build machine it works because it compiles natively on aarch64. If it fails, use `cross` or `cargo-zigbuild`.
- The release bundle is the one for `install.sh` (manual installation), not the tarball with MANIFEST from `sentinux-deploy`.

## Tests performed

- `cargo test --release` and `cargo clippy --release` with no warnings, on Windows and on Linux (aarch64; the latter includes the `cfg(unix)` tests).
- `deploy/test-install.sh` (more than 100 checks; run on the build machine, aarch64, Ubuntu 24.04 with `systemd-analyze`; in Windows Git Bash they fail because of
  symlinks and modes; with an optional real ELF binary): argument validation and injection attempts, wrong
  sha, installation, release saving, automatic rollback on health failure, tampered MANIFEST/extra files/different commit/
  symlink/absolute path, rollback there and back, retention, addons-sync (managed vs manual), dependency warnings, valid state
  JSON (`python3 json.load`), `permisos`, bare binary.
- `bash -n` and `shellcheck -S warning` on every script (also in CI).

## Pending / ideas / debts discovered

- The server side is installed by hand following the runbook. A host without `sentinux-install` does not accept deployments with the current `sentinux-deploy`;
  the new `estado` returns JSON (the previous one returned `key=value`): replacing `~/.local/bin/sentinux-deploy` with the new one **and** installing
  `sentinux-install` on the host are a joint change. A new `sentinux-deploy` against a host without `sentinux-install` stops with a warning.
- Each host's SSH alias (for example `sx-nodo2`) must exist on the build machine (runbook, step 0.3). The `from=` IP in `authorized_keys` depends on each route.
- Rewriting the `addons/` directory is two renames (not fully atomic). An alternative is a symlink `addons -> releases/<commit>/addons`.
- `leer_clave` and `estado` run `sentinux --version` as root in `estado`; it is our binary, but it is worth knowing.
- A failure between the binary's `rename` and the restart (e.g. a full disk when writing `VERSION`) still aborts through `set -e` without
  rollback; only the restart and the health check are covered (D5). A general `trap ERR` would be more complete.
- Units removed from the repo are not deleted from the hosts; `hosts/` is replaced entirely but `config-sync` does not delete what it installed before.
- `config-sync` does not adopt a file without the mark even if the content is identical (first time on nodo2: see "Per-host files").
- The `deploy/<host>` tags are local to the build machine; they are not pushed.
- Token rotation and `LoadCredential=` are still not implemented (only the permissions runbook and `age`).
- On a Windows machine, `rust-toolchain.toml` makes rustup install 1.99.1 the first time (it takes a while; `RUSTUP_AUTO_INSTALL=0` avoids it).
- The `sentinux-install` warning about a different commit between the binary and the request only warns (an old binary without `+sha` is valid for compatibility).
