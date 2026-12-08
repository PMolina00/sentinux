# Installing the server side of the deployment (by hand, once per host)

**English** | [Español](INSTALAR-LADO-SERVIDOR.md)

This document is a runbook for whoever administers the Sentinux fleet of hosts. It describes a procedure that already exists and is implemented in `deploy/`, but that has to be run by hand once per host. The verifications on real hosts mentioned as pending remain pending for the project. The design of the deployment system is in `docs/dev/despliegue.en.md`.

The examples use a fleet of four hosts: `nodo1` (main kiosk with a physical panel), `nodo2` (second kiosk, with the gallery), `nodo3` (storage server, agent only) and `nodo4` (remote cloud server, agent only, aarch64, over WireGuard). `build` is the machine you compile and deploy from.

These steps are run by hand on each host (nodo1, nodo2, nodo3, nodo4). `sentinux-deploy` does none of this:
installing a script that runs as root and authorizing a key are security decisions
that must be manual and reviewed.

Recommended order: **nodo3** (agent only, it is the canary) -> nodo4 -> nodo2 -> nodo1 (main kiosk).

Conventions: `H` = host name. The deployment user may differ on each host; in the examples it is `deploy` on all of them unless another is indicated (for example, a cloud server may come with a different default user, such as `ubuntu`). All the commands "on the build machine" are run as the user that compiles and deploys (in the examples, `dev`).

## 0. Prerequisites

1. The repo is in `~/proyectos/sentinux` on the build machine, with this tree (branch `main`) already merged and the
   repo's `sentinux-deploy` installed in `~/.local/bin` (if not, follow "Preparing the build machine in 5 steps"
   in `docs/dev/despliegue.en.md`).
2. **nodo3 and nodo2 have `agent.api_token` configured** (an agent that exposes port 9095 outside
   loopback must require a token). Without that, do not continue: the deployment works, but the agent is left open.
3. SSH alias `sx-nodo2` in the build machine's `~/.ssh/config` (in the example, those of the other hosts already exist). Copy the
   `sx-nodo1` block and change the name and the IP:
   ```
   Host sx-nodo2
       HostName 100.64.0.10
       User deploy
       (resto igual que sx-nodo1: IdentityFile ~/.ssh/sentinux_deploy, IdentitiesOnly yes)
   ```
4. On the build machine, the deployment key (if it does not exist): `sentinux-deploy --init` (give it a passphrase).
   Note the public key: `cat ~/.ssh/sentinux_deploy.pub`.

## 1. Install `sentinux-install` and the sudo rule (on each host)

From the build machine, copy the files to the host (example with nodo3; replace `nodo3` with `H`):

```bash
cd ~/proyectos/sentinux/deploy
scp sentinux-install sudoers.d/sentinux-deploy nodo3:/tmp/
sha256sum sentinux-install        # anótalo para comprobar en el host
```

On the host (`ssh nodo3`):

```bash
# 1. El script: root:root, 0755, fuera del alcance del usuario de despliegue
sha256sum /tmp/sentinux-install   # debe ser IDÉNTICO al de la máquina de build
sudo install -o root -g root -m 0755 /tmp/sentinux-install /usr/local/sbin/sentinux-install

# 2. Directorios de configuración del host (el deploy NUNCA los borra)
sudo install -d -m 0755 /etc/sentinux /etc/sentinux/addons.enabled.d

# 3. sudoers: sustituye <USUARIO> y VALIDA antes de instalarlo
sed 's/<USUARIO>/deploy/' /tmp/sentinux-deploy > /tmp/sentinux-deploy.fix     # usa el usuario de despliegue de ESE host
sudo visudo -cf /tmp/sentinux-deploy.fix                                         # debe decir "parsed OK"
sudo install -o root -g root -m 0440 /tmp/sentinux-deploy.fix /etc/sudoers.d/sentinux-deploy
sudo -l | grep sentinux-install                                                  # debe listar la regla

# 4. Limpieza
rm /tmp/sentinux-install /tmp/sentinux-deploy /tmp/sentinux-deploy.fix
```

Local verification (as root, touching nothing): `sudo /usr/local/sbin/sentinux-install estado` prints a
JSON with an empty `commit` (there is no `VERSION` yet), the `sha256` of the current binary and the addons.

