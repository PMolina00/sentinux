#!/usr/bin/env bash
# Prueba de sentinux-install en un entorno simulado (sin root, sin /opt, sin systemd).
# Uso: deploy/test-install.sh [binario_real_de_sentinux]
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
falla() { echo "FALLA - $1"; exit 1; }
espera_fallo() { local d=$1; shift; if "$@" > "$W/out" 2>&1; then falla "$d (debía fallar)"; else ok "$d"; fi; }

fake() { # fake <dir> <version> : binario falso (script) que responde --version
    mkdir -p "$1"
    printf '#!/bin/sh\n[ "$1" = "--version" ] && echo "sentinux v%s"\nexit 0\n' "$2" > "$1/sentinux"
    chmod +x "$1/sentinux"
}
TMPFILES_CONOCIDO='d /run/sentinux/addons 0755 root root -'
paquete() { # paquete <dir> <commit> <salida.tgz> [variante de la unidad]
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
    # Armado con umask 002 (como un checkout en Ubuntu): el paquete trae carpetas 775
    (umask 002; cd "$d" && chmod -R g+w addons && tar czf "$3" MANIFEST sentinux addons units hosts hosts.yaml)
}
sin_go_w() { # sin_go_w <dir> : nada escribible por grupo u otros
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

# 1. validación estricta de argumentos
espera_fallo "sha mal formado" "$INST" instalar XYZ $C1 < /dev/null
espera_fallo "sha en mayúsculas" "$INST" instalar "$(printf 'A%.0s' $(seq 64))" $C1 < /dev/null
espera_fallo "commit corto" "$INST" instalar "$(printf 'a%.0s' $(seq 64))" abc123 < /dev/null
espera_fallo "commit con inyección" "$INST" --ssh "instalar $(printf 'a%.0s' $(seq 64)) abc1234;ls" < /dev/null
espera_fallo "ssh con \$()" "$INST" --ssh 'estado $(id)'
espera_fallo "subcomando desconocido" "$INST" borrar-todo
espera_fallo "id de addon no válido" "$INST" addons-sync '../etc'

# 2. sha incorrecto
espera_fallo "sha256 no coincide" "$INST" instalar "$(printf 'a%.0s' $(seq 64))" $C1 < "$W/p1.tgz"

# 3. primera instalación
inst "$W/p1.tgz" $C1 2> "$W/err" || { cat "$W/err"; falla "instalación 1"; }
[ "$(sed -n 's/^commit=//p' "$SENTINUX_ROOT/VERSION")" = $C1 ] && ok "VERSION escrito" || falla "VERSION"
[ -x "$SENTINUX_ROOT/addons/adguard/run" ] && ok "addons instalados con bit de ejecución" || falla "addons"
sin_go_w "$SENTINUX_ROOT/addons" && ok "addons sin escritura de grupo/otros (paquete con umask 002)" || { find "$SENTINUX_ROOT/addons" -perm /022 -ls; falla "permisos de addons"; }
grep -q 'DRY.*restart sentinux-agent' "$W/err" && grep -q 'DRY.*restart kmsconvt@tty1' "$W/err" && ok "reinicia agente y kiosk" || falla "reinicio"

U=$SENTINUX_UNITDIR
[ -f "$U/sentinux-agent.service" ] && [ -f "$U/sentinux-agent.service.d/hardening.conf" ] && ok "D3: unidad y drop-in instalados (rol agent)" || falla "unidades no instaladas"
grep -q 'DRY.*daemon-reload' "$W/err" && ok "D3: daemon-reload tras instalar unidades" || falla "sin daemon-reload"
[ ! -e "$U/sentinux-agent.service.d/10-wireguard.conf" ] && ok "D3: el drop-in de nodo4 no se instala en nodo2" || falla "drop-in de otro host"
[ -f "$SENTINUX_ROOT/hosts/nodo2/etc/sentinux/galeria.yaml" ] && [ -f "$SENTINUX_ROOT/hosts.yaml" ] && ok "hosts/ y hosts.yaml instalados desde el paquete" || falla "hosts/"

# 4. segunda: guarda la anterior (con sus unidades)
inst "$W/p2.tgz" $C2 2> "$W/err" || { cat "$W/err"; falla "instalación 2"; }
[ -x "$SENTINUX_ROOT/releases/aaaaaaaaaaaa/sentinux" ] && ok "anterior conservada en releases/<commit>" || falla "release"
grep -q 'MemoryMax=v1' "$SENTINUX_ROOT/releases/aaaaaaaaaaaa/units/sentinux-agent.service.d/hardening.conf" && ok "D3: las unidades previas viajan con la release anterior" || falla "unidades en la release"
grep -q 'MemoryMax=v2' "$U/sentinux-agent.service.d/hardening.conf" && grep -q 'unidad instalada/actualizada: sentinux-agent.service.d/hardening.conf' "$W/err" \
    && ok "D3: solo se reinstala la unidad que cambia" || falla "actualización de unidad"
! grep -q 'unidad instalada/actualizada: sentinux-agent.service$' "$W/err" && ok "D3: la unidad idéntica no se toca" || falla "reinstaló una unidad idéntica"

# 5. health falla -> rollback automático
if SENTINUX_DRY_HEALTH=fail inst "$W/p3.tgz" $C3 2> "$W/err"; then falla "debía fallar la salud"; fi
grep -q ROLLBACK "$W/err" && ok "rollback ejecutado" || falla "sin rollback"
[ "$(sed -n 's/^commit=//p' "$SENTINUX_ROOT/VERSION")" = $C2 ] && ok "tras el rollback sigue el commit anterior" || falla "VERSION tras rollback"
grep -q 'MemoryMax=v2' "$U/sentinux-agent.service.d/hardening.conf" && ok "D3: el rollback restaura también la unidad previa" || falla "unidad tras rollback"

# 5b. D5: systemctl restart falla -> no aborta por set -e: salud y rollback
if SENTINUX_DRY_RESTART_FAIL=1 SENTINUX_DRY_HEALTH=fail inst "$W/p3.tgz" $C3 2> "$W/err"; then falla "restart fallido: debía devolver error"; fi
grep -q 'falló el restart' "$W/err" && grep -q ROLLBACK "$W/err" && ok "D5: restart fallido -> rollback (sin abortar por set -e)" || { cat "$W/err"; falla "restart fallido sin rollback"; }
[ "$(sed -n 's/^commit=//p' "$SENTINUX_ROOT/VERSION")" = $C2 ] && grep -q 'MemoryMax=v2' "$U/sentinux-agent.service.d/hardening.conf" && ok "D5: tras el rollback por restart, binario y unidad previos" || falla "estado tras rollback por restart"

# 6. manifiesto manipulado
cp -r "$W/p3" "$W/p3x"; echo malo >> "$W/p3x/addons/adguard/run"
(cd "$W/p3x" && tar czf "$W/p3x.tgz" MANIFEST sentinux addons units hosts hosts.yaml)
espera_fallo "fichero alterado respecto al MANIFEST" inst "$W/p3x.tgz" $C3
cp -r "$W/p3" "$W/p3y"; echo extra > "$W/p3y/addons/adguard/extra"
(cd "$W/p3y" && tar czf "$W/p3y.tgz" MANIFEST sentinux addons units hosts hosts.yaml)
espera_fallo "fichero extra fuera de MANIFEST" inst "$W/p3y.tgz" $C3
espera_fallo "commit del MANIFEST distinto" inst "$W/p3.tgz" 1234567890ab
# enlace simbólico y ruta absoluta
mkdir -p "$W/ln" && ln -s /etc/passwd "$W/ln/sentinux" && (cd "$W/ln" && tar czf "$W/ln.tgz" sentinux)
espera_fallo "tarball con symlink" inst "$W/ln.tgz" $C3
(cd "$W" && tar czf "$W/abs.tgz" --transform 's|^p3/MANIFEST|/tmp/x|' p3/MANIFEST 2> /dev/null) || true
[ ! -f "$W/abs.tgz" ] || espera_fallo "ruta absoluta" inst "$W/abs.tgz" $C3

# 7. revertir (ida y vuelta)
"$INST" revertir 2> "$W/err" || { cat "$W/err"; falla "revertir"; }
[ "$(sed -n 's/^commit=//p' "$SENTINUX_ROOT/VERSION")" = $C1 ] && ok "revertir -> C1" || falla "revertir"
sin_go_w "$SENTINUX_ROOT/addons" && ok "addons sin go-w tras revertir" || falla "permisos tras revertir"
"$INST" revertir 2> /dev/null
[ "$(sed -n 's/^commit=//p' "$SENTINUX_ROOT/VERSION")" = $C2 ] && ok "revertir de nuevo -> C2" || falla "revertir ida y vuelta"

# 8. retención
inst "$W/p3.tgz" $C3 2> /dev/null; inst "$W/p1.tgz" $C1 2> /dev/null; inst "$W/p2.tgz" $C2 2> /dev/null; inst "$W/p3.tgz" $C3 2> /dev/null
n=$(ls "$SENTINUX_ROOT/releases" | wc -l)
[ "$n" -le 3 ] && ok "retención: $n releases (<=3)" || falla "retención $n"
"$INST" limpiar 2> /dev/null && ok "limpiar"

# 9. addons-sync: solo toca lo gestionado
mkdir -p "$W/etc/addons.enabled.d"
printf 'enabled: true\n# a mano\n' > "$W/etc/addons.enabled.d/manual.yaml"
(umask 002; "$INST" addons-sync adguard,galeria) 2> "$W/err" || { cat "$W/err"; falla "addons-sync"; }
[ "$(stat -c %a "$W/etc/addons.enabled.d/adguard.yaml")" = 644 ] && ok "activación 0644 aunque la umask sea 002" || falla "modo de la activación"
[ -f "$W/etc/addons.enabled.d/adguard.yaml" ] && head -n1 "$W/etc/addons.enabled.d/adguard.yaml" | grep -q 'gestionado-por' && ok "activación gestionada creada" || falla "activación"
"$INST" addons-sync galeria 2> /dev/null
[ ! -e "$W/etc/addons.enabled.d/adguard.yaml" ] && [ -f "$W/etc/addons.enabled.d/galeria.yaml" ] && ok "desactiva solo el gestionado que sobra" || falla "desactivar"
"$INST" addons-sync - 2> /dev/null
[ -f "$W/etc/addons.enabled.d/manual.yaml" ] && [ ! -e "$W/etc/addons.enabled.d/galeria.yaml" ] && ok "la activación manual sobrevive" || falla "manual"
"$INST" addons-sync adguard 2> "$W/err"
grep -q 'no_existe_xyz' "$W/err" && ok "avisa de dependencias que faltan" || falla "aviso de deps"
espera_fallo "addons-sync con addon inexistente" "$INST" addons-sync fantasma
"$INST" addons-sync adguard,galeria --instalar-deps 2> "$W/err" || true
! grep -q "'kbd' no está en la lista cerrada" "$W/err" && ! grep -q "'mpv' no está en la lista cerrada" "$W/err" \
    && ok "kbd y mpv están en la lista cerrada de --instalar-deps" || { cat "$W/err"; falla "lista cerrada"; }

# 10. estado JSON
"$INST" addons-sync adguard 2> /dev/null
"$INST" estado > "$W/estado.json" 2> /dev/null
grep -q "\"commit\": \"$C3\"" "$W/estado.json" && grep -q '"id":"adguard","instalado":true,"activo":true,"gestionado":true,"deps_ok":false' "$W/estado.json" && ok "estado JSON" || { cat "$W/estado.json"; falla "estado"; }
if command -v python3 > /dev/null; then python3 -c 'import json,sys; json.load(open(sys.argv[1]))' "$W/estado.json" && ok "estado es JSON válido"; fi

# 11. permisos
printf 'x\n' > "$SENTINUX_ROOT/config.yaml.bak-1"; chmod 644 "$SENTINUX_ROOT/config.yaml.bak-1"
espera_fallo "permisos detecta 0644" "$INST" permisos
"$INST" permisos --corregir 2> /dev/null; [ "$(stat -c %a "$SENTINUX_ROOT/config.yaml.bak-1")" = 600 ] && ok "permisos --corregir" || falla "corregir"


# 11b. D1: URL de salud sin depender del entorno
[ "$("$INST" salud-url 2> /dev/null)" = http://127.0.0.1:9095/health ] && ok "D1: sin config, URL por defecto" || falla "D1 defecto"
printf 'agent:\n  enabled: true\n  bind_address: "10.0.0.4"   # wireguard\n  port: 9095\nother:\n  port: 1\n' > "$SENTINUX_ROOT/config.yaml"
chmod 600 "$SENTINUX_ROOT/config.yaml"
[ "$("$INST" salud-url 2> /dev/null)" = http://10.0.0.4:9095/health ] && ok "D1: deriva de agent.bind_address/port de config.yaml (nodo4)" || falla "D1 bind"
printf 'agent:\n  bind_address: 0.0.0.0\n  port: 9100\n' > "$SENTINUX_ROOT/config.yaml"
[ "$("$INST" salud-url 2> /dev/null)" = http://127.0.0.1:9100/health ] && ok "D1: bind 0.0.0.0 -> 127.0.0.1" || falla "D1 0.0.0.0"
printf 'agent:\n  port: 9200\n' > "$SENTINUX_ROOT/config.yaml"
[ "$("$INST" salud-url 2> /dev/null)" = http://127.0.0.1:9200/health ] && ok "D1: sin bind_address -> 127.0.0.1" || falla "D1 sin bind"
printf 'http://10.0.0.4:9095/health\n' > "$W/etc/health-url"
[ "$("$INST" salud-url 2> /dev/null)" = http://10.0.0.4:9095/health ] && ok "D1: /etc/sentinux/health-url gana a config.yaml" || falla "D1 health-url"
[ "$(SENTINUX_HEALTH_URL=http://127.0.0.1:1/x "$INST" salud-url 2> /dev/null)" = http://127.0.0.1:1/x ] && ok "D1: la variable de entorno gana a todo" || falla "D1 env"
printf 'no es una url\n' > "$W/etc/health-url"
[ "$("$INST" salud-url 2> /dev/null)" = http://127.0.0.1:9200/health ] && ok "D1: health-url inválido se ignora" || falla "D1 inválido"
rm -f "$W/etc/health-url" "$SENTINUX_ROOT/config.yaml"

# 11c. D5: el historial manda sobre el mtime al revertir
inst "$W/p1.tgz" $C1 2> /dev/null; inst "$W/p2.tgz" $C2 2> /dev/null; inst "$W/p3.tgz" $C3 2> /dev/null
touch -d '2001-01-01' "$SENTINUX_ROOT/releases/bbbbbbbbbbbb"; touch "$SENTINUX_ROOT/releases/aaaaaaaaaaaa"
"$INST" revertir 2> "$W/err" || { cat "$W/err"; falla "revertir por historial"; }
[ "$(sed -n 's/^commit=//p' "$SENTINUX_ROOT/VERSION")" = $C2 ] && ok "D5: revertir usa releases/.historial, no el mtime" || falla "historial vs mtime"
[ "$(tail -n1 "$SENTINUX_ROOT/releases/.historial")" = cccccccccccc ] && ok "D5: la versión que se abandona queda la última del historial" || falla "historial"

# 11d. V1: commit esperado de la flota
"$INST" esperado $C3 2> /dev/null; [ "$(cat "$W/etc/commit-esperado")" = $C3 ] && ok "V1: esperado escribe commit-esperado" || falla "esperado"
espera_fallo "esperado rechaza un commit inválido" "$INST" esperado 'zz;id'

# 11e. D6: config-sync (solo archivos con marca; nunca pisa los que no la llevan)
E=$SENTINUX_ETCROOT
"$INST" config-sync --host nodo2 2> "$W/err" || { cat "$W/err"; falla "config-sync"; }
grep -q 'vo: sdl' "$E/sentinux/galeria.yaml" && ok "D6: instala el archivo gestionado si no existe" || falla "galeria.yaml no instalado"
[ "$(stat -c %a "$E/sentinux/galeria.yaml")" = 644 ] && ok "D6: modo 0644" || falla "modo del archivo"
"$INST" config-sync --host nodo2 2> "$W/err"; grep -q 'galeria.yaml: al día' "$W/err" && ok "D6: idempotente" || falla "config-sync idempotente"
printf '# gestionado-por: sentinux-deploy\nvo: x11\n' > "$E/sentinux/galeria.yaml"
"$INST" config-sync --host nodo2 2> /dev/null; grep -q 'vo: sdl' "$E/sentinux/galeria.yaml" && ok "D6: actualiza un archivo con marca" || falla "actualización con marca"
printf 'roots: []\n' > "$E/sentinux/galeria.yaml"
"$INST" config-sync --host nodo2 2> "$W/err" || true
[ "$(cat "$E/sentinux/galeria.yaml")" = 'roots: []' ] && grep -q 'SIN MARCA' "$W/err" && ok "D6: NO pisa un archivo sin marca y lo reporta" || falla "pisó un archivo sin marca"
mkdir -p "$E/tmpfiles.d"
printf '%s\n' "$TMPFILES_CONOCIDO" > "$E/tmpfiles.d/sentinux-galeria.conf"
printf '# gestionado-por: sentinux-deploy\nx\n' > "$E/otro-con-marca.conf"
printf 'manual\n' > "$E/otro-sin-marca.conf"
"$INST" config-sync --host nodo2 2> "$W/err" || true
[ ! -e "$E/tmpfiles.d/sentinux-galeria.conf" ] && ok "D6: retira el archivo cuyo contenido coincide con el sha conocido" || falla "no retiró el tmpfiles"
[ ! -e "$E/otro-con-marca.conf" ] && ok "D6: retira el que lleva la marca" || falla "no retiró el marcado"
[ "$(cat "$E/otro-sin-marca.conf")" = manual ] && grep -q 'no lleva la marca ni coincide' "$W/err" && ok "D6: un archivo sin marca ni hash conocido solo se avisa" || falla "retiró uno sin marca"
ret=$(find "$SENTINUX_ROOT/retirados" -name 'sentinux-galeria.conf.*' | head -n1)
[ -n "$ret" ] && [ "$(stat -c %a "$ret")" = 600 ] && ok "D6: lo retirado se conserva en retirados/ (0600)" || falla "copia de lo retirado"
"$INST" config-sync --host nodo1 2> "$W/err" && grep -q 'nada que hacer' "$W/err" && ok "D6: host sin archivos en el paquete" || falla "host sin archivos"
espera_fallo "config-sync sin host válido" "$INST" config-sync --host 'a;b'

# 11f. D8: limpiar --heredados
R=$SENTINUX_ROOT
rm -f "$R"/config.yaml.bak* "$R"/sentinux-*
for n in sentinux-f421217 sentinux.bak-viejo; do printf '\177ELFxxxx' > "$R/$n"; chmod 755 "$R/$n"; done
printf 'script\n' > "$R/sentinux-script.sh"; printf 'secreto\n' > "$R/sentinux-tokens.txt"; chmod 600 "$R/sentinux-tokens.txt"
for i in 1 2 3 4 5; do printf 'x\n' > "$R/config.yaml.bak-$i"; chmod 644 "$R/config.yaml.bak-$i"; touch -d "2020-01-0$i" "$R/config.yaml.bak-$i"; done
"$INST" limpiar --heredados 2> "$W/err" || true
[ -e "$R/sentinux-f421217" ] && [ -e "$R/config.yaml.bak-1" ] && grep -q 'No se ha borrado nada' "$W/err" && ok "D8: sin --si solo lista" || { cat "$W/err"; falla "limpiar --heredados sin --si"; }
espera_fallo "--si sin --heredados" "$INST" limpiar --si
"$INST" limpiar --heredados --si 2> "$W/err" || { cat "$W/err"; falla "limpiar --heredados --si"; }
[ ! -e "$R/sentinux-f421217" ] && [ ! -e "$R/sentinux.bak-viejo" ] && [ -x "$R/sentinux" ] && ok "D8: borra los binarios sueltos y no el activo" || falla "binarios heredados"
[ -e "$R/sentinux-tokens.txt" ] && [ -e "$R/sentinux-script.sh" ] && ok "D8: no toca tokens ni lo que no es ELF" || falla "borró de más"
[ ! -e "$R/config.yaml.bak-1" ] && [ ! -e "$R/config.yaml.bak-2" ] && [ -e "$R/config.yaml.bak-3" ] && [ -e "$R/config.yaml.bak-5" ] && ok "D8: conserva los 3 .bak más nuevos" || falla "retención de .bak"
[ "$(stat -c %a "$R/config.yaml.bak-5")" = 600 ] && ok "D8: lo que queda en 0600" || falla "permisos de .bak"
rm -f "$R"/config.yaml.bak* "$R/sentinux-script.sh" "$R/sentinux-tokens.txt"

# 11g. D3: --sin-unidades no toca las unidades; las de nodo4 llevan After=wg-quick
cp "$U/sentinux-agent.service.d/hardening.conf" "$W/h.antes"
# el MANIFEST ya no coincide: regenerar el paquete
paquete "$W/p3" $C3 "$W/p3b.tgz" otro
inst "$W/p3b.tgz" $C3 --sin-unidades 2> "$W/err" || { cat "$W/err"; falla "instalar --sin-unidades"; }
cmp -s "$W/h.antes" "$U/sentinux-agent.service.d/hardening.conf" && ok "D3: --sin-unidades no modifica las unidades" || falla "--sin-unidades tocó unidades"
mkdir -p "$W/units-or"
SENTINUX_UNITDIR=$W/units-or SENTINUX_ROLES=agent "$INST" instalar "$(sha256sum "$W/p3b.tgz" | cut -d' ' -f1)" $C3 --host nodo4 < "$W/p3b.tgz" 2> "$W/err" \
    || { cat "$W/err"; falla "instalar como nodo4"; }
grep -q 'After=wg-quick@wg0.service' "$W/units-or/sentinux-agent.service.d/10-wireguard.conf" && ok "D3: el drop-in específico de nodo4 se instala en nodo4" || falla "drop-in de nodo4"

# 11h. D3: una unidad hecha a mano se guarda y el rollback la restaura
H2=$W/h2; mkdir -p "$H2/opt" "$H2/units"
printf '#!/bin/sh\n[ "$1" = "--version" ] && echo "sentinux v0.2.1+aaaaaaaaaaaa"\n' > "$H2/opt/sentinux"; chmod +x "$H2/opt/sentinux"
printf 'commit=%s\n' $C1 > "$H2/opt/VERSION"
printf '[Service]\n# a mano\n' > "$H2/units/sentinux-agent.service"
if SENTINUX_ROOT=$H2/opt SENTINUX_UNITDIR=$H2/units SENTINUX_ROLES=agent SENTINUX_DRY_HEALTH=fail inst "$W/p2.tgz" $C2 2> "$W/err"; then falla "debía fallar la salud"; fi
grep -q '# a mano' "$H2/units/sentinux-agent.service" && [ ! -e "$H2/units/sentinux-agent.service.d/hardening.conf" ] \
    && ok "D3: rollback restaura la unidad a mano y retira el drop-in que no existía" || { cat "$W/err"; falla "rollback de unidades a mano"; }

# 11i. hosts.yaml: formato soportado y validación
DEP=$AQUI/sentinux-deploy
bash "$DEP" --validar-hosts "$AQUI/hosts.yaml" > /dev/null 2>&1 && ok "hosts.yaml del repo válido" || { bash "$DEP" --validar-hosts "$AQUI/hosts.yaml"; falla "hosts.yaml del repo"; }
for h in nodo1 nodo2 nodo3 nodo4; do grep -q "^  $h:" "$AQUI/hosts.yaml" || falla "falta el host $h en hosts.yaml"; done
ok "hosts.yaml tiene nodo1, nodo2, nodo3 y nodo4"
printf 'hosts:\n  a: { arch: x86_64, ssh: sx-a, color: rojo }\n' > "$W/h1.yaml"; espera_fallo "hosts.yaml: clave no soportada" bash "$DEP" --validar-hosts "$W/h1.yaml"
printf 'hosts:\n  a: { arch: x86_64, ssh: sx-a }\n  a: { arch: x86_64, ssh: sx-b }\n' > "$W/h2.yaml"; espera_fallo "hosts.yaml: host duplicado" bash "$DEP" --validar-hosts "$W/h2.yaml"
printf 'hosts:\n  a:\n    arch: x86_64\n    ssh: sx-a\n' > "$W/h3.yaml"; espera_fallo "hosts.yaml: formato multilínea" bash "$DEP" --validar-hosts "$W/h3.yaml"
printf 'hosts:\n  a: { arch: x86_64 }\n' > "$W/h4.yaml"; espera_fallo "hosts.yaml: falta ssh" bash "$DEP" --validar-hosts "$W/h4.yaml"
printf 'hosts:\n  a: { arch: "x86_64", ssh: sx-a }\n' > "$W/h5.yaml"; espera_fallo "hosts.yaml: comillas no soportadas" bash "$DEP" --validar-hosts "$W/h5.yaml"

# 11j. unidades versionadas
HARD=$REPO/deploy/units/sentinux-agent.service.d/hardening.conf
n=0; while IFS= read -r l; do
    grep -qxF -- "$l" "$REPO/sentinux-agent.service" || falla "sentinux-agent.service no contiene: $l"
    n=$((n + 1))
done < <(grep -v '^[[:space:]]*#' "$HARD" | grep -v '^\[' | sed '/^$/d')
ok "sentinux-agent.service (install.sh) contiene las $n líneas de hardening.conf"
for k in RuntimeDirectory=sentinux RuntimeDirectoryPreserve=yes StateDirectory=sentinux; do grep -qx "$k" "$REPO/deploy/units/sentinux-agent.service" || falla "falta $k en la unidad"; done
ok "unidad base con RuntimeDirectory/RuntimeDirectoryPreserve/StateDirectory"
for k in ProtectKernelModules ProtectKernelLogs ProtectClock ProtectHostname RestrictNamespaces RestrictRealtime RestrictAddressFamilies SystemCallArchitectures SystemCallFilter MemoryMax TasksMax CapabilityBoundingSet ProtectKernelTunables ProtectControlGroups RestrictSUIDSGID LockPersonality NoNewPrivileges ProtectSystem ProtectHome PrivateTmp; do
    grep -q "^$k=" "$HARD" || falla "hardening.conf sin $k"
done
! grep -q '^PrivateDevices' "$HARD" && ok "hardening.conf completo y sin PrivateDevices (smartctl)" || falla "PrivateDevices presente"
# los drop-ins por host que redefinen claves del hardening deben ordenarse DESPUÉS de hardening.conf
for f in "$REPO"/deploy/hosts/*/units/sentinux-agent.service.d/*.conf; do
    [ -f "$f" ] || continue
    b=$(basename "$f")
    for k in $(sed -n 's/^\([A-Za-z]*\)=.*/\1/p' "$f"); do
        if grep -q "^$k=" "$HARD" && ! [[ $b > hardening.conf ]]; then falla "$f redefine $k pero se aplica antes que hardening.conf"; fi
    done
done
ok "los drop-ins por host que pisan el hardening se aplican después"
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
        # solo lo nuestro: verify también avisa de unidades ajenas del sistema
        if grep -E "sentinux|hardening\.conf|wireguard|recursos" "$W/verify.out" | grep -Ei "unknown (key|section|lvalue|assignment)|failed to parse|invalid|bad unit|syntax"; then malo=1; fi
    done
    [ $malo = 0 ] && ok "systemd-analyze verify: unidades y drop-ins sin errores de sintaxis" || falla "systemd-analyze verify"
else
    echo "skip - systemd-analyze no está disponible: no se verifican las unidades"
fi

# 11k. D5 (otro caso): el restart falla pero el servicio responde -> aviso, sin rollback
SENTINUX_DRY_RESTART_FAIL=1 inst "$W/p2.tgz" $C2 2> "$W/err" || { cat "$W/err"; falla "restart fallido pero sano"; }
grep -q 'AVISO: el restart devolvió error' "$W/err" && ! grep -q ROLLBACK "$W/err" && ok "D5: restart fallido pero servicio sano -> avisa y sigue" || falla "aviso de restart"

# 11l. V1: sentinux-drift-check (nodos de hosts.yaml, agente caído, commit distinto)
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
    printf '# nodos\nn1 http://127.0.0.1:%s\nn2 http://127.0.0.1:%s\nn3 http://127.0.0.1:%s\nn4 http://127.0.0.1:1\nfantasma http://127.0.0.1:2\n' \
        "$(cat "$W/port1")" "$(cat "$W/port2")" "$(cat "$W/port3")" > "$W/dn"
    DC=$AQUI/sentinux-drift-check
    rc=0; "$DC" --nodos "$W/dn" --hosts-yaml "$W/dh.yaml" --salida "$W/drift.json" --esperado cccccccccccc 2> "$W/err" || rc=$?
    [ "$rc" = 3 ] && ok "V1: drift-check sale con 3 si hay deriva" || { cat "$W/err"; falla "código de salida del drift-check ($rc)"; }
    python3 -c 'import json,sys; json.load(open(sys.argv[1]))' "$W/drift.json" && ok "V1: drift.json es JSON válido" || falla "drift.json"
    grep -q '"nombre":"n1","commit":"cccccccccccc","version":"0.3.0","estado":"ok"' "$W/drift.json" && ok "V1: lee commit y versión de /api/version" || { cat "$W/drift.json"; falla "n1"; }
    grep -q '"id":"drift-n2".*"title":"n2 desfasado"' "$W/drift.json" && ok "V1: detecta commit distinto" || falla "n2 desfasado"
    grep -q '"nombre":"n3".*"estado":"vivo_sin_version"' "$W/drift.json" && ok "V1: vivo sin /api/version" || falla "n3"
    grep -q '"title":"n4 no responde","body":"[^"]*","severity":"critical"' "$W/drift.json" && ok "V1: detecta agente caído" || falla "n4 caído"
    grep -q '"nombre":"n5".*"estado":"sin_configurar"' "$W/drift.json" && ok "V1: host de hosts.yaml sin URL -> sin_configurar" || falla "n5"
    ! grep -q '"nombre":"k1"' "$W/drift.json" && ! grep -q 'fantasma' "$W/drift.json" && ok "V1: hosts.yaml es la fuente (kiosk sin agente y nodos ajenos no se vigilan)" || falla "fuente de nodos"
    printf 'n1 http://127.0.0.1:%s\n' "$(cat "$W/port1")" > "$W/dn1"
    rc=0; "$DC" --nodos "$W/dn1" --hosts-yaml "$W/no-existe.yaml" --salida "$W/drift1.json" --esperado cccccccccccc 2> /dev/null || rc=$?
    [ "$rc" = 0 ] && ok "V1: sin deriva sale con 0 (y funciona sin hosts.yaml)" || falla "drift-check sin deriva ($rc)"
    : > "$W/vacio"; rc=0; "$DC" --nodos "$W/vacio" --hosts-yaml "$W/no-existe.yaml" --salida "$W/drift2.json" 2> /dev/null || rc=$?
    [ "$rc" = 0 ] && python3 -c 'import json,sys; json.load(open(sys.argv[1]))' "$W/drift2.json" && ok "V1: lista de nodos vacía no rompe con set -u" || falla "nodos vacíos ($rc)"
    # ntfy anti-rebote: avisa al cambiar el estado, no en cada pasada, y avisa al volver a estar todo al dia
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
    NT=http://127.0.0.1:$(cat "$W/portn")/homelab
    for _ in 1 2; do "$DC" --nodos "$W/dn" --hosts-yaml "$W/dh.yaml" --salida "$W/drift.json" --esperado cccccccccccc --ntfy "$NT" --estado-ntfy "$W/ntfy.estado" 2> /dev/null || true; done
    [ "$(wc -l < "$W/ntfy.log")" = 1 ] && grep -q 'deriva o agentes caidos|.*n4 no responde' "$W/ntfy.log" && ok "V1: ntfy avisa una sola vez mientras el estado no cambia" || { cat "$W/ntfy.log"; falla "ntfy anti-rebote"; }
    "$DC" --nodos "$W/dn1" --hosts-yaml "$W/no-existe.yaml" --salida "$W/drift1.json" --esperado cccccccccccc --ntfy "$NT" --estado-ntfy "$W/ntfy.estado" || true
    [ "$(wc -l < "$W/ntfy.log")" = 2 ] && tail -n1 "$W/ntfy.log" | grep -q 'flota al dia' && ok "V1: ntfy avisa al volver a estar todo al dia" || { cat "$W/ntfy.log"; falla "ntfy recuperacion"; }
    kill $(jobs -p) 2> /dev/null || true
else
    echo "skip - sin python3/curl: no se prueba sentinux-drift-check"
fi

# 12. binario suelto real (si se pasa)
if [ -n "${1:-}" ] && [ -x "$1" ]; then
    inst "$1" 0123456789abcdef0123456789abcdef01234567 2> "$W/err" || { cat "$W/err"; falla "binario suelto"; }
    ok "binario suelto ELF real instalado"
    [ -d "$SENTINUX_ROOT/addons/adguard" ] && ok "el binario suelto no toca los addons" || falla "addons tocados"
fi
echo "== $pass comprobaciones OK"
