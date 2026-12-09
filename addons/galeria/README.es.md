# sentinux-galeria

[English](README.md) | **Español**

Los ejemplos usan una flota de cuatro hosts: `nodo1` (kiosk principal con panel físico), `nodo2` (segundo kiosk, con la galería), `nodo3` (servidor de almacenamiento, solo agente) y `nodo4` (servidor remoto en la nube, solo agente). Este addon está pensado para `nodo2`.

Addon de vista (`kind: view`, tecla `g`) de Sentinux: explorador de medios en consola,
galeria con vista previa (chafa, opcional) y reproduccion con `mpv --vo=drm`.
Programa Rust independiente (no forma parte del workspace raiz).

```
cd addons/galeria && cargo build --release --locked   # -> target/release/sentinux-galeria
```

`sentinux-deploy` lo compila para cada target musl y en el paquete (`/opt/sentinux/addons/galeria/`)
solo viajan `addon.yaml`, `galeria.example.yaml`, este README y el binario `sentinux-galeria` (0755).

Dependencias del sistema: `mpv` (obligatoria), `kbd` (openvt, estrategia `vt`), `chafa` y `ffprobe` (opcionales).
`sentinux-deploy --instalar-deps` instala `mpv` y `kbd` (lista cerrada de `sentinux-install`).

## Activacion
`/etc/sentinux/addons.enabled.d/galeria.yaml` (el id es el nombre del fichero; sin campo `id`):

```
enabled: true
```

En la flota lo crea `sentinux-install addons-sync` (con la marca `# gestionado-por: sentinux-deploy`) si el host
tiene `galeria` en `addons` de `deploy/hosts.yaml`. Requiere `addons.enabled: true` en config.yaml. No hace falta
reiniciar: el kiosk relee las activaciones cada `addons.update_interval_sec`; en `nodo2` el kiosk corre bajo
`kmsconvt@tty1` (`systemctl restart kmsconvt@tty1` para forzarlo).

## Teclas
- Navegador: `Enter`/`l` entrar, `Backspace`/`h` subir, `Tab` cambiar de raiz, `o`/espacio abrir galeria de la carpeta, `.` ocultos, `q`/Esc salir.
- Galeria: `Enter` reproducir seleccionado, `p` presentacion de imagenes, `l` todo en bucle, `r` aleatorio, `s` orden nombre/fecha, `Esc` volver a carpetas, `q` salir (vuelve a Sentinux, codigo 0).
- mpv: `q` salir, espacio pausa, flechas buscar.

## Configuracion
Ver `galeria.example.yaml`. Busqueda: `$GALERIA_CONFIG`, `$SENTINUX_CONFIG_DIR/galeria.yaml`, `/etc/sentinux/galeria.yaml`, `$SENTINUX_STATE_DIR/../galeria.yaml`, `~/.config/sentinux/galeria.yaml`. Campo `vo` (defecto `drm`, `sdl` en GPUs sin DRM atomic); sin archivo, defaults.
Ultima carpeta: `$SENTINUX_STATE_DIR/galeria.yaml` (o `~/.config/sentinux/galeria-estado.yaml`).

Registro de mpv: `$SENTINUX_STATE_DIR/mpv.log` (`/run/sentinux/addons/galeria/mpv.log`; sin esa variable,
`<temp>/sentinux-galeria-mpv.log`). Recibe el `--log-file` de mpv y el stderr de `openvt`/mpv; se trunca en cada
reproduccion. Si mpv sale con codigo != 0, la barra de estado muestra las ultimas 2-3 lineas utiles (las de error primero).

Avisos de rendimiento (`sw_decode_max_height`, `warn_codecs`, ver `galeria.example.yaml`): con `ffprobe` instalado y
`sw_decode_max_height` definido, antes de reproducir un video se avisa (mensaje "may stutter on this machine") si su
altura lo supera o su codec esta en la lista (defecto `hevc, av1, vp9`); se reproduce igual. Apagado por defecto.

Estrategias: `vt` (default) lanza `openvt -s -w -c N -- mpv ...` porque kmscon tiene el DRM master de tty1; `directo` usa la misma TTY.

Seguridad: las rutas se resuelven con `canonicalize` y deben estar bajo una raiz canonica (symlinks y `..` que escapan se descartan). mpv se lanza con array de argumentos, sin shell, con las rutas tras `--`.

Decisiones y pendientes: [`docs/dev/galeria.es.md`](../../docs/dev/galeria.es.md).