## 2. Authorize the key with a forced command (on each host)

Find out the IP the build machine connects from (as the server sees it): on the host,
`sudo journalctl -u ssh -n 30 | grep Accepted`. For nodo3 it is nodo1's LAN IP (it goes out through ProxyJump);
for nodo4 it is `127.0.0.1`.

```bash
cp ~/.ssh/authorized_keys ~/.ssh/authorized_keys.bak-$(date +%F)
nano ~/.ssh/authorized_keys
```

Add ONE new line based on `deploy/authorized_keys.example`, with your `<IP_ORIGEN>` (source IP) and the public key
from `~/.ssh/sentinux_deploy.pub`. The key will only be able to run `sentinux-install` (it gives no shell).

### Verification (from the build machine)

```bash
ssh sx-nodo3 estado                  # JSON del host
ssh sx-nodo3 'id'                    # debe responder "subcomando desconocido", NO uid=...
ssh sx-nodo3 'estado; id'            # "caracteres no permitidos"
ssh sx-nodo3                         # sin orden: "falta la orden" y termina (no abre shell)
```

## 3. Roles and health check (only if needed)

`sentinux-install` detects the role: `sentinux-agent.service` active or enabled = agent; the drop-in
`/etc/systemd/system/kmsconvt@tty1.service.d/sentinux-kiosk.conf` (or `sentinux.service`) = kiosk.
If detection gets it wrong on a host (for example, a kiosk that has the agent unit installed but switched off, such as `nodo1`),
force the roles:

```bash
echo "kiosk" | sudo tee /etc/sentinux/roles        # nodo1. nodo2: "kiosk agent". nodo3/nodo4: "agent"
```

Health check: for `agent`, `GET <health URL>` must answer (200, or 401/403 if it requires a token) and
stay up for at least 3 s within a 10 s window. The URL is resolved automatically, in this order:
`$SENTINUX_HEALTH_URL` > `/etc/sentinux/health-url` (one line) > `agent.bind_address`/`agent.port` from
`/opt/sentinux/config.yaml` (bind `0.0.0.0` or empty = `127.0.0.1`) > `http://127.0.0.1:9095/health`. On **nodo4**
(bind `10.0.0.4` over WireGuard) it is derived from `config.yaml`; check it with
`sudo /usr/local/sbin/sentinux-install salud-url` (it must say `http://10.0.0.4:9095/health`). If your config uses
another form, pin it: `echo http://10.0.0.4:9095/health | sudo tee /etc/sentinux/health-url`.
If the restart (`systemctl restart`) fails, the installer does not abort: it runs the health check and, if there is no response, rolls back; for `kiosk`, the unit active and the
`/opt/sentinux/sentinux` process alive. If it fails, the installer restores the previous version on its own.

## 4. Unify the kiosk (nodo1 and nodo2)

nodo2 already has the drop-in with `/usr/bin/kmscon`; nodo1 uses `kmscon` without a path. To make them match
(it restarts the kiosk screen for a few seconds):

```bash
# en nodo1
sudo cp /etc/systemd/system/kmsconvt@tty1.service.d/sentinux-kiosk.conf /root/sentinux-kiosk.conf.bak-$(date +%F)
sudo install -m 0644 /ruta/a/deploy/kmscon-kiosk.conf /etc/systemd/system/kmsconvt@tty1.service.d/sentinux-kiosk.conf
sudo install -m 0755 /ruta/a/deploy/kiosk.sh /opt/sentinux/kiosk.sh
sudo systemctl daemon-reload && sudo systemctl restart kmsconvt@tty1
```
Rollback: restore the `.bak` and repeat `daemon-reload` + `restart`.

## 5. First deployment

From the build machine (always canary first: nodo3):

```bash
sentinux-deploy --estado                       # ver la deriva inicial
sentinux-deploy --hosts nodo3                  # solo nodo3
ssh sx-nodo3 estado | head -8                  # commit = el desplegado
sentinux-deploy                                # el resto (nodo3 ya tiene el commit, se salta)
sentinux-deploy --estado                       # todo "OK"
```
Addons are activated with `addons-sync` according to `deploy/hosts.yaml`. If a host is missing binaries
(for example `mpv` on nodo2), the deploy WARNS; to install them from the closed apt list
(`curl mpv chafa jq kbd`): `sentinux-deploy --hosts nodo2 --instalar-deps`.

