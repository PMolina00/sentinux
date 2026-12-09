#!/usr/bin/env bash
# Test of sentinux-install in a simulated environment (no root, no /opt, no systemd).
# Usage: deploy/test-install.sh [real_sentinux_binary]
set -euo pipefail
AQUI=$(cd "$(dirname "$0")" && pwd)
INST=$AQUI/sentinux-install
W=$(mktemp -d "${TMPDIR:-/tmp}/sx-test.XXXXXX")
trap 'kill $(jobs -p) 2> /dev/null || true; rm -rf "$W"' EXIT
export SENTINUX_ROOT=$W/opt SENTINUX_ETC=$W/etc SENTINUX_DRY_SYSTEMD=1 \
    SENTINUX_UNITDIR=$W/units SENTINUX_ETCROOT=$W/etcroot \
    SENTINUX_ROLES="agent kiosk" SENTINUX_HEALTH_SECS=3 SENTINUX_HEALTH_TICK=0 SENTINUX_ARCH=x86_64
mkdir -p "$W/etc" "$W/units" "$W/etcroot"
REPO=$(cd "$AQUI/.." && pwd)
pass=0
ok() { pass=$((pass + 1)); echo "ok  - $1"; }
falla() { echo "FAIL - $1"; exit 1; }
espera_fallo() { local d=$1; shift; if "$@" > "$W/out" 2>&1; then falla "$d (should have failed)"; else ok "$d"; fi; }

fake() { # fake <dir> <version> : fake binary (script) that answers --version
    mkdir -p "$1"
    printf '#!/bin/sh\n[ "$1" = "--version" ] && echo "sentinux v%s"\nexit 0\n' "$2" > "$1/sentinux"
    chmod +x "$1/sentinux"
}
TMPFILES_CONOCIDO='d /run/sentinux/addons 0755 root root -'
paquete() { # paquete <dir> <commit> <output.tgz> [unit variant]
    local d=$1 c=$2 var=${4:-v1}
    mkdir -p "$d/addons/adguard" "$d/addons/galeria"
    mkdir -p "$d/units/sentinux-agent.service.d" "$d/hosts/nodo2/etc/sentinux" "$d/hosts/nodo4/units/sentinux-agent.service.d"
    printf '[Service]\nExecStart=/opt/sentinux/sentinux --agent\n' > "$d/units/sentinux-agent.service"
    printf '[Service]\nMemoryMax=%s\n' "$var" > "$d/units/sentinux-agent.service.d/hardening.conf"
    printf '[Unit]\nAfter=wg-quick@wg0.service\n' > "$d/hosts/nodo4/units/sentinux-agent.service.d/10-wireguard.conf"
    printf '# gestionado-por: sentinux-deploy\nvo: sdl\n' > "$d/hosts/nodo2/etc/sentinux/galeria.yaml"
    printf '/etc/tmpfiles.d/sentinux-galeria.conf sha256:%s\n/etc/otro-con-marca.conf\n/etc/otro-sin-marca.conf\n' \
        "$(printf '%s\n' "$TMPFILES_CONOCIDO" | sha256sum | cut -d' ' -f1)" > "$d/hosts/nodo2/retirar"
    printf 'hosts:\n' > "$d/hosts.yaml"
    printf 'id: adguard\nrequires: { bins: [sh, no_existe_xyz] }\n' > "$d/addons/adguard/addon.yaml"
    printf 'id: galeria\nrequires:\n  bins:\n    - sh\n  apt: [mpv, kbd]\n' > "$d/addons/galeria/addon.yaml"
    printf '#!/bin/sh\necho {}\n' > "$d/addons/adguard/run"; chmod +x "$d/addons/adguard/run"
    {
        printf 'sentinux-manifest 1\ncommit=%s\nversion=0.2.1\narch=x86_64\n\n' "$c"
        (cd "$d" && find sentinux addons units hosts hosts.yaml -type f | LC_ALL=C sort | xargs sha256sum | sed 's/ \*/  /')
    } > "$d/MANIFEST"
    # Built with umask 002 (like a checkout on Ubuntu): the package ships 775 directories
    (umask 002; cd "$d" && chmod -R g+w addons && tar czf "$3" MANIFEST sentinux addons units hosts hosts.yaml)
}
sin_go_w() { # sin_go_w <dir> : nothing writable by group or others
    [ -z "$(find "$1" -perm /022 -print -quit)" ]
}
inst() { # inst <tgz> <commit> [extra...]
    local f=$1 c=$2; shift 2
    "$INST" instalar "$(sha256sum "$f" | cut -d' ' -f1)" "$c" --host nodo2 "$@" < "$f"
}

C1=aaaaaaaaaaaa1111111111111111111111111111
C2=bbbbbbbbbbbb2222222222222222222222222222
C3=cccccccccccc3333333333333333333333333333

