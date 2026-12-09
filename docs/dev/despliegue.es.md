# Despliegue

[English](despliegue.md) | **Español**

Nota de desarrollo dirigida a quien mantenga o use el sistema de despliegue de Sentinux (`deploy/`). Describe lo ya implementado (puntos O1 a O10 y D1 a D8 del trabajo de despliegue): el instalador del lado servidor, el despliegue desde la máquina de build, el formato del paquete, la detección de deriva y el hardening de las units. Al final lista los pendientes del proyecto y lo que todavía no se ha probado en hosts reales. El runbook para instalar el lado servidor a mano es `deploy/INSTALAR-LADO-SERVIDOR.es.md`.

Los ejemplos usan una flota de cuatro hosts: `nodo1` (kiosk principal con panel físico), `nodo2` (segundo kiosk, con la galería), `nodo3` (servidor de almacenamiento, solo agente) y `nodo4` (servidor remoto en la nube, solo agente, aarch64, por WireGuard). `build` es la máquina desde la que se compila y despliega.

## Qué hay

| Fichero | Para qué |
|---|---|
| `build.rs`, `src/version.rs` | O2: `SENTINUX_GIT_COMMIT` (sha12) y `SENTINUX_BUILD_DATE`; `--version` = `0.3.0+<sha12>` |
| `Cargo.toml` `[profile.release]` | K10: `lto="thin"`, `codegen-units=1`, `strip=true`, `opt-level=3` |
| `rust-toolchain.toml`, `Cargo.lock` | O5: Rust 1.99.1 fijado (el de la máquina de build) + targets musl; `Cargo.lock` ya no se ignora |
| `deploy/sentinux-install` | O1: lado servidor (`/usr/local/sbin`, vía forced command + `sudo -n`) |
| `deploy/sentinux-deploy` | O3: lado cliente (se ejecuta en la máquina de build): compilación, tarball, canario, addons-sync, `--estado` con deriva |
| `deploy/hosts.yaml` | O3: inventario sin secretos (nodo1, nodo2, nodo3, nodo4) |
| `deploy/sudoers.d/sentinux-deploy`, `deploy/authorized_keys.example` | plantillas de seguridad |
| `deploy/kmscon-kiosk.conf`, `deploy/kiosk.sh` | kiosk unificado (copia de lo que corre en `nodo2`) |
| `deploy/sentinux-drift-check` | O9/V1: aviso de deriva y agentes caídos para el feed (nodos de `hosts.yaml`) |
| `deploy/units/` | D3: unidades y drop-ins que el paquete instala (agente + hardening completo); `.ejemplos` = no viajan |
| `deploy/hosts/<host>/{units,etc,retirar}` | D3/D6: unidades, archivos de `/etc` y retiradas específicas de cada host |
| `deploy/test-install.sh` | pruebas simuladas de `sentinux-install`, `sentinux-deploy --validar-hosts` y `sentinux-drift-check` (100 comprobaciones) |
| `sentinux-agent.service` | la misma unidad en UN archivo (para `install.sh`); `sentinux.service`: kiosk, hardening moderado (sin desplegar) |
| `install.sh`, `get-sentinux.sh` | O10: instalación manual de un host (`get-sentinux.sh` descarga un release, verifica su sha256 e invoca `install.sh`); una flota se despliega con `sentinux-deploy` |
| `.github/workflows/ci.yml` | `cargo deny`, gitleaks, DCO, build musl x86_64+aarch64 en tags |

## O2 Trazabilidad

`build.rs` toma el commit de, en orden: variable de entorno `SENTINUX_GIT_COMMIT` (la fija `sentinux-deploy`
porque compila desde un `git archive`, sin `.git`), `git rev-parse HEAD`, o `"unknown"`. Solo acepta 7-40 hex.
La fecha usa `SOURCE_DATE_EPOCH` si existe (build reproducible), si no el reloj; calendario civil UTC calculado
sin dependencias. `version::version_string()`, `version::GIT_COMMIT`, `version::BUILD_DATE` y `version::VERSION`
son las constantes que debe leer el protocolo (`/api/version`).

## K10 Perfil release (medido)

Medido en la máquina de build (aarch64, compilación nativa `cargo build --release`):