### Rolling back a deployment

```bash
sentinux-deploy --revertir nodo2               # o: ssh sx-nodo2 revertir
ssh sx-nodo2 estado | grep commit
```
`revertir` is reversible (run it again to go back and forth). The 3 most recent releases live in
`/opt/sentinux/releases/<commit>/`.

## 6. Remove everything from a host (full rollback)

```bash
# en el host
cp ~/.ssh/authorized_keys.bak-<fecha> ~/.ssh/authorized_keys     # o borrar la línea de sentinux-deploy
sudo rm /etc/sudoers.d/sentinux-deploy
sudo rm /usr/local/sbin/sentinux-install
# /etc/sentinux y /opt/sentinux se conservan; el binario actual sigue funcionando.
```

## 7. minisign signature of the binary (optional, recommended)

A stolen deployment key allows installing any binary as root. With a signature, the attacker also needs
the minisign key (kept separately, with a passphrase).

1. On the build machine: `minisign -G -p ~/.minisign/sentinux.pub -s ~/.minisign/sentinux.key` (install the `minisign`
   package first if you do not have it; on Debian/Ubuntu it is `apt install minisign`, **still to be verified on real hosts**).
2. On each host: install `minisign` and copy the public key: `sudo install -m 0644 sentinux.pub /etc/sentinux/deploy.pub`.
   From that moment `sentinux-install` **rejects** any artifact without a valid signature (it fails closed).
3. Deploy with `sentinux-deploy --firmar`.
Rollback: `sudo rm /etc/sentinux/deploy.pub`.

## 8. Secrets security (O4)

**Configuration backups with open permissions.** There may be `config.yaml.bak-*` files with mode 0644 (for example
on `nodo1`) that contain tokens:

```bash
sudo ls -l /opt/sentinux/config.yaml*          # busca modos distintos de -rw-------
sudo /usr/local/sbin/sentinux-install permisos             # solo informa
sudo /usr/local/sbin/sentinux-install permisos --corregir  # chmod 600 de config.yaml*, *.env, sentinux-tokens*
```
(Equivalent to `sudo chmod 600 /opt/sentinux/config.yaml.bak-*`.) Afterwards, check whether the old `.bak` files are
still needed; delete the ones that are not yourself (the installer never deletes files it does not manage). To find out whether a
backup contains a token WITHOUT printing it: `sudo grep -c -i token /opt/sentinux/config.yaml.bak-X`.
A token already exposed in a 0644 file on a single-user machine is low risk, but if the host has
more users, **rotate the tokens** (change `api_token` on the agent and on the kiosks that query it).

**Admin team tokens file (`sentinux-tokens.txt`).** Encrypt it with `age` (example on Windows):
```powershell
winget install FiloSottile.age
age -p -o sentinux-tokens.txt.age sentinux-tokens.txt     # pide una frase de paso
# comprobar que descifra, y solo entonces borrar el original de forma segura:
age -d sentinux-tokens.txt.age | more
Remove-Item sentinux-tokens.txt
```
Store the passphrase in your password manager, not next to the file.

## 9. Managed systemd units (agent hardening)

The package carries `units/` and `sentinux-install instalar` manages them: it compares (sha256) the package's unit and
drop-ins with those in `/etc/systemd/system`, writes only the ones that change, runs `daemon-reload` and restarts.
What was there by hand (`sentinux-agent.service` + `sentinux-agent.service.d/hardening.conf`, and on nodo4 the
`After=wg-quick@wg0.service`) is **replaced** by the repo's version (`deploy/units/` and `deploy/hosts/<host>/units/`);
the previous version is saved in `/opt/sentinux/releases/<previous commit>/units/` and **the rollback (automatic or `revertir`)
restores it**. To disable it for one run: `sentinux-deploy --sin-unidades` (or `instalar ... --sin-unidades`).

Before the first deployment with units, review the difference on each host (read only):

```bash
diff <(systemctl cat sentinux-agent.service) <(cat ~/proyectos/sentinux/deploy/units/sentinux-agent.service \
     ~/proyectos/sentinux/deploy/units/sentinux-agent.service.d/hardening.conf)   # en la máquina de build; orientativo
```