fake "$W/p1" 0.2.1+aaaaaaaaaaaa; paquete "$W/p1" $C1 "$W/p1.tgz"
fake "$W/p2" 0.2.1+bbbbbbbbbbbb; paquete "$W/p2" $C2 "$W/p2.tgz" v2
fake "$W/p3" 0.2.1+cccccccccccc; paquete "$W/p3" $C3 "$W/p3.tgz" v3

# 1. strict argument validation
espera_fallo "malformed sha" "$INST" instalar XYZ $C1 < /dev/null
espera_fallo "uppercase sha" "$INST" instalar "$(printf 'A%.0s' $(seq 64))" $C1 < /dev/null
espera_fallo "short commit" "$INST" instalar "$(printf 'a%.0s' $(seq 64))" abc123 < /dev/null
espera_fallo "commit with injection" "$INST" --ssh "instalar $(printf 'a%.0s' $(seq 64)) abc1234;ls" < /dev/null
espera_fallo "ssh with \$()" "$INST" --ssh 'estado $(id)'
espera_fallo "unknown subcommand" "$INST" borrar-todo
espera_fallo "invalid addon id" "$INST" addons-sync '../etc'

# 2. wrong sha
espera_fallo "sha256 mismatch" "$INST" instalar "$(printf 'a%.0s' $(seq 64))" $C1 < "$W/p1.tgz"

# 3. first installation
inst "$W/p1.tgz" $C1 2> "$W/err" || { cat "$W/err"; falla "installation 1"; }
[ "$(sed -n 's/^commit=//p' "$SENTINUX_ROOT/VERSION")" = $C1 ] && ok "VERSION written" || falla "VERSION"
[ -x "$SENTINUX_ROOT/addons/adguard/run" ] && ok "addons installed with the execute bit" || falla "addons"
sin_go_w "$SENTINUX_ROOT/addons" && ok "addons not writable by group/others (package built with umask 002)" || { find "$SENTINUX_ROOT/addons" -perm /022 -ls; falla "addon permissions"; }
grep -q 'DRY.*restart sentinux-agent' "$W/err" && grep -q 'DRY.*restart kmsconvt@tty1' "$W/err" && ok "restarts agent and kiosk" || falla "restart"

U=$SENTINUX_UNITDIR
[ -f "$U/sentinux-agent.service" ] && [ -f "$U/sentinux-agent.service.d/hardening.conf" ] && ok "unit and drop-in installed (agent role)" || falla "units not installed"
grep -q 'DRY.*daemon-reload' "$W/err" && ok "daemon-reload after installing units" || falla "no daemon-reload"
[ ! -e "$U/sentinux-agent.service.d/10-wireguard.conf" ] && ok "the nodo4 drop-in is not installed on nodo2" || falla "drop-in from another host"
[ -f "$SENTINUX_ROOT/hosts/nodo2/etc/sentinux/galeria.yaml" ] && [ -f "$SENTINUX_ROOT/hosts.yaml" ] && ok "hosts/ and hosts.yaml installed from the package" || falla "hosts/"

# 4. second install: keeps the previous one (with its units)
inst "$W/p2.tgz" $C2 2> "$W/err" || { cat "$W/err"; falla "installation 2"; }
[ -x "$SENTINUX_ROOT/releases/aaaaaaaaaaaa/sentinux" ] && ok "previous version kept in releases/<commit>" || falla "release"
grep -q 'MemoryMax=v1' "$SENTINUX_ROOT/releases/aaaaaaaaaaaa/units/sentinux-agent.service.d/hardening.conf" && ok "the previous units travel with the previous release" || falla "units in the release"
grep -q 'MemoryMax=v2' "$U/sentinux-agent.service.d/hardening.conf" && grep -q 'unit installed/updated: sentinux-agent.service.d/hardening.conf' "$W/err" \
    && ok "only the unit that changes is reinstalled" || falla "unit update"
! grep -q 'unit installed/updated: sentinux-agent.service$' "$W/err" && ok "the identical unit is left alone" || falla "reinstalled an identical unit"

# 5. health fails -> automatic rollback
if SENTINUX_DRY_HEALTH=fail inst "$W/p3.tgz" $C3 2> "$W/err"; then falla "health should have failed"; fi
grep -q ROLLBACK "$W/err" && ok "rollback executed" || falla "no rollback"
[ "$(sed -n 's/^commit=//p' "$SENTINUX_ROOT/VERSION")" = $C2 ] && ok "after the rollback the previous commit is active" || falla "VERSION after rollback"
grep -q 'MemoryMax=v2' "$U/sentinux-agent.service.d/hardening.conf" && ok "the rollback also restores the previous unit" || falla "unit after rollback"

# 5b. systemctl restart fails -> no abort from set -e: health check and rollback
if SENTINUX_DRY_RESTART_FAIL=1 SENTINUX_DRY_HEALTH=fail inst "$W/p3.tgz" $C3 2> "$W/err"; then falla "failed restart: should have returned an error"; fi
grep -q 'restart of .* failed' "$W/err" && grep -q ROLLBACK "$W/err" && ok "failed restart -> rollback (no abort from set -e)" || { cat "$W/err"; falla "failed restart without rollback"; }
[ "$(sed -n 's/^commit=//p' "$SENTINUX_ROOT/VERSION")" = $C2 ] && grep -q 'MemoryMax=v2' "$U/sentinux-agent.service.d/hardening.conf" && ok "after the restart rollback, previous binary and unit" || falla "state after restart rollback"

