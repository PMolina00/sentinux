# Changelog

[English](CHANGELOG.md) | **Español**

Todos los cambios notables de este proyecto se documentan en este archivo.

El formato se basa en [Keep a Changelog](https://keepachangelog.com/es-ES/1.1.0/) y el proyecto sigue el [Versionado Semántico](https://semver.org/lang/es/).

Los nombres `nodo1` a `nodo4` que aparecen en las entradas son hosts de ejemplo de una flota de cuatro equipos.

## [Sin publicar]

## [0.3.1] - 2026-12-09

Primera versión pública. Sentinux es un monitor de terminal para grupos pequeños de servidores Linux: un panel kiosk a pantalla completa con salvapantallas ambiental, un agente HTTP para los demás servidores, un sistema de addons, scripts de despliegue para flotas y binarios estáticos x86_64 y aarch64. La 0.3.0 solo se usó internamente.

### Seguridad

- Cuando Sentinux se ejecuta como root, `config.yaml` solo se carga si es de root y no es escribible por grupo ni otros (comprobado sobre el archivo abierto). Antes, `sudo sentinux` en una carpeta escribible por otro usuario podía ejecutar como root los `custom_addons` de ese usuario. El agente no arranca; el kiosk arranca con valores por defecto y una alerta.
- Dependencias actualizadas a versiones sin avisos conocidos: serde_json 1.0.157, url 2.5.9, quinn-udp 0.5.16, serde 1.0.230, pin-project-lite 0.2.19. `chrono` (sin mantenimiento, sin vulnerabilidad) queda como excepción aceptada en `deny.toml` y `.cargo/audit.toml`.
- `SECURITY.es.md` describe el modelo de amenazas: agente HTTP sin cifrar solo para LAN/VPN, agente como root y sus capacidades, el proxy `ask` y las pasarelas con herramientas, acceso físico al kiosk.

### Cambiado

- **El clima viene desactivado por defecto** y no hay ciudad por defecto; las coordenadas de ejemplo son neutras. Con datos, la tarjeta muestra la atribución «Weather data: Open-Meteo.com (CC BY 4.0)» (el salvapantallas muestra «Open-Meteo» en su rótulo). El README avisa de que la API gratuita de Open-Meteo es para uso no comercial.
- El `config.yaml` de ejemplo está en inglés, usa `language: en` e iconos Unicode (sin Nerd Fonts en una TTY) y no tiene rutas de la red del autor. `events.yaml` tiene fechas futuras.
- El asistente dice «Preguntar al asistente» en lugar del nombre de un producto de terceros; el prompt de sistema por defecto de `ask` es neutro.
- `install.sh` y `get-sentinux.sh` muestran sus mensajes en inglés.
- Licencia: **MIT OR Apache-2.0** (`LICENSE-MIT`, `LICENSE-APACHE`).
- Los paquetes de release incluyen `THIRD-PARTY-LICENSES.md` (generado con cargo-about) y los dos ficheros de licencia.
- Jobs de CI con nombres estables: `fmt`, `clippy`, `tests`, `scripts`, `cargo-deny`, `gitleaks`, `dco`.
- El idioma de la interfaz es inglés por defecto cuando `config.yaml` no define `language`.
- Los valores de almacenamiento incorporados vigilan solo `/`; el montaje de red `/mnt/storage`, propio de un sitio concreto, ya no genera una alerta crítica falsa en una máquina limpia.
- `--config` apuntando a un archivo inexistente es ahora un error (código 2) en ambos modos; sin `--config`, un `config.yaml` ausente sigue significando "usar los valores por defecto".
- `--help` describe un monitor de terminal y la confirmación de `q`.
- Los manifiestos de addons usan nombres visibles en inglés; el `events.yaml` de ejemplo de la raíz usa fechas muy lejanas.
- La documentación de contribución ya no menciona identificadores internos de historias; los comentarios y los mensajes de commit van en inglés.

### Añadido

- README: privacidad y conexiones salientes, política de IA, aviso de marcas y de no afiliación.
- CONTRIBUTING: pull requests con aprobación del dueño, firma DCO obligatoria, política de IA. `.github/CODEOWNERS` y plantilla de pull request con declaración de IA, tests ejecutados y alcance.

### Corregido

- Las alertas que genera el evaluador (discos, temperatura, CPU, RAM, red, Docker, nodos remotos) ahora siguen `language`; con `language: es` seguían saliendo en inglés.
- La tarjeta de clima ya no se dibuja cuando el clima está desactivado (el valor por defecto); antes mostraba «0.0 °C» sin datos, y ahora el calendario ocupa su espacio.

## [0.3.0] - 2026-11-10

### Añadido

- Manifiesto de addons `addon.yaml` (`id`, `api`, `kind: data|view`, `command` array, `interval_sec`, `timeout_ms`, `max_output_bytes`, `env`, `key`, `requires`) y activación por host en `/etc/sentinux/addons.enabled.d/<id>.yaml` (con overrides; la cabecera `# gestionado-por: sentinux-deploy` la usa el deploy). Config nueva: `addons.enabled_dir`, `addons.catalog_dir`, `addons.run_as`, `addons.max_concurrency`. Agregar o quitar addons no requiere reiniciar (addons v1, ver `ADDONS_GUIDE.es.md`).
- Ejecución acotada para todos los addons: timeout por addon que mata el grupo de procesos, `kill_on_drop`, stdin nulo, tope de salida, semáforo de concurrencia (2), `SENTINUX_API`, `SENTINUX_ADDON_ID`, `SENTINUX_STATE_DIR`, y `addons.run_as` (requiere crear el usuario en el host).
- Contrato v1 de addons: `id` opcional, `alerts[]` además de `alert`, `alert.key` para alertas con id estable (`addon_<id>_<key>`), saneado de todo texto. `ejemplo_ups.sh` y las alertas de `bateria.sh` vuelven a funcionar.
- La tarjeta de addons muestra el dato obsoleto atenuado con "hace N s" y rota por páginas en lugar de cortar en 3; los addons rechazados aparecen con su motivo.
- Addons de vista (`kind: view`): su tecla cede la pantalla al programa y al terminar se vuelve al dashboard; aparecen en la barra inferior y en la ayuda. Ejemplo `addons/demo-vista` (tecla `v`).
- El agente ejecuta los addons de datos de su host (activados o `custom_addons`, nunca `addons.d/`) por intervalo y los publica en `/api/status` (`addons`, opcional, sin cambiar `protocol`); el kiosk los muestra en la vista del nodo y genera sus alertas.
- `custom_addons[].command` acepta también un array (sin shell); se mantiene el string.
- Addon `addons/adguard` (migrado de `addons.d/adguard.sh`, que queda obsoleto).
- Versionado del protocolo del agente: `/api/status` incluye `protocol` y `agent_version`; nuevo `GET /api/version`; cabecera `X-Sentinux-Protocol`. El kiosk avisa de forma discreta si el agente tiene otro protocolo o versión.
- El agente limita conexiones por IP (8), POST por IP (20/min) y responde 503 al instante si está saturado; registra en stderr los 401/403/429/503 con la IP (limitado a 10 líneas/10 s).
- El kiosk acota a 256 KB las respuestas de `/api/status` y `/api/feed`, consulta hasta 8 nodos a la vez, espacia los reintentos de nodos caídos (backoff con jitter, "reintento en N s") y conserva sus últimas métricas.
- Despliegue trazable (`deploy/`, ver `deploy/INSTALAR-LADO-SERVIDOR.es.md`): `sentinux-install` (lado servidor con verificación sha256/firma, releases, rollback automático por `/health`, `addons-sync`), nuevo `sentinux-deploy` con `deploy/hosts.yaml` (incluye nodo2), canario y deriva en `--estado`, `sentinux-drift-check`, plantillas sudoers/authorized_keys y runbook `deploy/INSTALAR-LADO-SERVIDOR.es.md`.
- `--version` muestra `0.3.0+<sha12>` (`build.rs`, `src/version.rs`); `rust-toolchain.toml` fija Rust 1.99.1; `Cargo.lock` se versiona.
- Perfil release con LTO thin y `strip` (binario ~42 % más pequeño); units systemd con hardening adicional; CI con `cargo audit` y builds musl x86_64+aarch64 en tags.
- Temas `sec9` (por defecto), `neotokyo`, `wired` (claro), `bebop` y `valkyrie`. Los temas anteriores siguen disponibles.
- `ui.color_mode` (`auto`, `truecolor`, `256`, `16`, `mono`); se respeta `NO_COLOR`.
- `ui.jp_echo` (ecos en japonés, apagado: la fuente del kiosk no tiene kanji), `ui.scanlines` (líneas de barrido, apagado) y `ui.paint_background` (fondo del tema, encendido).
- Temperatura de disco y medidor de progreso de addons cuando el dato existe.
- `ui.allow_quit` (por defecto `true`): con `false`, `q`/`Esc` no cierran el kiosk.
- `log_file` (opcional): archivo donde se anotan los avisos de ejecución.
- Recarga de configuración en caliente: guardar en el editor (`c` → `s`) aplica **toda** la configuración (intervalos, nodos, clima, tema, idioma, addons, feed) sin reiniciar. En el editor, `R` relee `config.yaml` de disco y lo aplica; `Ctrl+R` reinicia el proceso (exec del mismo binario, solo Linux).

### Cambiado

- **Incompatible:** el agente (`sentinux --agent`) ya NO arranca si `agent.bind_address` no es loopback (por defecto `0.0.0.0`) y no hay `agent.api_token`. Requisito de despliegue: todos los nodos con agente deben tener `agent.api_token` configurado y el mismo token en `remote_nodes.servers[].token` del kiosk ANTES de actualizar el binario. Salida de emergencia, bajo tu propio riesgo: `agent.allow_insecure_no_token: true`.
- **Incompatible:** puerto por defecto del agente 9090 -> 9095 cuando `agent.port` no está en el config (el `config.yaml` de ejemplo ya usaba 9095).
- **Incompatible:** addons legados (`addons.d/`): en Linux solo se ejecutan los archivos con **bit de ejecución** (`chmod +x`); se ignoran las extensiones `.bak .md .env .json .yaml .yml .txt .conf .old .orig .swp .tmp .disabled .dist .rej .log` y `*.dpkg-*`; se rechazan (con aviso en la tarjeta) los scripts o la carpeta escribibles por grupo/otros o de un propietario distinto de root o del usuario del proceso. Además corren con entorno limpio (lista blanca: `PATH`, `LANG`, `LC_*`, `TZ`; `HOME` = carpeta de estado) y stdout limitado a 16 KiB. Antes de actualizar: `chmod +x` a los scripts que deban seguir corriendo, `chmod go-w` a la carpeta y a los scripts, y pasar por `env:` lo que leyeran del entorno.
- Primera publicación como código abierto: los ejemplos, fixtures y documentos usan hosts y direcciones genéricas.
- Interfaz rediseñada con el sistema visual DENNŌ: paneles con esquineros, cabecera con código de canal (`SYS.01`, `NET`, `NOD.02`…) y regla; medidores segmentados que avisan con palabra (ALTO desde 75 %, LÍMITE desde 90 %); lámparas de estado con palabra fija (EN LÍNEA, ACTIVO, PROCESANDO, PRECAUCIÓN, FALLO, EN ESPERA); lecturas con ceros a la izquierda (`PING 0014 ms`); banner de peligro con franjas para alertas críticas.
- Cabecera con pestañas numeradas (`01 LOCAL │ 02 NODO3 …`) y marca de nodo caído; barra de teclas con chips.
- Asistente: la IA en el color de señal y el operador en el de texto; indicador PROCESANDO con escáner mientras espera; tareas con ATRASADA / VENCE HOY / MAÑANA; confirmación de tarea como banner (Esc la cancela sin salir).
- Salvapantallas: reloj de bloques en señal con `:` que parpadea a 1 Hz y línea de sesión (`SESIÓN 304 · SÁBADO 31 OCT`); indicador de página.
- Editor de configuración: interruptores `[ OFF │ ON ]`, listas `‹ valor ›` y muestra de colores del tema.
- Un nodo caído dice FALLO (antes DESCONECTADO) en las tarjetas y vistas de nodos.

### Corregido

- RAM caché lee `Cached`+`Buffers`+`SReclaimable` de /proc/meminfo (antes ~0); la temperatura de CPU elige el sensor correcto (coretemp Package, k10temp, x86_pkg_temp, cpu_thermal; luego acpitz; descarta batería, wifi y nvme) y ordena thermal_zone por número; se cuentan los contenedores Docker detenidos (`all=1`); la probabilidad de lluvia es la real de Open-Meteo (`precipitation_probability_max`) y no se deriva de los mm.
- La pantalla ya no se congela con un nodo caído, un NFS colgado, el clima o un addon lento: todos los colectores corren en segundo plano y el primer frame se dibuja enseguida.
- Un NFS colgado ya no acumula hilos: se marca "Colgado" y no se vuelve a consultar hasta que la lectura anterior termine. Los discos se leen con `statvfs` sobre la ruta configurada.
- Docker se consulta solo por el socket, con plazo total; se quitó el respaldo `docker ps` sin timeout. `brightnessctl` y `setterm` tienen plazo y no frenan el bucle.
- El lector de teclado se recupera de errores (reintento con espera creciente) y avisa en pantalla.
- SIGTERM/SIGINT restauran la terminal, el brillo y la consola al salir.
- El clima sin red ya no escribe sobre la pantalla.
- La configuración se guarda en la ruta de `--config` y de forma atómica (temporal 0600 + fsync + rename). Si `config.yaml` no parsea: el kiosk arranca con valores por defecto, alerta crítica fija y guardado bloqueado (no pisa nodos ni tokens); el agente sale con código 2.
- Los nombres de proceso, nodos y textos se recortan por ancho de celda y grafema: ideogramas y emoji ya no desbordan la columna.
- Pegar texto en el cuadro de preguntas ya no lo envía al llegar un salto de línea (bracketed paste).

### Seguridad

- Dependencias con avisos de seguridad actualizadas (rustls, rustls-webpki, webpki-roots, quinn-proto, tokio).
- `addons.run_as` falla cerrado: si Sentinux no corre como root ni como ese usuario, el addon no se ejecuta.
- El `id` de un addon nunca se interpreta como ruta.
- Los clientes HTTP hacia agentes y feed no siguen redirecciones.
- `get-sentinux.sh` verifica el sha256 del paquete y permite fijar la versión con `SENTINUX_VERSION`.
- `install.sh` copia los addons de ejemplo sin bit de ejecución.
- `sentinux-drift-check` ya no pasa el token por la línea de órdenes.
- Los releases publican `SHA256SUMS` y una atestación de procedencia.

## [0.2.0] - 2026-10-25

### Añadido

- Token bearer para el agente: `agent.api_token`. `/api/status` y `/api/feed` responden `401` sin `Authorization: Bearer <token>`; `/health` y `/ping` siguen abiertos. El cliente envía `remote_nodes.servers[].token`, y un 401 se muestra en la tarjeta como token inválido.
- Endpoint `/api/feed`, que sirve el JSON de `agent.feed_file` (máx. 256 KB, solo si es JSON válido).
- Pestaña **Asistente** (`assistant.enabled`, `assistant.node_id`, `assistant.update_interval_sec`): resumen del día, notificaciones por severidad, agenda de hoy y mañana ("Sin eventos" si está vacía), tareas pendientes con las vencidas marcadas y clima del feed (o el local). Muestra hace cuánto se generó el feed y lo marca como viejo pasados 30 minutos.
- Pestaña **Nodos**: grilla con el servidor local y los remotos lado a lado, medidores, disco, contenedores y sparkline de CPU.
- Tarjeta **Tendencias**: sparklines de 15 minutos de CPU, RAM, RX y TX (ring buffer en memoria).
- Salvapantallas con páginas rotativas (reloj y clima, nodos, asistente), configurable con `ui.standby_rotate_seconds` (0 = no rotar).
- Barra inferior con las teclas, que prioriza salir y ayuda cuando no entran todas, y overlay de ayuda con `?` o `F1`.
- Flechas izquierda y derecha para cambiar de pestaña, y `1`-`9` para cualquiera de ellas.
- Tests de agente, feed, historial, i18n y layout con `TestBackend` (80x24, 120x40, 227x54).

### Cambiado

- Dashboard adaptativo: 3 columnas desde 180 columnas de ancho, compacto en pantallas chicas.
- La cabecera se adapta al ancho: acorta los nombres de nodo y oculta el uptime, la fecha y el brillo en pantallas angostas.
- El historial de red guarda 15 minutos, y la tarjeta de red dibuja solo las muestras más recientes que entran.
- Se ignoran los eventos de liberación de teclas (terminales con protocolo extendido).
- URLs del repositorio corregidas a `PMolina00/sentinux`.

### Corregido

- Avisos de Clippy (`cargo clippy --all-targets -- -D warnings` pasa sin avisos).

## [0.1.1] - 2026-10-25

### Cambiado

- Íconos de estado en lugar de emojis (kmscon no tiene fuente de emoji).
- Tarjeta de nodos más compacta, con la antigüedad del último dato.
- Sanitización de textos recibidos de agentes remotos.

[Sin publicar]: https://github.com/PMolina00/sentinux/compare/v0.3.1...HEAD
[0.3.1]: https://github.com/PMolina00/sentinux/releases/tag/v0.3.1