| | Tamaño |
|---|---|
| Antes (perfil por defecto) | 8,547,816 B |
| Después (`lto=thin`, `codegen-units=1`, `strip`) | 4,921,648 B (-42 %) |
| musl aarch64 con el perfil nuevo (el que se despliega) | 4,921,112 B |

No se usa `panic = "abort"`: el kiosk captura los pánicos de las tareas tokio (`JoinError`) y el hook de pánico
restaura la terminal; con `abort` cualquier pánico en un colector mataría el kiosk entero y dejaría la TTY rota.
Tiempo de compilación en la máquina de build: ~1m15s por target (sin caché). No se midió el consumo de CPU/RAM en tiempo de ejecución.

## O5 Fuente de verdad

- `Cargo.lock` quitado de `.gitignore` (ya estaba trackeado; es una aplicación). `sentinux-deploy` compila con `--locked`.
- `rust-toolchain.toml`: `channel = "1.99.1"` (la `rustc` de la máquina de build), targets `x86_64/aarch64-unknown-linux-musl`.
  Al compilar dentro del árbol, rustup instala automáticamente la toolchain 1.99.1 (efecto de la regla).
- `.gitattributes` fuerza fin de línea LF en todo el texto (si se edita desde Windows,
  un script con CRLF no arranca en Linux).

## Formato del artefacto (tarball)

`sentinux-<commit12>-<arch>.tar.gz` (gzip de un tar), contenido de primer nivel:

```
MANIFEST
sentinux                    binario musl estático
addons/<id>/addon.yaml      TODOS los addons v1, iguales en todos los hosts
addons/<id>/...             ejecutable(s) y datos del addon
```

Addons compilados: si `addons/<id>/` tiene `Cargo.toml` (hoy solo `galeria`), `sentinux-deploy` lo compila con
`--locked` (su `Cargo.lock` va en el repo) para cada target musl con los mismos linkers que el núcleo, en
`$CACHE/target-addon-<id>`, y en el paquete solo van `addon.yaml`, `*.example.yaml`, `README.es.md` y el binario (nombre
= `name` de `[package]`, modo 0755); nunca `src/` ni `Cargo.*`. Todo el stage sale sin escritura de grupo/otros.
`sentinux-deploy --paquete x86_64[,aarch64]` solo compila y arma los tarballs (sin hosts, sin llave, sin red).

Además de lo anterior el paquete lleva `units/` (de `deploy/units`, sin lo listado en `deploy/units/.ejemplos`), `hosts/`
(todo `deploy/hosts`: `hosts/<host>/units/...`, `hosts/<host>/etc/...`, `hosts/<host>/retirar`) y `hosts.yaml` (la copia
que lee `sentinux-drift-check`). `sentinux-install` los instala así: `units/` y `hosts/<host>/units/` a
`/etc/systemd/system` (ver "Unidades gestionadas"), `hosts/` a `/opt/sentinux/hosts/` y `hosts.yaml` a `/opt/sentinux/hosts.yaml`.

`MANIFEST` (texto UTF-8):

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

Reglas que impone `sentinux-install` (todo lo demás se rechaza): primera línea exacta; claves `clave=valor`
`[a-z_]+`; líneas de checksum `64hex␣␣ruta`; rutas solo `sentinux`, `hosts.yaml`, `addons/<id>/...`, `units/...` o `hosts/<host>/...` sin `..`; el conjunto de ficheros
extraídos debe ser **idéntico** al listado (ni extras ni faltas); solo ficheros y directorios (sin symlinks ni
dispositivos); `commit` coincide con el pedido (7 primeros hex); `arch` coincide con `uname -m`. El tarball se reproduce
(orden, mtime=`SOURCE_DATE_EPOCH`, owner 0): el mismo commit da el mismo sha256 (comprobado con dos ejecuciones seguidas).

**Binario suelto** (compatibilidad): si el artefacto es un ELF se instala solo el binario; los addons no se tocan.
Un artefacto que no es tarball ni ELF se rechaza.

La firma minisign cubre el artefacto completo. Se pasa como argumento (`--firma <base64 del .minisig>`), no por stdin.
El script del servidor solo exige firma si existe `/etc/sentinux/deploy.pub` (y entonces **falla cerrado**: sin minisign
o sin firma, no instala).

## O1 `sentinux-install`

