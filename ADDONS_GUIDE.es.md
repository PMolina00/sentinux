# Guía de addons de Sentinux (contrato v1)

[English](ADDONS_GUIDE.md) | **Español**

Esta guía está dirigida a quien quiera escribir, activar o desplegar addons. Describe el contrato v1 tal como lo implementa la versión 0.3.0. Los ejemplos usan una flota de cuatro hosts de ejemplo: `nodo1` (kiosk principal), `nodo2` (segundo kiosk, con la galería), `nodo3` (servidor de almacenamiento, solo agente) y `nodo4` (servidor remoto en la nube, solo agente).

Un addon es un **programa externo** (bash, python, go, un binario...) que Sentinux ejecuta.
Hay dos clases:

- **`kind: data`**: imprime un JSON con métricas y alertas; se muestra en la tarjeta
  *ADDONS Y SERVICIOS* del kiosk (y, si corre en un nodo con agente, en la vista de ese nodo).
- **`kind: view`**: una tecla del dashboard le **cede la pantalla** (la TTY entera) hasta que
  termina; luego el kiosk vuelve y redibuja.

`kind: action` existe en el modelo pero **todavía no está soportado**: se rechaza con aviso.

> **Sin addons, Sentinux se comporta exactamente igual que antes.** Si no hay carpetas,
> activaciones ni `custom_addons`, la tarjeta no aparece.