Test in this order and look at `journalctl -u sentinux-agent -b` for `status=31/SYS` (blocked syscall),
new "Permission denied" or OOM; the automatic rollback brings back the previous version if the agent does not end up healthy:

1. **nodo3** (agent only, canary): `sentinux-deploy --hosts nodo3`. It carries `MemoryMax=768M` for restic (an unmeasured estimate; it should be measured).
2. **nodo4**: besides the common part, the `10-wireguard.conf` drop-in (`After=`/`Wants=wg-quick@wg0.service`).
3. **nodo2**: agent + kiosk. The kiosk (`kmsconvt@tty1`) does NOT use this unit; only the agent gets hardened.
4. nodo1: the agent unit is only updated if it already exists on the host.

If an addon needs something that is blocked (e.g. smartctl on NVMe asks for `CAP_SYS_ADMIN`), create a host-specific drop-in in
`deploy/hosts/<host>/units/sentinux-agent.service.d/zz-*.conf` (the `zz-` prefix makes it apply after `hardening.conf`).

## 10. Per-host files (`config-sync`) and first time on nodo2

`sentinux-deploy` runs `config-sync` after installing: it copies `deploy/hosts/<host>/etc/...` to `/etc/...` **only if the destination
does not exist or its first line is `# gestionado-por: sentinux-deploy`**. It never overwrites a file without that mark (it reports it as
`SIN MARCA`, i.e. "no mark") and it retires (to `/opt/sentinux/retirados/`) what is listed in `deploy/hosts/<host>/retirar` only with a mark or a known hash.

On nodo2, `/etc/sentinux/galeria.yaml` and `/etc/tmpfiles.d/sentinux-galeria.conf` already exist by hand:
- The `tmpfiles` file is retired on its own (its sha256 is in `retirar`). The `d /run/sentinux/addons` is now covered by `RuntimeDirectory=sentinux`.
- `galeria.yaml` carries no mark: for the deploy to adopt it, move it first
  (`sudo mv /etc/sentinux/galeria.yaml /etc/sentinux/galeria.yaml.manual`) and run `sentinux-deploy --hosts nodo2`.
  The managed file uses `vo: sdl` (no longer `--vo=sdl` in `mpv_extra`). Rollback: put the `.manual` back in its place.

## 11. Clean up legacy leftovers

```bash
sudo /usr/local/sbin/sentinux-install limpiar --heredados        # solo lista lo que borraría
sudo /usr/local/sbin/sentinux-install limpiar --heredados --si   # borra y deja todo en 0600
```
It deletes the loose binaries `/opt/sentinux/sentinux-*` and `sentinux.bak*` (ELF only; never the active one or `sentinux-tokens*`) and
keeps the 3 newest `config.yaml.bak*`. Without `--si` it deletes nothing.

## 12. Drift monitoring on nodo4 (`sentinux-drift-check`)

`sentinux-deploy` already writes `/etc/sentinux/commit-esperado` on nodo4 after an error-free deployment. On nodo4:

```bash
sudo install -m 0755 deploy/sentinux-drift-check /usr/local/bin/sentinux-drift-check
sudo install -m 0644 deploy/units/sentinux-drift-check.service deploy/units/sentinux-drift-check.timer /etc/systemd/system/
sudo nano /etc/sentinux/drift-nodos     # una línea por agente: nombre url [fichero_token]  (los nombres = hosts.yaml)
sudo systemctl daemon-reload && sudo systemctl enable --now sentinux-drift-check.timer
sudo /usr/local/bin/sentinux-drift-check; echo $?; cat /var/lib/sentinux/drift.json
```
The nodes it monitors come from `/opt/sentinux/hosts.yaml` (hosts with the `agent` role). It detects a downed agent and a different commit;
"unit not `enabled`" cannot be known over HTTP: check it with `sentinux-deploy --estado` (it flags it as drift).
**ntfy notification** (optional): `echo http://192.0.2.17:8090/sentinux | sudo tee /etc/sentinux/drift-ntfy` (or `--ntfy <url>`). It only notifies when the set of problems (critical/warning) changes, and once on recovery; the last state is kept in `/var/lib/sentinux/drift-ntfy.estado`. It works the same installed on nodo1 (which reaches all 4 agents) as on nodo4.
Rollback: `sudo systemctl disable --now sentinux-drift-check.timer`.