# 6. tampered manifest
cp -r "$W/p3" "$W/p3x"; echo malo >> "$W/p3x/addons/adguard/run"
(cd "$W/p3x" && tar czf "$W/p3x.tgz" MANIFEST sentinux addons units hosts hosts.yaml)
espera_fallo "file altered relative to MANIFEST" inst "$W/p3x.tgz" $C3
cp -r "$W/p3" "$W/p3y"; echo extra > "$W/p3y/addons/adguard/extra"
(cd "$W/p3y" && tar czf "$W/p3y.tgz" MANIFEST sentinux addons units hosts hosts.yaml)
espera_fallo "extra file outside MANIFEST" inst "$W/p3y.tgz" $C3
espera_fallo "different MANIFEST commit" inst "$W/p3.tgz" 1234567890ab
# symlink and absolute path
mkdir -p "$W/ln" && ln -s /etc/passwd "$W/ln/sentinux" && (cd "$W/ln" && tar czf "$W/ln.tgz" sentinux)
espera_fallo "tarball with symlink" inst "$W/ln.tgz" $C3
(cd "$W" && tar czf "$W/abs.tgz" --transform 's|^p3/MANIFEST|/tmp/x|' p3/MANIFEST 2> /dev/null) || true
[ ! -f "$W/abs.tgz" ] || espera_fallo "absolute path" inst "$W/abs.tgz" $C3

# 7. revert (round trip)
"$INST" revertir 2> "$W/err" || { cat "$W/err"; falla "revert"; }
[ "$(sed -n 's/^commit=//p' "$SENTINUX_ROOT/VERSION")" = $C1 ] && ok "revert -> C1" || falla "revert"
sin_go_w "$SENTINUX_ROOT/addons" && ok "addons not group/other-writable after revert" || falla "permissions after revert"
"$INST" revertir 2> /dev/null
[ "$(sed -n 's/^commit=//p' "$SENTINUX_ROOT/VERSION")" = $C2 ] && ok "revert again -> C2" || falla "revert round trip"

# 8. retention
inst "$W/p3.tgz" $C3 2> /dev/null; inst "$W/p1.tgz" $C1 2> /dev/null; inst "$W/p2.tgz" $C2 2> /dev/null; inst "$W/p3.tgz" $C3 2> /dev/null
n=$(ls "$SENTINUX_ROOT/releases" | wc -l)
[ "$n" -le 3 ] && ok "retention: $n releases (<=3)" || falla "retention $n"
"$INST" limpiar 2> /dev/null && ok "limpiar"

# 9. addons-sync: only touches what is managed
mkdir -p "$W/etc/addons.enabled.d"
printf 'enabled: true\n# by hand\n' > "$W/etc/addons.enabled.d/manual.yaml"
(umask 002; "$INST" addons-sync adguard,galeria) 2> "$W/err" || { cat "$W/err"; falla "addons-sync"; }
[ "$(stat -c %a "$W/etc/addons.enabled.d/adguard.yaml")" = 644 ] && ok "activation is 0644 even with umask 002" || falla "activation mode"
[ -f "$W/etc/addons.enabled.d/adguard.yaml" ] && head -n1 "$W/etc/addons.enabled.d/adguard.yaml" | grep -q 'gestionado-por' && ok "managed activation created" || falla "activation"
"$INST" addons-sync galeria 2> /dev/null
[ ! -e "$W/etc/addons.enabled.d/adguard.yaml" ] && [ -f "$W/etc/addons.enabled.d/galeria.yaml" ] && ok "disables only the surplus managed one" || falla "disable"
"$INST" addons-sync - 2> /dev/null
[ -f "$W/etc/addons.enabled.d/manual.yaml" ] && [ ! -e "$W/etc/addons.enabled.d/galeria.yaml" ] && ok "the manual activation survives" || falla "manual"
"$INST" addons-sync adguard 2> "$W/err"
grep -q 'no_existe_xyz' "$W/err" && ok "warns about missing dependencies" || falla "deps warning"
espera_fallo "addons-sync with a nonexistent addon" "$INST" addons-sync fantasma
"$INST" addons-sync adguard,galeria --instalar-deps 2> "$W/err" || true
! grep -q "'kbd' is not in the closed list" "$W/err" && ! grep -q "'mpv' is not in the closed list" "$W/err" \
    && ok "kbd and mpv are in the closed list of --instalar-deps" || { cat "$W/err"; falla "closed list"; }