> **Detalles del contrato que conviene tener presentes al escribir addons:**
> 1. `env:` del manifiesto acepta **dos formas**: lista de nombres que se heredan del entorno
>    del kiosk (`env: [ADGUARD_ENV]`) **o** mapa `nombre: valor` (`env: {ADGUARD_ENV: /etc/sentinux/adguard.env}`).
>    El mapa sirve sobre todo en la activación del host.
> 2. Nuevo campo opcional **`max_session_sec`** para vistas (cierra la vista al vencer).
> 3. Una vista **no** recibe `SENTINUX_STATE_DIR` como `HOME` (conserva el HOME real) y
>    **sí** recibe `TERM`, `COLORTERM`, `USER`, `LOGNAME`. Los addons de datos reciben
>    `HOME=$SENTINUX_STATE_DIR` (ver Seguridad).
> 4. Cada addon (datos **y** vista) corre en su **propio grupo de procesos**; una vista además
>    pasa a ser el grupo en primer plano de la TTY (y el kiosk la recupera al volver). Al vencer
>    `max_session_sec` se mata el grupo entero (SIGTERM, 2 s de margen, SIGKILL).
> 5. Teclas: un solo carácter ASCII visible o `F2`..`F12`. La lista de teclas reservadas está
>    en [Vistas](#5-vistas-kind-view).
> 6. La activación puede llevar `enabled: false` (equivale a no existir).

---

## 1. Dónde viven y cómo se activan

```
/opt/sentinux/                         ← lo reemplaza el deploy (igual en todos los hosts)
   addons/<id>/addon.yaml + ejecutable   (catálogo: TODOS los addons)
   addons.d/                             (modo legado: scripts sueltos, api 0; solo kiosk)
/etc/sentinux/                         ← propiedad del host; el deploy no lo pisa
   addons.enabled.d/<id>.yaml            (activación + overrides)
```

**La existencia de `/etc/sentinux/addons.enabled.d/<id>.yaml` activa el addon** `<id>` del
catálogo. El archivo puede estar vacío o tener solo comentarios. Si empieza con

```
# gestionado-por: sentinux-deploy
```

lo gestiona `sentinux-install addons-sync` (a partir de `deploy/hosts.yaml`) y puede borrarlo;
los que no llevan esa línea son activaciones a mano y el deploy **no** los toca.

Overrides permitidos en la activación (todos opcionales):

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

Las rutas son configurables en `config.yaml`:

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

Agregar o quitar una activación **no** requiere reiniciar: se redescubre cada
`update_interval_sec` segundos.

Precedencia si dos fuentes usan el mismo id: activación/manifiesto > `custom_addons` > `addons.d/`.
El perdedor se ignora con un aviso en el registro (útil al migrar: el `adguard.sh` viejo de
`addons.d/` queda tapado por `addons/adguard`). Dos scripts de `addons.d/` con el mismo id
(`foo.sh` y `foo.py`): gana el primero por nombre y el otro aparece **rechazado** en la tarjeta.

## 2. Manifiesto `addon.yaml`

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

Reglas de validación (si algo falla, **ese** addon se ignora y aparece en la tarjeta como
`FALLO … rechazado: <motivo>`; el resto sigue funcionando):

- YAML válido, `id` igual a la carpeta y al nombre del archivo de activación, `api: 1`.
- El ejecutable relativo existe dentro de la carpeta (no puede usar `..`), tiene bit `+x` y
  pasa la comprobación de permisos (abajo). Una ruta absoluta o un nombre suelto (`python3`)
  se buscan en el `PATH` de la lista blanca.
- Cada ejecutable de `requires.bins` existe en el `PATH` del proceso; si falta alguno el addon
  se **rechaza** con un motivo accionable, p. ej. `missing from PATH: smartctl (install: apt install
  smartmontools)` (sale de `requires.apt`). Los nombres con `/` se comprueban como ruta.
- Nombres de `env` válidos (`[A-Za-z_][A-Za-z0-9_]*`) y sin el prefijo `SENTINUX_`.
- Vista: `key` obligatoria, válida, no reservada y no usada por otra vista.
- Los campos desconocidos se ignoran (compatibilidad hacia adelante).

## 3. Contrato de datos v1 (`kind: data`)

El addon imprime **un único JSON** por stdout y termina con código 0:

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

| Campo | Obligatorio | Notas |
|---|---|---|
| `title` | no (recomendado) | vacío ⇒ se muestra el `name` del manifiesto |
| `status` | no | `ok` (defecto), `warning`, `critical`/`error`/`fail`; cualquier otro ⇒ precaución |
| `metrics[]` | no | `label`, `value`, `status` (`ok`/`warning`/`critical`/`info`), `progress_percent` (0-100, dibuja un medidor) |
| `alerts[]` | no | `title`, `message`, `severity` (`critical`/`warning`/`info`), `key` |
| `alert` | no | una sola alerta (forma vieja); se acepta junto a `alerts[]` |
| `id` | no | **lo manda el manifiesto** (o el nombre del archivo en `addons.d/`) |
| `api` | no | informativo |

- **`key` da identidad estable a la alerta**: su id es `addon_<id>_<key>`. Sin `key` se usa el
  título normalizado (`addon_<id>_<titulo_normalizado>`), así que un título que cambia
  (`"Batería al 9 %"`) genera una alerta nueva en cada cambio: usa `key`. Por compatibilidad
  `id` dentro de una alerta se acepta como sinónimo de `key`.
- Límites de lo mostrado: título 64 caracteres, etiquetas 32, valores 64, mensaje 300;
  hasta 16 métricas y 8 alertas. **Todo texto se sanea** (se quitan ESC, CR, BEL, caracteres
  invisibles y de control bidi) antes de llegar a la pantalla.
- Si el addon falla (código ≠ 0, timeout, JSON inválido, salida demasiado grande) se conserva
  el último dato bueno **atenuado** con "hace N s" y sus alertas siguen vigentes; la tarjeta
  vuelve a la normalidad con la siguiente ejecución correcta. Un addon que nunca funcionó
  muestra `FALLO <motivo>`.
- Si hay más addons de los que caben, la tarjeta rota por páginas cada 8 s (indicador `1/3`).

Variables que recibe el addon:

| Variable | Valor |
|---|---|
| `SENTINUX_API` | versión del contrato del addon (`1`; `0` en `addons.d/`) |
| `SENTINUX_ADDON_ID` | su id |
| `SENTINUX_CONFIG_DIR` | carpeta de configuración **persistente** del host (la que contiene `addons.enabled.d`; normalmente `/etc/sentinux`). Ver más abajo |
| `SENTINUX_STATE_DIR` | carpeta privada (0700) y persistente mientras dure el arranque: `/run/sentinux/addons/<id>`; si no se puede crear, `$TMPDIR/sentinux-addons-<uid>/<id>`. Úsala para cachés y locks |
| `HOME` | igual a `SENTINUX_STATE_DIR` (datos) |
| `PATH`, `LANG`, `LANGUAGE`, `LC_*` (ALL, CTYPE, MESSAGES, NUMERIC, TIME), `TZ` | heredadas si existen |
| las de `env:` | según el manifiesto / la activación |

Nada más del entorno del kiosk llega al addon (`env_clear`).

**Contrato de configuración y estado** (para que todos los addons coincidan):

- **Configuración persistente del host** (credenciales, rutas, umbrales): `$SENTINUX_CONFIG_DIR/<id>.yaml`
  o `$SENTINUX_CONFIG_DIR/<id>.env` (`CLAVE=valor`, modo 600 si lleva secretos). Es de root y el
  deploy no la pisa (los archivos por host van en `deploy/hosts/<host>/etc/sentinux/`). El addon la
  **lee**, nunca la escribe. Ajustes pequeños que no son secretos pueden ir como `env:` en la
  activación (`/etc/sentinux/addons.enabled.d/<id>.yaml`).
- **Estado volátil** (cachés, locks, el último valor visto): `$SENTINUX_STATE_DIR` (0700, en `/run`:
  no sobrevive a un reinicio). El addon debe funcionar si el estado está vacío.
- Un addon que quiera credenciales en otra ruta la recibe por `env:` (como `ADGUARD_ENV`), y mantiene
  un valor por defecto bajo `$SENTINUX_CONFIG_DIR` (con `/etc/sentinux` si la variable no está, por
  si se ejecuta a mano).

## 4. `custom_addons` (en config.yaml)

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

El string viejo se parte por espacios (sin comillas); usa el array si un argumento lleva espacios.

## 5. Vistas (`kind: view`)

Al pulsar la tecla en el dashboard (cualquier pestaña, sin la ayuda ni el cuadro de preguntas
abiertos) el núcleo:

1. pausa el lector de teclado y espera a que suelte la terminal;
2. sale del modo raw y de la pantalla alternativa y muestra el cursor;
3. ejecuta el programa **heredando la TTY** (stdin/stdout/stderr) y espera;
4. vuelve al modo raw y a la pantalla alternativa, borra y redibuja todo, y reanuda el teclado.

Mientras tanto los colectores siguen midiendo en segundo plano (no se dibuja). Si el programa
no existe, falla (código ≠ 0) o vence `max_session_sec`, el dashboard vuelve y muestra un aviso
de error en la barra inferior. El tiempo pasado en la vista cuenta como actividad (no salta el
salvapantallas al volver). Un Ctrl+C dentro de la vista no cierra el kiosk.

Las teclas registradas aparecen en la barra inferior (si caben) y en la ayuda (`?`, sección
ADDONS).

**Teclas reservadas** (del núcleo): `q Q c C s S k j a x p / ? + = - _ espacio 0-9 h l r R`,
`F1`, y todas las no imprimibles (Tab, Esc, Enter, flechas...). Ctrl/Alt + tecla nunca activan
una vista.

Entorno de una vista: la lista blanca de datos + `TERM`, `COLORTERM`, `NO_COLOR`, `HOME`,
`USER`, `LOGNAME` + `env:` + `SENTINUX_*`. `current_dir` = carpeta del addon.

Notas para kmscon / kiosk físico: la TTY es la del kiosk. Para reproducir vídeo en DRM conviene
usar otra VT (`openvt`/`chvt`) y volver; **no está verificado todavía bajo kmscon**. Ctrl+Z en
la vista detendría también al kiosk (la terminal está en modo cocido): evítalo en el programa.

## 6. Seguridad

Para **todos** los addons (también los de `addons.d/`):

- `env_clear()` + lista blanca (§3); stdin nulo (datos); `current_dir` = carpeta del addon.
- stdout acotado (`max_output_bytes`): se lee por partes y si se pasa se corta y se mata al
  addon. stderr: se guardan 4 KiB (la primera línea aparece en la tarjeta si falla).
- Timeout por addon; al vencer se mata **el grupo de procesos completo** (en Linux cada addon,
  de datos o de vista, corre en su propio grupo, así que los procesos que lance en segundo plano
  también mueren), y `kill_on_drop` por si se cancela la tarea (recarga de configuración).
  Un proceso que se desvincule a propósito (`setsid`, p. ej. el hijo de `openvt -w`) escapa del
  grupo: el addon debe esperarlo o limpiarlo él mismo.
- **Límites de recursos** (Linux, addons de datos de manifiesto): `RLIMIT_AS` = `max_memory_mb`
  (1024 MiB por defecto; un `python3` normal usa mucho menos) y `RLIMIT_NPROC` = `max_procs`
  (sin tope por defecto: cuenta los procesos de todo el uid, así que solo es útil con un `run_as`
  dedicado). Se fijan en el hijo antes del `exec`; si el addon los supera, falla (malloc/fork
  devuelven error) y se muestra como un fallo más. Los `custom_addons` y el modo legado no llevan
  límites. Sin `systemd-run`/cgroups: no hay límite de CPU.
- Nunca hay dos ejecuciones del mismo addon a la vez, y como mucho `max_concurrency` en total.
- **Permisos** (Linux): el archivo de activación, la carpeta de activaciones, el catálogo, la
  carpeta del addon, su `addon.yaml` y su ejecutable, y en modo legado la carpeta `addons.d/` y
  cada script, deben pertenecer a **root o al usuario del proceso** y **no** ser escribibles por
  grupo ni otros. Si no, se rechazan con aviso visible (poder escribir ahí equivaldría a
  ejecutar código como el kiosk). Corregir: `chown root: <ruta> && chmod go-w <ruta>`.
- **`HOME` = carpeta de estado** para los addons de datos: así no leen los dotfiles del usuario
  del kiosk (por ejemplo un `~/.netrc` con credenciales que `curl` usaría solo) ni ensucian /root.
- **`addons.run_as: <usuario>`** (Linux, opcional): uid/gid de ese usuario para todos los
  addons, **con sus grupos suplementarios** (`initgroups`: un usuario en `video`/`render` puede
  abrir `/dev/dri`). Un addon concreto puede fijar otro
  usuario con `run_as:` en **su archivo de activación**
  (`/etc/sentinux/addons.enabled.d/<id>.yaml`), que prevalece sobre el global; si ese usuario no
  existe solo ese addon se niega a arrancar (con el motivo en la tarjeta). Requiere crear el
  usuario en el host:
  ```sh
  useradd --system --no-create-home --shell /usr/sbin/nologin sentinux-addon
  ```
  y que Sentinux corra como root (si no corre como root ni como ese usuario, no puede cambiar de usuario: el addon no se ejecuta y se muestra el aviso; `run_as` falla cerrado). Si el usuario no existe, **no se ejecuta ningún addon** y se avisa. Ojo: archivos
  de credenciales en modo 600 de root (p. ej. `/etc/sentinux/adguard.env`) dejan de ser
  legibles: dáselos al grupo del usuario (`chgrp sentinux-addon …; chmod 640 …`).
- El **agente** (`--agent`) solo ejecuta addons `kind: data` activados en `/etc/sentinux` o en
  `custom_addons`, **nunca** `addons.d/` ni vistas; los ejecuta por intervalo (nunca por
  petición HTTP) y publica el último resultado en `/api/status`, campo opcional `addons`.

## 7. Addons en nodos remotos

Un nodo con `sentinux --agent` y addons de datos activados los incluye en `/api/status`
(`"addons": [...]`, ausente si no hay; no cambia `protocol`). El kiosk:

- los sanea (y acepta como mucho 16 por nodo) y los muestra en la vista del nodo (tarjeta
  ADDONS bajo procesos y contenedores);
- convierte sus alertas en alertas del kiosk con id `addon_<nodo>_<id>_<key>` y título
  `[Nombre del nodo] …`.

Un kiosk viejo ignora el campo; un kiosk nuevo con un agente viejo simplemente no ve addons.

## 8. Ejemplo completo

`addons/adguard/` en el repo:

```
addons/adguard/addon.yaml   (manifiesto, ver §2)
addons/adguard/run          (sh + python3; credenciales: $ADGUARD_ENV, $SENTINUX_CONFIG_DIR/adguard.env
                             o, por compatibilidad con el legado, /opt/sentinux/adguard.env)
```

Activarlo a mano en un host:

```sh
sudo install -d -m 755 /etc/sentinux/addons.enabled.d
echo 'env: { ADGUARD_ENV: /etc/sentinux/adguard.env }' | sudo tee /etc/sentinux/addons.enabled.d/adguard.yaml
```

o con el deploy: añadir `adguard` a `addons:` del host en `deploy/hosts.yaml`.

Vista de prueba: `addons/demo-vista/` (tecla `v`) muestra el entorno y espera una tecla.

Probar un addon de datos a mano, con el mismo entorno mínimo:

```sh
cd /opt/sentinux/addons/adguard
env -i PATH=/usr/bin:/bin SENTINUX_API=1 SENTINUX_ADDON_ID=adguard ./run | python3 -m json.tool
```

## 9. Modo legado (`addons.d/`, api 0) y compatibilidad

Sigue funcionando para no romper instalaciones existentes, con estas reglas (**cambio
incompatible**, ver CHANGELOG):

- Solo se ejecutan archivos con **bit de ejecución** (`chmod +x`). Quitar el bit es la forma
  de desactivar un script (se anota un aviso en el registro).
- Se ignoran ocultos (`.x`), copias (`x~`) y las extensiones `.bak .md .env .json .yaml .yml
  .txt .conf .old .orig .swp .tmp .disabled .dist .rej .log` y `*.dpkg-*`.
- Permisos como en §6; orden determinista por id; id = nombre hasta el primer punto en
  minúsculas.
- Timeout 2 s, salida 16 KiB, intervalo `update_interval_sec`, entorno limpio (§3).
- El payload se interpreta con el contrato v1 (así que `id` ya no es obligatorio y `alerts[]`
  funciona: `ejemplo_ups.sh` y las alertas de `bateria.sh` vuelven a funcionar).

### Migrar un script legado a manifiesto

Los pasos son los mismos para cualquier host que tenga scripts sueltos en `addons.d/`:

1. Crear `addons/<id>/` con el script como `run` (`chmod +x`) y un `addon.yaml` (`api: 1`,
   `command: ["./run"]`, el `interval_sec` que necesite, `env:` para lo que leía del entorno).
2. Quitar la caché/`flock` manuales si solo servían para no correr cada 10 s: ahora el
   intervalo es por addon y nunca se solapan dos ejecuciones. Guardar estado en
   `$SENTINUX_STATE_DIR`.
3. Sacar las credenciales del script a un archivo del host en `/etc/sentinux/` y pasarlo por
   `env:` en la activación.
4. Activarlo (`hosts.yaml` o `/etc/sentinux/addons.enabled.d/<id>.yaml`) y borrar el script de
   `addons.d/` (mientras exista, queda tapado con un aviso).

**Ya migrados en el repo:** `adguard` y `respaldo-nube` (a partir de los scripts de ejemplo
`addons.d/adguard.sh` y `addons.d/respaldo-nube.sh`). El id legado es el nombre de archivo hasta
el primer punto, así que coincide con el del manifiesto y el v1 **tapa** al legado (aviso en el
registro, sin fila roja). Diferencias respecto del legado:

| | legado | v1 |
|---|---|---|
| adguard: caché | `/run/sentinux-adguard.json` 60 s | ninguna: `interval_sec: 60` |
| adguard: credenciales | `/opt/sentinux/adguard.env` | `$ADGUARD_ENV` > `$SENTINUX_CONFIG_DIR/adguard.env` > `/opt/sentinux/adguard.env` |
| adguard: fallo | exit 3 (no cachear) + `alert` | exit 0 + `alerts[]` con `key: caido`; timeout HTTP 2 s |
| respaldo-nube: caché y lock | `/run/sentinux-respaldo-nube.{json,lock}` | `$SENTINUX_STATE_DIR/respaldo-nube.{json,lock}` |
| respaldo-nube: origen | fijo `/mnt/storage/medios/.sentinux/respaldo-nube.json` | igual, o `$RESPALDO_NUBE_SRC` |
| respaldo-nube: aviso de datos viejos | `alert` sin clave | `alerts[]` con `key: sin_datos` |
| ambos | corren cada 10 s (sin intervalo propio) | `interval_sec` 60 / 30, `timeout_ms` 5000, `api: 1` |

Tras activar el v1 (`addons: [adguard, respaldo-nube]` en `hosts.yaml` para ese host) basta borrar los
`.sh` de `addons.d/` (y el `/opt/sentinux/adguard.env` puede moverse a `/etc/sentinux/`).

## 10. Addons del repo (catálogo `addons/`)

| id | clase | para qué | host(s) | requiere | configuración |
|---|---|---|---|---|---|
| `adguard` | datos | consultas DNS y bloqueos de AdGuard Home | nodo1 | `python3` | `adguard.env` (§8) |
| `respaldo-nube` | datos | resumen del respaldo cifrado a Google Drive (lee el JSON de nodo3 por NFS) | nodo1 | `flock`, `timeout` | `RESPALDO_NUBE_SRC` |
| `restic` | datos | estado de los respaldos de nodo3 (timers y servicios systemd) | nodo3 | `python3`, `systemctl` | `RESTIC_*` |
| `smart` | datos | salud SMART por disco y uso de las ramas de almacenamiento | nodo3 (y cualquiera) | `python3`, `smartctl` (smartmontools), root | `SMART_*` |
| `galeria` | vista (tecla `g`) | explorador de imágenes/vídeo que reproduce con `mpv` en DRM | nodo2 | `mpv`, `openvt` (`kbd`), opc. `chafa`, `ffprobe` | `/etc/sentinux/galeria.yaml` |
| `demo-vista` | vista (tecla `v`) | prueba de "ceder la pantalla" | cualquiera | `bash`, `stty` | |

**Activar en cada host** (a mano o con `addons:` de `deploy/hosts.yaml`, que crea la activación
marcada `# gestionado-por: sentinux-deploy`):

```sh
sudo install -d -m 755 /etc/sentinux/addons.enabled.d
sudo touch /etc/sentinux/addons.enabled.d/<id>.yaml      # nodo1: adguard, respaldo-nube
                                                          # nodo3: restic, smart
                                                          # nodo2: galeria
```

Las instrucciones de cada uno están en `addons/<id>/README.es.md`. Con el agente (nodo3, nodo2,
nodo4) solo se ejecutan los de datos; las vistas solo existen en el kiosk.