Subcomandos: `estado`, `instalar <sha256> <commit> [--firma b64] [--instalar-deps] [--host id] [--sin-unidades]`,
`revertir [--sin-unidades]`, `limpiar [--heredados [--si]]`, `addons-sync <lista|-> [--instalar-deps]`,
`config-sync [--host id]`, `esperado <commit>`, `salud-url`, `permisos [--corregir]`.

Invocación remota: `command="sudo -n /usr/local/sbin/sentinux-install --ssh \"$SSH_ORIGINAL_COMMAND\""` en
`authorized_keys`. `sudo` no conserva `SSH_ORIGINAL_COMMAND`, por eso la orden se pasa como UN argumento ya entrecomillado
por el shell de login; `--ssh` la valida (solo `A-Za-z0-9 ._,=+/@:-`, sin `$`, `;`, comillas ni backticks) y la parte con
`read -a` (sin expansión de globs). No hay `eval`. La regla sudoers permite el script con cualquier argumento, así que la
validación está dentro del script: **el script debe ser root:root 0755**.

Flujo de `instalar`:
1. Valida argumentos (sha256 = 64 hex minúscula; commit = 7-40 hex minúscula).
2. Toma un `flock` en `/opt/sentinux/.lock`; lee stdin a un tmp en `/opt/sentinux` (límite 64 MiB).
3. Compara el sha256 del artefacto; verifica firma si hay `/etc/sentinux/deploy.pub`.
4. Inspecciona/extrae/verifica contra `MANIFEST`; prueba de humo `sentinux --version` del binario **nuevo** (arquitectura
   equivocada o libc rota aborta antes de tocar nada).
5. Guarda lo actual como `releases/<commit_anterior12>/` (binario + addons + VERSION + **las unidades systemd que este
   despliegue va a tocar**, en `units/` y `units.ausentes`); si no había VERSION, `sin-version-<sha12>`. Añade el nombre a
   `releases/.historial`.
6. Instala por `rename` (binario, luego directorio `addons`; este último son dos renames con una ventana de microsegundos
   sin `addons/`), `hosts/` y `hosts.yaml`, escribe `VERSION` (`commit`, `sha256` del binario, `artefacto`, `version`, `arch`, `instalado`).
7. Unidades: compara (sha256) cada unidad/drop-in del paquete con la instalada y escribe solo las que cambian;
   `daemon-reload` si hubo cambios. `--sin-unidades` se lo salta.
8. Reinicia según rol (`sentinux-agent.service` y/o `kmsconvt@tty1.service` o `sentinux.service`). **Un `restart` que
   falla no aborta** (de otro modo `set -e` dejaría el host a medias): se pasa igualmente por la comprobación de salud y, si falla, rollback.
9. Salud durante 10 s (1 comprobación/s) y exige 3 correctas seguidas al final (así un `Restart=always` en bucle no pasa):
   agente = unidad activa + `GET <URL de salud>` (200; 401/403 también cuentan como vivo); kiosk = unidad activa + proceso
   `/opt/sentinux/sentinux` sin argumentos. Si falla: **rollback automático** a la release guardada (binario, addons **y
   unidades**), `daemon-reload`, reinicio y nueva comprobación, exit 1.
10. Retención: se conservan las 3 últimas releases.

**URL de salud (D1).** Orden: `$SENTINUX_HEALTH_URL` > `/etc/sentinux/health-url` (una línea `http://host:puerto/ruta`) >
`agent.bind_address`/`agent.port` de `/opt/sentinux/config.yaml` (bind `0.0.0.0`, `::` o vacío = `127.0.0.1`; solo entiende
`agent:` en bloque, con `bind_address:`/`port:` sangrados) > `http://127.0.0.1:9095/health`. En nodo4 el agente escucha en
`10.0.0.4`, así que ya no hay rollback en falso sin tocar el entorno. `sentinux-install salud-url` imprime la que usaría.

**Historial de releases (D5).** `releases/.historial` lista los nombres en orden de instalación (la última línea es la
más reciente). `revertir` elige la más reciente del historial que no sea la activa; la retención y el `releases` de `estado`
usan el mismo orden (las releases sin entrada, anteriores a esto, van detrás por mtime). Ya no importa un `cp -a` o un `touch`.