# 10. status JSON
"$INST" addons-sync adguard 2> /dev/null
"$INST" estado > "$W/estado.json" 2> /dev/null
grep -q "\"commit\": \"$C3\"" "$W/estado.json" && grep -q '"id":"adguard","instalado":true,"activo":true,"gestionado":true,"deps_ok":false' "$W/estado.json" && ok "status JSON" || { cat "$W/estado.json"; falla "status"; }
if command -v python3 > /dev/null; then python3 -c 'import json,sys; json.load(open(sys.argv[1]))' "$W/estado.json" && ok "status is valid JSON"; fi

# 11. permissions
printf 'x\n' > "$SENTINUX_ROOT/config.yaml.bak-1"; chmod 644 "$SENTINUX_ROOT/config.yaml.bak-1"
espera_fallo "permisos detects 0644" "$INST" permisos
"$INST" permisos --corregir 2> /dev/null; [ "$(stat -c %a "$SENTINUX_ROOT/config.yaml.bak-1")" = 600 ] && ok "permisos --corregir" || falla "fix"


# 11b. health URL without depending on the environment
[ "$("$INST" salud-url 2> /dev/null)" = http://127.0.0.1:9095/health ] && ok "no config: default URL" || falla "default health URL"
printf 'agent:\n  enabled: true\n  bind_address: "10.0.0.4"   # wireguard\n  port: 9095\nother:\n  port: 1\n' > "$SENTINUX_ROOT/config.yaml"
chmod 600 "$SENTINUX_ROOT/config.yaml"
[ "$("$INST" salud-url 2> /dev/null)" = http://10.0.0.4:9095/health ] && ok "derived from agent.bind_address/port in config.yaml (nodo4)" || falla "bind"
printf 'agent:\n  bind_address: 0.0.0.0\n  port: 9100\n' > "$SENTINUX_ROOT/config.yaml"
[ "$("$INST" salud-url 2> /dev/null)" = http://127.0.0.1:9100/health ] && ok "bind 0.0.0.0 -> 127.0.0.1" || falla "0.0.0.0"
printf 'agent:\n  port: 9200\n' > "$SENTINUX_ROOT/config.yaml"
[ "$("$INST" salud-url 2> /dev/null)" = http://127.0.0.1:9200/health ] && ok "no bind_address -> 127.0.0.1" || falla "no bind"
printf 'http://10.0.0.4:9095/health\n' > "$W/etc/health-url"
[ "$("$INST" salud-url 2> /dev/null)" = http://10.0.0.4:9095/health ] && ok "/etc/sentinux/health-url wins over config.yaml" || falla "health-url"
[ "$(SENTINUX_HEALTH_URL=http://127.0.0.1:1/x "$INST" salud-url 2> /dev/null)" = http://127.0.0.1:1/x ] && ok "the environment variable wins over everything" || falla "env"
printf 'not a url\n' > "$W/etc/health-url"
[ "$("$INST" salud-url 2> /dev/null)" = http://127.0.0.1:9200/health ] && ok "an invalid health-url is ignored" || falla "invalid health-url"
rm -f "$W/etc/health-url" "$SENTINUX_ROOT/config.yaml"

# 11c. the history takes precedence over mtime when reverting
inst "$W/p1.tgz" $C1 2> /dev/null; inst "$W/p2.tgz" $C2 2> /dev/null; inst "$W/p3.tgz" $C3 2> /dev/null
touch -d '2001-01-01' "$SENTINUX_ROOT/releases/bbbbbbbbbbbb"; touch "$SENTINUX_ROOT/releases/aaaaaaaaaaaa"
"$INST" revertir 2> "$W/err" || { cat "$W/err"; falla "revert by history"; }
[ "$(sed -n 's/^commit=//p' "$SENTINUX_ROOT/VERSION")" = $C2 ] && ok "revert uses releases/.historial, not mtime" || falla "history vs mtime"
[ "$(tail -n1 "$SENTINUX_ROOT/releases/.historial")" = cccccccccccc ] && ok "the version that is left behind is the last in the history" || falla "history"

# 11d. fleet expected commit
"$INST" esperado $C3 2> /dev/null; [ "$(cat "$W/etc/commit-esperado")" = $C3 ] && ok "esperado writes commit-esperado" || falla "esperado"
espera_fallo "esperado rejects an invalid commit" "$INST" esperado 'zz;id'

# 11e. config-sync (only files with the marker; never overwrites those without it)
E=$SENTINUX_ETCROOT
"$INST" config-sync --host nodo2 2> "$W/err" || { cat "$W/err"; falla "config-sync"; }
grep -q 'vo: sdl' "$E/sentinux/galeria.yaml" && ok "installs the managed file if it does not exist" || falla "galeria.yaml not installed"
[ "$(stat -c %a "$E/sentinux/galeria.yaml")" = 644 ] && ok "mode 0644" || falla "file mode"
"$INST" config-sync --host nodo2 2> "$W/err"; grep -q 'galeria.yaml: up to date' "$W/err" && ok "idempotent" || falla "config-sync idempotent"
printf '# gestionado-por: sentinux-deploy\nvo: x11\n' > "$E/sentinux/galeria.yaml"
"$INST" config-sync --host nodo2 2> /dev/null; grep -q 'vo: sdl' "$E/sentinux/galeria.yaml" && ok "updates a file with the marker" || falla "update with marker"
printf 'roots: []\n' > "$E/sentinux/galeria.yaml"
"$INST" config-sync --host nodo2 2> "$W/err" || true
[ "$(cat "$E/sentinux/galeria.yaml")" = 'roots: []' ] && grep -q 'NO MARKER' "$W/err" && ok "does NOT overwrite a file without the marker and reports it" || falla "overwrote a file without the marker"
mkdir -p "$E/tmpfiles.d"
printf '%s\n' "$TMPFILES_CONOCIDO" > "$E/tmpfiles.d/sentinux-galeria.conf"
printf '# gestionado-por: sentinux-deploy\nx\n' > "$E/otro-con-marca.conf"
printf 'manual\n' > "$E/otro-sin-marca.conf"
"$INST" config-sync --host nodo2 2> "$W/err" || true
[ ! -e "$E/tmpfiles.d/sentinux-galeria.conf" ] && ok "removes the file whose content matches the known sha" || falla "did not remove the tmpfiles file"
[ ! -e "$E/otro-con-marca.conf" ] && ok "removes the one that carries the marker" || falla "did not remove the marked one"
[ "$(cat "$E/otro-sin-marca.conf")" = manual ] && grep -q 'has no marker and does not match' "$W/err" && ok "a file with no marker and no known hash only triggers a warning" || falla "removed one without a marker"
ret=$(find "$SENTINUX_ROOT/retirados" -name 'sentinux-galeria.conf.*' | head -n1)
[ -n "$ret" ] && [ "$(stat -c %a "$ret")" = 600 ] && ok "removed files are kept in retirados/ (0600)" || falla "copy of the removed file"
"$INST" config-sync --host nodo1 2> "$W/err" && grep -q 'nothing to do' "$W/err" && ok "host with no files in the package" || falla "host without files"
espera_fallo "config-sync without a valid host" "$INST" config-sync --host 'a;b'

# 11f. limpiar --heredados
R=$SENTINUX_ROOT
rm -f "$R"/config.yaml.bak* "$R"/sentinux-*
for n in sentinux-f421217 sentinux.bak-viejo; do printf '\177ELFxxxx' > "$R/$n"; chmod 755 "$R/$n"; done
printf 'script\n' > "$R/sentinux-script.sh"; printf 'secret\n' > "$R/sentinux-tokens.txt"; chmod 600 "$R/sentinux-tokens.txt"
for i in 1 2 3 4 5; do printf 'x\n' > "$R/config.yaml.bak-$i"; chmod 644 "$R/config.yaml.bak-$i"; touch -d "2020-01-0$i" "$R/config.yaml.bak-$i"; done
"$INST" limpiar --heredados 2> "$W/err" || true
[ -e "$R/sentinux-f421217" ] && [ -e "$R/config.yaml.bak-1" ] && grep -q 'Nothing was deleted' "$W/err" && ok "without --si it only lists" || { cat "$W/err"; falla "limpiar --heredados without --si"; }
espera_fallo "--si without --heredados" "$INST" limpiar --si
"$INST" limpiar --heredados --si 2> "$W/err" || { cat "$W/err"; falla "limpiar --heredados --si"; }
[ ! -e "$R/sentinux-f421217" ] && [ ! -e "$R/sentinux.bak-viejo" ] && [ -x "$R/sentinux" ] && ok "deletes the loose binaries but not the active one" || falla "legacy binaries"
[ -e "$R/sentinux-tokens.txt" ] && [ -e "$R/sentinux-script.sh" ] && ok "leaves tokens and non-ELF files alone" || falla "deleted too much"
[ ! -e "$R/config.yaml.bak-1" ] && [ ! -e "$R/config.yaml.bak-2" ] && [ -e "$R/config.yaml.bak-3" ] && [ -e "$R/config.yaml.bak-5" ] && ok "keeps the 3 newest .bak files" || falla ".bak retention"
[ "$(stat -c %a "$R/config.yaml.bak-5")" = 600 ] && ok "what remains is 0600" || falla ".bak permissions"
rm -f "$R"/config.yaml.bak* "$R/sentinux-script.sh" "$R/sentinux-tokens.txt"

# 11g. --sin-unidades does not touch the units; the nodo4 ones carry After=wg-quick
cp "$U/sentinux-agent.service.d/hardening.conf" "$W/h.antes"
# the MANIFEST no longer matches: rebuild the package
paquete "$W/p3" $C3 "$W/p3b.tgz" otro
inst "$W/p3b.tgz" $C3 --sin-unidades 2> "$W/err" || { cat "$W/err"; falla "install --sin-unidades"; }
cmp -s "$W/h.antes" "$U/sentinux-agent.service.d/hardening.conf" && ok "--sin-unidades does not modify the units" || falla "--sin-unidades touched units"
mkdir -p "$W/units-or"
SENTINUX_UNITDIR=$W/units-or SENTINUX_ROLES=agent "$INST" instalar "$(sha256sum "$W/p3b.tgz" | cut -d' ' -f1)" $C3 --host nodo4 < "$W/p3b.tgz" 2> "$W/err" \
    || { cat "$W/err"; falla "install as nodo4"; }
grep -q 'After=wg-quick@wg0.service' "$W/units-or/sentinux-agent.service.d/10-wireguard.conf" && ok "the nodo4-specific drop-in is installed on nodo4" || falla "nodo4 drop-in"

# 11h. a hand-made unit is saved and the rollback restores it
H2=$W/h2; mkdir -p "$H2/opt" "$H2/units"
printf '#!/bin/sh\n[ "$1" = "--version" ] && echo "sentinux v0.2.1+aaaaaaaaaaaa"\n' > "$H2/opt/sentinux"; chmod +x "$H2/opt/sentinux"
printf 'commit=%s\n' $C1 > "$H2/opt/VERSION"
printf '[Service]\n# by hand\n' > "$H2/units/sentinux-agent.service"
if SENTINUX_ROOT=$H2/opt SENTINUX_UNITDIR=$H2/units SENTINUX_ROLES=agent SENTINUX_DRY_HEALTH=fail inst "$W/p2.tgz" $C2 2> "$W/err"; then falla "health should have failed"; fi
grep -q '# by hand' "$H2/units/sentinux-agent.service" && [ ! -e "$H2/units/sentinux-agent.service.d/hardening.conf" ] \
    && ok "rollback restores the hand-made unit and removes the drop-in that did not exist" || { cat "$W/err"; falla "rollback of hand-made units"; }

# 11i. hosts.yaml: supported format and validation
DEP=$AQUI/sentinux-deploy
bash "$DEP" --validar-hosts "$AQUI/hosts.yaml" > /dev/null 2>&1 && ok "the repo's hosts.yaml is valid" || { bash "$DEP" --validar-hosts "$AQUI/hosts.yaml"; falla "repo hosts.yaml"; }
for h in nodo1 nodo2 nodo3 nodo4; do grep -q "^  $h:" "$AQUI/hosts.yaml" || falla "host $h missing from hosts.yaml"; done
ok "hosts.yaml has nodo1, nodo2, nodo3 and nodo4"
printf 'hosts:\n  a: { arch: x86_64, ssh: sx-a, color: rojo }\n' > "$W/h1.yaml"; espera_fallo "hosts.yaml: unsupported key" bash "$DEP" --validar-hosts "$W/h1.yaml"
printf 'hosts:\n  a: { arch: x86_64, ssh: sx-a }\n  a: { arch: x86_64, ssh: sx-b }\n' > "$W/h2.yaml"; espera_fallo "hosts.yaml: duplicate host" bash "$DEP" --validar-hosts "$W/h2.yaml"
printf 'hosts:\n  a:\n    arch: x86_64\n    ssh: sx-a\n' > "$W/h3.yaml"; espera_fallo "hosts.yaml: multi-line format" bash "$DEP" --validar-hosts "$W/h3.yaml"
printf 'hosts:\n  a: { arch: x86_64 }\n' > "$W/h4.yaml"; espera_fallo "hosts.yaml: missing ssh" bash "$DEP" --validar-hosts "$W/h4.yaml"
printf 'hosts:\n  a: { arch: "x86_64", ssh: sx-a }\n' > "$W/h5.yaml"; espera_fallo "hosts.yaml: quotes not supported" bash "$DEP" --validar-hosts "$W/h5.yaml"

# 11j. versioned units
HARD=$REPO/deploy/units/sentinux-agent.service.d/hardening.conf
n=0; while IFS= read -r l; do
    grep -qxF -- "$l" "$REPO/sentinux-agent.service" || falla "sentinux-agent.service does not contain: $l"
    n=$((n + 1))
done < <(grep -v '^[[:space:]]*#' "$HARD" | grep -v '^\[' | sed '/^$/d')
ok "sentinux-agent.service (install.sh) contains the $n lines of hardening.conf"
for k in RuntimeDirectory=sentinux RuntimeDirectoryPreserve=yes StateDirectory=sentinux; do grep -qx "$k" "$REPO/deploy/units/sentinux-agent.service" || falla "$k missing from the unit"; done
ok "base unit with RuntimeDirectory/RuntimeDirectoryPreserve/StateDirectory"
for k in ProtectKernelModules ProtectKernelLogs ProtectClock ProtectHostname RestrictNamespaces RestrictRealtime RestrictAddressFamilies SystemCallArchitectures SystemCallFilter MemoryMax TasksMax CapabilityBoundingSet ProtectKernelTunables ProtectControlGroups RestrictSUIDSGID LockPersonality NoNewPrivileges ProtectSystem ProtectHome PrivateTmp; do
    grep -q "^$k=" "$HARD" || falla "hardening.conf without $k"
done
! grep -q '^PrivateDevices' "$HARD" && ok "hardening.conf complete and without PrivateDevices (smartctl)" || falla "PrivateDevices present"
# per-host drop-ins that redefine hardening keys must sort AFTER hardening.conf
for f in "$REPO"/deploy/hosts/*/units/sentinux-agent.service.d/*.conf; do
    [ -f "$f" ] || continue
    b=$(basename "$f")
    for k in $(sed -n 's/^\([A-Za-z]*\)=.*/\1/p' "$f"); do
        if grep -q "^$k=" "$HARD" && ! [[ $b > hardening.conf ]]; then falla "$f redefines $k but is applied before hardening.conf"; fi
    done
done
ok "per-host drop-ins that override the hardening are applied afterwards"
if command -v systemd-analyze > /dev/null 2>&1; then
    V=$W/verify; mkdir -p "$V"
    cp -r "$REPO"/deploy/units/. "$V/"; rm -f "$V/.ejemplos"
    mkdir -p "$V/nodo4"; cp -r "$V/sentinux-agent.service" "$V/sentinux-agent.service.d" "$V/nodo4/"
    cp -r "$REPO"/deploy/hosts/nodo4/units/. "$V/nodo4/"
    mkdir -p "$V/nodo3"; cp -r "$V/sentinux-agent.service" "$V/sentinux-agent.service.d" "$V/nodo3/"
    cp -r "$REPO"/deploy/hosts/nodo3/units/. "$V/nodo3/"
    malo=0
    for u in "$V/sentinux-agent.service" "$V/nodo4/sentinux-agent.service" "$V/nodo3/sentinux-agent.service" "$V/sentinux-drift-check.service" "$V/sentinux-drift-check.timer" "$REPO/sentinux-agent.service"; do
        systemd-analyze verify --man=no "$u" > "$W/verify.out" 2>&1 || true
        # only our own output: verify also warns about unrelated system units
        if grep -E "sentinux|hardening\.conf|wireguard|recursos" "$W/verify.out" | grep -Ei "unknown (key|section|lvalue|assignment)|failed to parse|invalid|bad unit|syntax"; then malo=1; fi
    done
    [ $malo = 0 ] && ok "systemd-analyze verify: units and drop-ins without syntax errors" || falla "systemd-analyze verify"
else
    echo "skip - systemd-analyze is not available: units are not verified"
fi

# 11k. restart fails but the service responds -> warning, no rollback
SENTINUX_DRY_RESTART_FAIL=1 inst "$W/p2.tgz" $C2 2> "$W/err" || { cat "$W/err"; falla "failed restart but healthy"; }
grep -q 'WARNING: restart returned an error' "$W/err" && ! grep -q ROLLBACK "$W/err" && ok "failed restart but healthy service -> warns and continues" || falla "restart warning"

# 11l. sentinux-drift-check (nodes from hosts.yaml, agent down, different commit)
if command -v python3 > /dev/null 2>&1 && command -v curl > /dev/null 2>&1; then
    cat > "$W/srv.py" <<'PYEOF'
import http.server, sys
commit = sys.argv[1]
class H(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path == '/api/version' and commit != '-':
            b = ('{"protocol":1,"agent_version":"0.3.0+%s"}' % commit).encode()
        elif self.path == '/health':
            b = b'{"ok":true}'
        else:
            self.send_response(404); self.end_headers(); return
        self.send_response(200); self.send_header('Content-Type', 'application/json'); self.end_headers(); self.wfile.write(b)
    def log_message(self, *a): pass
s = http.server.HTTPServer(('127.0.0.1', 0), H)
print(s.server_address[1], flush=True)
s.serve_forever()
PYEOF
    for i in 1 2 3; do
        case $i in 1) cm=cccccccccccc ;; 2) cm=aaaaaaaaaaaa ;; 3) cm=- ;; esac
        python3 -I "$W/srv.py" $cm > "$W/port$i" &
    done
    for i in 1 2 3; do for _ in $(seq 50); do [ -s "$W/port$i" ] && break; sleep 0.1; done; done
    printf 'hosts:\n  n1: { arch: x86_64, ssh: s, roles: [agent] }\n  n2: { arch: x86_64, ssh: s, roles: [kiosk, agent] }\n  n3: { arch: x86_64, ssh: s, roles: [agent] }\n  n4: { arch: x86_64, ssh: s, roles: [agent] }\n  n5: { arch: x86_64, ssh: s, roles: [agent] }\n  k1: { arch: x86_64, ssh: s, roles: [kiosk] }\n' > "$W/dh.yaml"
    printf '# nodes\nn1 http://127.0.0.1:%s\nn2 http://127.0.0.1:%s\nn3 http://127.0.0.1:%s\nn4 http://127.0.0.1:1\nfantasma http://127.0.0.1:2\n' \
        "$(cat "$W/port1")" "$(cat "$W/port2")" "$(cat "$W/port3")" > "$W/dn"
    DC=$AQUI/sentinux-drift-check
    rc=0; "$DC" --nodos "$W/dn" --hosts-yaml "$W/dh.yaml" --salida "$W/drift.json" --esperado cccccccccccc 2> "$W/err" || rc=$?
    [ "$rc" = 3 ] && ok "drift-check exits with 3 when there is drift" || { cat "$W/err"; falla "drift-check exit code ($rc)"; }
    python3 -c 'import json,sys; json.load(open(sys.argv[1]))' "$W/drift.json" && ok "drift.json is valid JSON" || falla "drift.json"
    grep -q '"nombre":"n1","commit":"cccccccccccc","version":"0.3.0","estado":"ok"' "$W/drift.json" && ok "reads commit and version from /api/version" || { cat "$W/drift.json"; falla "n1"; }
    grep -q '"id":"drift-n2".*"title":"n2 out of date"' "$W/drift.json" && ok "detects a different commit" || falla "n2 out of date"
    grep -q '"nombre":"n3".*"estado":"vivo_sin_version"' "$W/drift.json" && ok "alive without /api/version" || falla "n3"
    grep -q '"title":"n4 not responding","body":"[^"]*","severity":"critical"' "$W/drift.json" && ok "detects a down agent" || falla "n4 down"
    grep -q '"nombre":"n5".*"estado":"sin_configurar"' "$W/drift.json" && ok "hosts.yaml host without a URL -> sin_configurar" || falla "n5"
    ! grep -q '"nombre":"k1"' "$W/drift.json" && ! grep -q 'fantasma' "$W/drift.json" && ok "hosts.yaml is the source (kiosk without agent and foreign nodes are not watched)" || falla "node source"
    printf 'n1 http://127.0.0.1:%s\n' "$(cat "$W/port1")" > "$W/dn1"
    rc=0; "$DC" --nodos "$W/dn1" --hosts-yaml "$W/no-existe.yaml" --salida "$W/drift1.json" --esperado cccccccccccc 2> /dev/null || rc=$?
    [ "$rc" = 0 ] && ok "no drift exits with 0 (and works without hosts.yaml)" || falla "drift-check without drift ($rc)"
    : > "$W/vacio"; rc=0; "$DC" --nodos "$W/vacio" --hosts-yaml "$W/no-existe.yaml" --salida "$W/drift2.json" 2> /dev/null || rc=$?
    [ "$rc" = 0 ] && python3 -c 'import json,sys; json.load(open(sys.argv[1]))' "$W/drift2.json" && ok "an empty node list does not break under set -u" || falla "empty nodes ($rc)"
    # ntfy debounce: notifies when the state changes, not on every pass, and notifies when everything is up to date again
    cat > "$W/ntfy.py" <<'PYEOF'
import http.server, sys
out = sys.argv[1]
class H(http.server.BaseHTTPRequestHandler):
    def do_POST(self):
        n = int(self.headers.get('Content-Length', 0)); b = self.rfile.read(n).decode()
        open(out, 'a').write(self.headers.get('Title', '') + '|' + b.replace('\n', ' ') + '\n')
        self.send_response(200); self.end_headers()
    def log_message(self, *a): pass
s = http.server.HTTPServer(('127.0.0.1', 0), H)
print(s.server_address[1], flush=True)
s.serve_forever()
PYEOF
    python3 -I "$W/ntfy.py" "$W/ntfy.log" > "$W/portn" &
    for _ in $(seq 50); do [ -s "$W/portn" ] && break; sleep 0.1; done
    NT=http://127.0.0.1:$(cat "$W/portn")/sentinux-test
    for _ in 1 2; do "$DC" --nodos "$W/dn" --hosts-yaml "$W/dh.yaml" --salida "$W/drift.json" --esperado cccccccccccc --ntfy "$NT" --estado-ntfy "$W/ntfy.estado" 2> /dev/null || true; done
    [ "$(wc -l < "$W/ntfy.log")" = 1 ] && grep -q 'drift or down agents|.*n4 not responding' "$W/ntfy.log" && ok "ntfy notifies only once while the state does not change" || { cat "$W/ntfy.log"; falla "ntfy debounce"; }
    "$DC" --nodos "$W/dn1" --hosts-yaml "$W/no-existe.yaml" --salida "$W/drift1.json" --esperado cccccccccccc --ntfy "$NT" --estado-ntfy "$W/ntfy.estado" || true
    [ "$(wc -l < "$W/ntfy.log")" = 2 ] && tail -n1 "$W/ntfy.log" | grep -q 'fleet up to date' && ok "ntfy notifies when everything is up to date again" || { cat "$W/ntfy.log"; falla "ntfy recovery"; }
    kill $(jobs -p) 2> /dev/null || true
else
    echo "skip - no python3/curl: sentinux-drift-check is not tested"
fi

# 12. real bare binary (if given)
if [ -n "${1:-}" ] && [ -x "$1" ]; then
    inst "$1" 0123456789abcdef0123456789abcdef01234567 2> "$W/err" || { cat "$W/err"; falla "bare binary"; }
    ok "real bare ELF binary installed"
    [ -d "$SENTINUX_ROOT/addons/adguard" ] && ok "the bare binary does not touch the addons" || falla "addons touched"
fi
echo "== $pass checks OK"
