# Galeria (addon `kind: view`)

[English](galeria.en.md) | **Español**

Nota de desarrollo para quien mantenga o modifique el addon `galeria`. Describe lo ya implementado (modulos, decisiones y supuestos) y recoge los pendientes y lo no verificado del proyecto. Los ejemplos usan una flota de hosts de ejemplo: `nodo2` es el segundo kiosk, el que tiene la galeria.

Codigo: `addons/galeria/` (Cargo independiente, `[workspace]` vacio). Guia general de addons: `ADDONS_GUIDE.md`.

## Que hay
Modulos: `config` (YAML + estado), `fsx` (confinamiento, listado, conteos), `player` (argumentos mpv, estrategias),
`preview` (chafa -> lineas Ratatui por parser SGR, ffprobe), `app` (estado/teclas), `ui` (render), `main` (bucle, panic hook).
Dependencias: ratatui 0.29, crossterm 0.28, serde, serde_yaml. Sin tokio. Binario release ~0,8 MB (aarch64, LTO, strip).

## Decisiones
- Colores: solo los 16 ANSI, sirven en cualquier terminal/kmscon sin logica de fallback. No se leen los temas del nucleo (proceso aparte); coherencia visual: cabecera con chip cian, marcos grises, pie con teclas.
- Confinamiento: `canonicalize` + `starts_with` por componentes (`/mnt2` no cae en `/mnt`). Se aplica al navegar, al listar (symlinks que escapan se ocultan) y de nuevo justo antes de reproducir.
- Vista previa y ffprobe se calculan solo cuando no hay teclas (poll 200 ms), un archivo a la vez, con cache de una entrada. Sincrono: chafa en una imagen enorme puede congelar un instante en equipos modestos.
- Polling del mtime de la carpeta cada `poll_secs` (3). Un mtime de directorio no detecta cambios de contenido de un archivo ya existente (solo altas/bajas).
- Esc en galeria vuelve al navegador; Esc/q en el navegador sale. `q` siempre sale.
- `panic = "abort"` en release con hook que restaura la terminal antes.
- Las ordenes de openvt: `openvt -s -w -c N -- mpv ...`; tras terminar se hace `chvt return_vt` best-effort.

## Supuestos adicionales (configurables)
- Activacion: `/etc/sentinux/addons.enabled.d/galeria.yaml`; el id sale del nombre del fichero (sin campo `id`),
  contenido `enabled: true` (o vacio); `addons-sync` la crea con la marca `# gestionado-por: sentinux-deploy`. El kiosk
  la relee cada `addons.update_interval_sec`; en nodo2 corre bajo `kmsconvt@tty1`.
- VT de reproduccion `2`, retorno `1` (config `vt`, `return_vt`).
- Ruta de config (primer archivo existente): `$GALERIA_CONFIG`, `$SENTINUX_CONFIG_DIR/galeria.yaml`, `/etc/sentinux/galeria.yaml`, `$SENTINUX_STATE_DIR/../galeria.yaml` (legado), `~/.config/sentinux/galeria.yaml`. Campo `vo` (defecto `drm`; `sdl` para GPUs sin DRM atomic) y estado en `$SENTINUX_STATE_DIR/galeria.yaml`.
- `requires: { bins: [mpv, openvt], apt: [mpv, kbd] }`; `chafa` no esta en requires (opcional). `openvt`/`chvt` vienen
  de `kbd`, que esta en la lista cerrada de sentinux-install (`curl mpv chafa jq kbd`); `kbd` no tiene un binario con su
  nombre, por eso `--instalar-deps` mira tambien `dpkg-query`.

## Segunda iteracion: errores de mpv y aviso de decodificacion
- **A2a, errores de mpv visibles.** `player::run(cfg, cmd, log)` redirige el stderr del proceso lanzado (openvt, o mpv en
  `directo`) a `$SENTINUX_STATE_DIR/mpv.log` y `build_cmd_logged` anade `--log-file=<mismo archivo>` justo antes del `--` de
  mpv (con `openvt` el stdio de mpv es la VT, asi que el stderr heredado no basta). Si el codigo de salida no es 0,
  `failure_message` mete en `app.error` (barra de estado, una linea recortada) las ultimas 3 lineas utiles de la cola
  (16 KiB) del log: primero las de error (`[e]`/`[f]`, "failed", "denied"...), sin marcas de tiempo, la ultima delante
  porque la barra recorta por la derecha. Tests: `player::tests::{cola_del_log_*, run_deja_stderr_en_el_log_y_lo_resume, log_*}`.
- **A4, aviso de decodificacion por software.** `preview::ffprobe_video` (`-select_streams v:0 -show_entries
  stream=codec_name,width,height -of default=noprint_wrappers=1`) + `preview::playback_warning(cfg, info)` (logica pura).
  Config: `sw_decode_max_height` (por defecto `null` = sin aviso; en un equipo modesto como `nodo2` convendria fijarlo en 720) y `warn_codecs` (`hevc, av1, vp9`).
  Avisa si altura > maximo **o** codec en la lista, nunca si `sw_decode_max_height` es `null`. En `main::play` se
  comprueban hasta 8 videos de la seleccion (los de extension de video); el aviso se imprime en la consola 1,5 s antes de
  lanzar mpv, se reproduce igual y queda en la barra de estado (`app.notice`) si mpv no falla. ffprobe sincrono: ~50 ms por
  archivo local; en NFS lento podria notarse (limite de 8).
- `build_cmd` queda solo para tests; el codigo usa `build_cmd_logged`.
- Cierre de mpv por `max_session_sec`: el nucleo mata ahora el grupo de procesos de la vista, pero el hijo de `openvt -w`
  hace `setsid` y **no** pertenece a ese grupo: si la sesion vence en mitad de un video con la estrategia `vt`, mpv puede
  seguir en la otra VT. Pendiente del proyecto: no poner `max_session_sec` en la galeria, o matar mpv por VT/`chvt` al volver.

## No verificado (pendientes del proyecto)

- Comportamiento de `mpv --vo=drm` bajo kmscon (si kmscon suelta el DRM master al cambiar de VT, si vuelve a tty1 limpio, si hace falta `directo`). No se pudo probar sin mpv ni un kiosk real. Es el riesgo principal.
- Rendimiento real en un equipo modesto (720p H.264 por software).
- La cesion de terminal por el nucleo; solo se ejecuto el binario en tests, no un TTY real: raw mode/alternate screen y el ciclo play->restaurar no tienen test automatizado.
- chafa y ffprobe nunca se ejecutaron (parser SGR probado con texto sintetico).

## Pendientes / ideas
- Navegacion en carpetas con miles de archivos (list_dirs cuenta medios de cada subcarpeta al entrar: coste O(subcarpetas*archivos)).
- Anchura Unicode de nombres (se recorta por numero de chars, no por ancho de celda).
- Reproduccion de playlist con muchos archivos: se pasan como argumentos; usar `--playlist=` si supera ARG_MAX.
- Vista previa asincrona (hilo) y miniatura de frame de video (ffmpeg).
- Bloqueo/visibilidad de la tecla `g` si faltan deps (lo debe hacer el nucleo con `requires`).
- Falta tipo de entrada para borrar/renombrar (a proposito: solo lectura).

## Verificacion
La suite de tests de `addons/galeria/` (`cargo test`) y `cargo clippy --all-targets -- -D warnings` pasan en el CI; el test de symlinks solo corre en Linux. El binario release ocupa menos de 1 MB (aarch64, LTO, strip).