`revertir` guarda lo actual como release y aplica la anterior (restaurando también sus unidades); ejecutarlo dos veces vuelve
al punto de partida.
`limpiar` aplica la retención, borra restos temporales y **lista (sin borrar)** las copias sueltas heredadas.
`limpiar --heredados` (D8) lista qué borraría: los binarios ELF sueltos `/opt/sentinux/sentinux-*` y `sentinux.bak*` (nunca el
activo, ni `sentinux-tokens*`, ni lo que no sea ELF) y los `config.yaml.bak*` salvo los 3 más nuevos; **solo con `--si`**
borra, y entonces deja `config.yaml*`/`*.env` en 0600 (`permisos --corregir`).

### Unidades gestionadas (D3)

`deploy/units/` es la fuente: `sentinux-agent.service` (con `RuntimeDirectory=sentinux`, `RuntimeDirectoryPreserve=yes`,
`StateDirectory=sentinux`) y `sentinux-agent.service.d/hardening.conf`. Lo específico de un host va en
`deploy/hosts/<host>/units/<misma ruta relativa>` (si coincide la ruta, el del host sustituye al común). Hoy:
`nodo4/.../10-wireguard.conf` (`After=`/`Wants=wg-quick@wg0.service`) y `nodo3/.../zz-recursos.conf` (`MemoryMax=768M`, sin
medir, para restic; el prefijo `zz-` es necesario: systemd aplica los drop-ins por orden alfabético y debe ir **después**
de `hardening.conf`; un test lo comprueba). La unidad del agente solo se instala si el host tiene rol `agent` (o ya la tenía).
Solo se admiten nombres `*.service`/`*.timer` y `*.service.d/*.conf`. Lo que no esté en el paquete no se toca (una unidad
que retires del repo no se borra sola). `deploy/units/.ejemplos` lista lo que NO viaja (hoy `sentinux-drift-check.{service,timer}`).

`hardening.conf`: lo que ya había a mano (`NoNewPrivileges`, `ProtectSystem=strict`, `ReadWritePaths=-/var/lib/sentinux`,
`ProtectHome=read-only`, `PrivateTmp`, `ProtectKernelTunables`, `ProtectControlGroups`, `RestrictSUIDSGID`, `LockPersonality`)
más `ProtectKernelModules`, `ProtectKernelLogs`, `ProtectClock`, `ProtectHostname`, `RestrictNamespaces`, `RestrictRealtime`,
`RestrictAddressFamilies=AF_UNIX AF_INET AF_INET6 AF_NETLINK`, `SystemCallArchitectures=native`,
`SystemCallFilter=@system-service @setuid`, `MemoryMax=256M`, `TasksMax=256` y `CapabilityBoundingSet=CAP_DAC_READ_SEARCH
CAP_DAC_OVERRIDE CAP_SYS_PTRACE CAP_KILL CAP_SETUID CAP_SETGID CAP_SYS_RAWIO` (la justificación de cada una está comentada en el
archivo). Sin `PrivateDevices` (smartctl) y sin `CAP_NET_BIND_SERVICE` (el puerto es > 1024). `systemd-analyze security`
da 3.4 OK. **Riesgos pendientes de probar en un host real**: NVMe por smartctl necesita `CAP_SYS_ADMIN` (drop-in propio del host);
`MemoryMax=256M` frente a restic (por eso nodo3 lleva 768M); los addons con `run_as` dependen de `@setuid` + `CAP_SETUID/SETGID`.
`sentinux-agent.service` de la raíz es lo mismo en un solo archivo para `install.sh` (un test comprueba que contiene las
líneas del drop-in).

### Archivos por host (`config-sync`, D6)

`sentinux-install config-sync --host <h>` (lo llama `sentinux-deploy` tras `addons-sync`) copia
`/opt/sentinux/hosts/<h>/etc/<ruta>` a `/etc/<ruta>` **solo si el destino no existe o su primera línea es**
`# gestionado-por: sentinux-deploy`. Un destino sin marca nunca se pisa: se reporta como `SIN MARCA` (el exit es 0). El
archivo del paquete debe llevar la marca en su primera línea o se rechaza. `hosts/<h>/retirar` lista rutas de `/etc` a quitar
(`<ruta> [sha256:<hash>]`): se mueven a `/opt/sentinux/retirados/` (0600) solo si llevan la marca o su hash coincide; si no, solo
avisa. Hoy: `nodo2/etc/sentinux/galeria.yaml` (con `vo: sdl`; los `--vo=sdl` ya no van en `mpv_extra`) y retirar
`/etc/tmpfiles.d/sentinux-galeria.conf` (hash `c813395f…`, el contenido que había en `nodo2`). **Primera vez en nodo2**: el
`galeria.yaml` manual existe sin marca, así que no se toca; para que el deploy lo adopte, muévelo
(`sudo mv /etc/sentinux/galeria.yaml /etc/sentinux/galeria.yaml.manual`) y ejecuta `sentinux-deploy --hosts nodo2`, o pon la
marca a mano. El symlink `/run/sentinux/addons/galeria.yaml` que creaba el tmpfiles sobrevive hasta el próximo arranque; no molesta.

Roles: se detectan por systemd; se pueden forzar con `/etc/sentinux/roles` (palabras `agent`, `kiosk`).
Sin rol detectado se instala pero no se reinicia nada ni se comprueba salud.

### Variables de prueba

`SENTINUX_ROOT`, `SENTINUX_ETC`, `SENTINUX_UNITDIR` (`/etc/systemd/system`), `SENTINUX_ETCROOT` (`/etc`),
`SENTINUX_DRY_SYSTEMD=1` (no ejecuta systemctl ni apt; imprime `[DRY] ...`),
`SENTINUX_ROLES`, `SENTINUX_DRY_UNITS`, `SENTINUX_DRY_HEALTH=ok|fail`, `SENTINUX_DRY_RESTART_FAIL=<n>` (los n primeros
`restart` fallan), `SENTINUX_DRY_ENABLED`, `SENTINUX_HEALTH_SECS`, `SENTINUX_HEALTH_TICK`,
`SENTINUX_HEALTH_URL`, `SENTINUX_ARCH`, `SENTINUX_ALLOW_SCRIPT=1` (solo con DRY, admite un binario suelto que no sea ELF).
Con `DRY=1` no se fuerza `PATH` ni se exige root.

## Activación de addons por host (§7)

- El paquete instala todos los addons en `/opt/sentinux/addons/<id>/` (se reemplaza entero en cada despliegue).
- La activación vive en `/etc/sentinux/addons.enabled.d/<id>.yaml`. `addons-sync <lista>` crea solo los que faltan con
  este contenido y **nunca** sobrescribe uno existente:
  ```
  # gestionado-por: sentinux-deploy
  enabled: true
  ```
  El núcleo trata la **existencia** del fichero como activación; `enabled: true` es informativo y
  los overrides pueden añadirse debajo. Para que el deploy deje de gestionar uno, quita la primera línea.
- Elimina únicamente ficheros regulares (no symlinks) cuya primera línea es exactamente la marca y cuyo id ya no está en la lista.
  Los creados a mano se informan ("activación manual") y no se tocan. Un id sin carpeta en el paquete devuelve error (exit 1).
- Dependencias: lee `requires.bins` (y `requires.apt`, opcional) de `addon.yaml` con un `awk` que entiende
  `requires: { bins: [a, b] }`, `bins: [a, b]` y listas con guiones. **Solo avisa** si faltan (`command -v`). Con
  `--instalar-deps` instala por apt, con `--no-install-recommends`, únicamente los paquetes de `requires.apt` (o, si no hay,
  los nombres de `requires.bins`) que estén en la lista cerrada `APT_PERMITIDOS=" curl mpv chafa jq kbd "` del script;
  otros se avisan y no se instalan. Ampliar la lista = editar el script en el repo y reinstalarlo (a propósito).
  Contrato asumido con el sistema de addons: solo uso `id` (nombre de carpeta), `requires.bins` y `requires.apt`.

## O3 `sentinux-deploy`

Reemplaza al script anterior que se instalaba en `~/.local/bin/sentinux-deploy` de la máquina de build; conserva `--ref`, `--hosts`, `--sin-tests`,
`--forzar`, `--estado`, `--revertir`, `--init`. Novedades: lee `deploy/hosts.yaml` **del commit que despliega**
(`git show <ref>:deploy/hosts.yaml`; si no existe, el que está junto al script), incluye nodo2, arquitectura por host,
exporta `SENTINUX_GIT_COMMIT` y `SOURCE_DATE_EPOCH`, construye un tarball por arquitectura, despliega en orden canario
(`canario:` de hosts.yaml o `--canario`; si el primer host falla no sigue, salvo `--sin-canario`), ejecuta `addons-sync`
en todos los hosts seleccionados (también los que ya tenían el commit: así corrige deriva), crea la etiqueta git local
`deploy/<host>` por host exitoso, `--firmar`, `--instalar-deps`, `--sin-addons`.

`--estado` imprime una tabla y sale con **3 si hay deriva**: commit distinto del objetivo (`--ref`, por defecto main),
sin `VERSION`, addons activos de más (marcando los manuales) o de menos, dependencias faltantes de addons activos y
`sentinux-agent` que no está `enabled` en el arranque (campo `habilitadas` de `estado`; solo para hosts con rol `agent`).

Tras instalar y `addons-sync`, ejecuta `config-sync --host <h>` en cada host y, si todo salió bien, escribe el commit en
nodo4 (`sentinux-install esperado <commit>` → `/etc/sentinux/commit-esperado`; host de `$SENTINUX_DRIFT_HOST`, por defecto
`nodo4`). Pasa `--host <h>` a `instalar` (necesario para los drop-ins por host). Flags nuevos: `--sin-unidades`, `--sin-config`,
`--validar-hosts <archivo>`.

Parseo de `hosts.yaml`: `awk`, formato "un host por línea en estilo flow". **Ahora se valida antes de usarlo**
(`validar_hosts_yaml`, también `sentinux-deploy --validar-hosts deploy/hosts.yaml`): solo `canario:`, `hosts:` y líneas
`  nombre: { arch:, ssh:, roles:, addons: }` en UNA línea; rechaza claves desconocidas, claves repetidas, hosts duplicados,
falta de `arch`/`ssh`, comillas y estructuras multilínea (con el número de línea) en vez de perder hosts en silencio. No usa
`yq` ni python. El JSON de `estado` se emite con un formato fijo (una clave por línea, un addon por línea) para poder leerlo con `sed`.

### Probado

Con un `ssh` falso que redirige a `sentinux-install` en un árbol temporal: compilación musl real
aarch64 y x86_64, paquete, instalación en un host simulado (`nodo4`), segunda ejecución sin cambios, `--estado` con deriva en los demás hosts,
canario x86_64 fallando la prueba de humo en un host aarch64 y cortando el despliegue. **Pendiente de probar** (no probado): SSH real, `ssh-agent`
con frase de paso, firma minisign, `--instalar-deps`, reinicio real de systemd, el forced command real.

## O9/V1 Deriva en el kiosk (`sentinux-drift-check`)

Pensado para un timer en nodo4 (`deploy/units/sentinux-drift-check.{service,timer}`, cada 10 min, ejemplo con sandbox; instalación
manual, ver el runbook). **Los nodos salen de `hosts.yaml`** (copia en `/opt/sentinux/hosts.yaml`, viaja en el paquete): los hosts con
rol `agent`. Las URL y tokens no van ahí (sin IP privadas ni secretos): `/etc/sentinux/drift-nodos`, líneas `nombre url [fichero_token]`.
Un agente de `hosts.yaml` sin línea sale como `sin_configurar` (warning); una línea de `drift-nodos` que no está en `hosts.yaml` se ignora
con aviso (sin `hosts.yaml` se usan todas, modo anterior). Consulta `GET /api/version` (si falla, `GET /health` ⇒ `vivo_sin_version`) y
escribe de forma atómica `/var/lib/sentinux/drift.json`:

```json
{"version":1,"generated_at":"...","esperado":"<sha12>","nodos":[{"nombre":"nodo3","commit":"...","version":"0.3.0","estado":"ok"}],
 "notifications":[{"id":"drift-nodo3","time":"...","title":"nodo3 desfasado","body":"...","severity":"warning","source":"deploy"}]}
```

Detecta: agente caído (`critical`), commit distinto (`warning`), nodo sin URL (`warning`) y nodo sin `/api/version` (`info`). Sale con 3 si
hay algo que no sea `info`. El JSON del agente se lee con `python3` (a cualquier profundidad) o `jq`, y solo si no hay ninguno con
`sed`; las listas vacías no rompen con `set -u` en bash 4.x antiguo.
**Límite: "unidad no `enabled`" NO se puede saber por HTTP** (un agente vivo pero sin `systemctl enable` responde igual). Lo cubre
`sentinux-deploy --estado` por SSH (`habilitadas` en `sentinux-install estado`). Si se quiere en el feed, habría que añadir ese dato a
`/api/version` o a un fichero que escriba el deploy (backlog).

`notifications` tiene exactamente la forma de `FeedNotification` (`src/models/feed.rs`), de modo que **integrarlo con
`build_feed.py`** es: leer `drift.json` si existe y es reciente (< 30 min) y añadir su lista `notifications` a la del feed
antes de escribir `feed.json`. Esto no modifica `nodo4` ni `build_feed.py`.
Commit esperado: `--esperado`, o `/etc/sentinux/commit-esperado` (**ahora lo escribe `sentinux-deploy`** tras un despliegue sin errores), o el
más frecuente entre los nodos. Probado con servidores HTTP de juguete (test-install.sh): al día, desfasado, sin `/api/version`, caído,
sin URL, lista vacía.

## Preparar la máquina de build en 5 pasos (D2)

Pasos para dejar la máquina de build lista cuando su clon del repositorio está desactualizado, tiene un `sentinux-deploy` antiguo o le falta el alias SSH de algún host (por ejemplo `sx-nodo2`).
1. **Repo al día**, sin red hacia GitHub: en el equipo donde está el repositorio `git bundle create /tmp/sentinux.bundle --all` y
   `scp /tmp/sentinux.bundle build:/tmp/`; en la máquina de build
   `cd ~/proyectos/sentinux && git fetch /tmp/sentinux.bundle 'refs/heads/*:refs/remotes/bundle/*' && git checkout main && git merge --ff-only bundle/main`
   (o `git clone /tmp/sentinux.bundle ~/proyectos/sentinux` si no existe). Comprueba `git log -1`.
2. **Instalar el script del repo** (no el viejo): `install -m 0755 ~/proyectos/sentinux/deploy/sentinux-deploy ~/.local/bin/sentinux-deploy`
   (asegúrate de que `~/.local/bin` va en el `PATH` antes que cualquier copia antigua; `type -a sentinux-deploy`).
3. **`sx-nodo2`** en `~/.ssh/config` de la máquina de build, copiando el bloque de `sx-nodo3` (mismo `ProxyJump`, `IdentityFile ~/.ssh/sentinux_deploy`,
   `IdentitiesOnly yes`, `User deploy`) y cambiando `Host sx-nodo2` y `HostName` por la IP de nodo2. Comprueba `ssh sx-nodo2 estado | head -3`.
4. **Llave y herramientas**: `sentinux-deploy --init` si no existe `~/.ssh/sentinux_deploy`; `cargo --version` (toolchain musl por
   `rust-toolchain.toml`) y `sentinux-deploy --validar-hosts ~/proyectos/sentinux/deploy/hosts.yaml`.
5. **Prueba sin tocar servidores**: `sentinux-deploy --paquete x86_64,aarch64` (compila y arma los tarballs; imprime las rutas) y
   `sentinux-deploy --estado` (tabla de deriva por SSH; sale con 3 si la hay; un host sin `sentinux-install` figura como SIN ACCESO).

## Hardening de las units

Ahora vive en `deploy/units/` (ver "Unidades gestionadas (D3)") y lo instala `sentinux-install`; la tabla completa de directivas y el
razonamiento de las capacidades están en `hardening.conf`. `sentinux.service` (kiosk standalone) mantiene el endurecimiento moderado
anterior y **no** se despliega: en nodo1/nodo2 el kiosk corre por el drop-in de `kmsconvt@tty1` (`deploy/kmscon-kiosk.conf`) y no lo
cubre este hardening. No se añadió `ProtectKernelTunables` al kiosk porque escribe el brillo en `/sys/class/backlight`.

**Probar primero** (pendiente: nada de esto se ha ejecutado en un host real): 1) nodo3 (solo agente, canario); 2) nodo4; 3) nodo2 (agente + kiosk).
Mira `journalctl -u sentinux-agent -b` buscando `status=31/SYS` (syscall bloqueada), "Permission denied" nuevos o OOM. Si un addon
necesita un syscall filtrado, añade un drop-in del host con `SystemCallFilter=` o ajusta el común.

## Kiosk (`kmscon`)

`deploy/kmscon-kiosk.conf` y `deploy/kiosk.sh` son copias de lo que corre en `nodo2`. `nodo1` difiere
en la ruta (`kmscon` sin ruta) y en dos líneas de comentario de `kiosk.sh`; el runbook explica cómo igualarlo.

## CI

- Jobs con nombres estables (checks obligatorios en `main`): `fmt`, `clippy`, `tests` (núcleo y `addons/galeria`, `--locked`,
  toolchain de `rust-toolchain.toml`), `scripts` (`bash -n`, `shellcheck -S warning`, `deploy/test-install.sh`),
  `cargo-deny` (avisos, licencias, bans y orígenes de los dos manifiestos; los avisos aceptados se ignoran por id con motivo en
  `deny.toml`), `gitleaks` (secretos en el historial y el árbol) y `dco` (solo en pull requests: `Signed-off-by` en cada commit).
- `build-musl` (solo tags `v*`): matriz x86_64 (`musl-gcc`) y aarch64 (`aarch64-linux-gnu-gcc` como enlazador/CC), con
  `SENTINUX_GIT_COMMIT=${{ github.sha }}`; genera `THIRD-PARTY-LICENSES.md` (`scripts/third-party-licenses.sh`, cargo-about), sube artefactos `sentinux-linux-<arch>.tar.gz` (+ `.sha256`) y un job `release` los publica.
- **Pendiente de confirmar**: la compilación cruzada de `ring` hacia aarch64 musl con
  el gcc glibc de Ubuntu en un tag real; en la máquina de build funciona porque compila nativo en aarch64. Si falla, usar `cross` o `cargo-zigbuild`.
- El bundle de release es el de `install.sh` (instalación manual), no el tarball con MANIFEST de `sentinux-deploy`.

## Pruebas realizadas

- `cargo test --release` y `cargo clippy --release` sin avisos, en Windows y en Linux (aarch64; este último incluye los tests `cfg(unix)`).
- `deploy/test-install.sh` (más de 100 comprobaciones; ejecutado en la máquina de build, aarch64, Ubuntu 24.04 con `systemd-analyze`; en Git Bash de Windows fallan por los
  symlinks y los modos; con binario ELF real opcional): validación de argumentos e intentos de inyección, sha
  incorrecto, instalación, guardado de release, rollback automático por salud, MANIFEST manipulado/ficheros extra/commit distinto/
  symlink/ruta absoluta, revertir ida y vuelta, retención, addons-sync (gestionado vs manual), avisos de dependencias, JSON de
  estado válido (`python3 json.load`), `permisos`, binario suelto.
- `bash -n` y `shellcheck -S warning` en todos los scripts (también en CI).

## Pendiente / ideas / deudas descubiertas

- El lado servidor se instala a mano siguiendo el runbook. Un host sin `sentinux-install` no admite despliegues con el `sentinux-deploy` actual;
  el `estado` nuevo devuelve JSON (el anterior devolvía `clave=valor`): sustituir `~/.local/bin/sentinux-deploy` por el nuevo **y** instalar
  `sentinux-install` en el host son un cambio conjunto. Un `sentinux-deploy` nuevo contra un host sin `sentinux-install` se detiene con aviso.
- El alias SSH de cada host (por ejemplo `sx-nodo2`) debe existir en la máquina de build (runbook, paso 0.3). La IP `from=` de `authorized_keys` depende de cada ruta.
- La reescritura del directorio `addons/` son dos renames (no atómica del todo). Una alternativa es symlink `addons -> releases/<commit>/addons`.
- `leer_clave` y `estado` ejecutan `sentinux --version` como root en `estado`; es nuestro binario, pero conviene saberlo.
- Un fallo entre el `rename` del binario y el reinicio (p. ej. el disco lleno al escribir `VERSION`) sigue abortando por `set -e` sin
  rollback; solo el reinicio y la salud están cubiertos (D5). Un `trap ERR` general sería más completo.
- Las unidades que se quitan del repo no se borran de los hosts; `hosts/` se reemplaza entero pero `config-sync` no borra lo que antes instaló.
- `config-sync` no adopta un archivo sin marca aunque el contenido sea idéntico (primera vez en nodo2: ver "Archivos por host").
- Los tags `deploy/<host>` son locales en la máquina de build; no se empujan.
- Rotación de tokens y `LoadCredential=` siguen sin implementar (solo el runbook de permisos y `age`).
- En un equipo Windows, `rust-toolchain.toml` hace que rustup instale 1.99.1 la primera vez (tarda; `RUSTUP_AUTO_INSTALL=0` lo evita).
- El aviso de `sentinux-install` sobre commit distinto entre binario y petición solo avisa (un binario antiguo sin `+sha` es válido por compatibilidad).
