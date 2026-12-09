# Arquitectura del Sistema: Sentinux

[English](ARCHITECTURE.md) | **Español**

Este documento detalla la arquitectura técnica, los principios de diseño y los componentes internos de **Sentinux**, un monitor gráfico de terminal (TUI) y kiosk ambiental para servidores Linux diseñado bajo estrictos requisitos de robustez, no intrusión, bajo consumo (<15MB RAM) y extensibilidad. Está dirigido a quien quiera entender o modificar el código; describe el estado de la versión 0.3.0.

---

## 1. Principios Fundamentales del Diseño

1. **No Intrusividad y Control de Terminal:**
   - A diferencia de los entornos kiosk que se apropian permanentemente de `/dev/tty1`, `sentinux` funciona como una herramienta de consola estándar (similar a `htop`, `btop` o `ncdu`).
   - Al iniciarse, entra en la pantalla alternativa (`EnterAlternateScreen`) y activa el modo raw. Al presionar `q` o `Esc` (o ante una señal SIGINT o panic), la terminal restaura automáticamente su estado original de inmediato sin dejar caracteres basura ni alterar la sesión de bash del usuario.

2. **Ultra Bajo Consumo (< 15 MB RAM, ~0% CPU):**
   - El ciclo de dibujo y renderizado no es un bucle continuo de 60 FPS; solo se redibuja ante eventos reales (pulsaciones de teclas, ticks temporizados de actualización o cambios de tamaño de la ventana).
   - Recolección asíncrona no bloqueante: la recolección de disco, red, docker o nodos remotos se ejecuta en hilos asíncronos mediante `tokio`, evitando retrasos en la interfaz de usuario.

3. **Portabilidad y Binario 100% Estático (`musl`):**
   - Los binarios de release se compilan contra los targets `x86_64-unknown-linux-musl` y `aarch64-unknown-linux-musl`.
   - Cero dependencias dinámicas con `glibc`. Funciona idénticamente en cualquier distribución Linux moderna (Debian 11/12, Ubuntu 20.04/22.04/24.04, Alpine, Arch, Rocky Linux, etc.) sin sufrir incompatibilidades de versión de GLIBC (`GLIBC_2.36`, `GLIBC_2.39`).

4. **Extensibilidad desacoplada (Sistema de Addons):**
   - El núcleo de la aplicación no necesita ser recompilado para admitir nuevos dispositivos o servicios. Admite tanto scripts locales externos (`addons.d/`) como nodos remotos conectados por red HTTP (`sentinux --agent`).

---

## 2. Diagrama de Arquitectura de Capas

```
┌────────────────────────────────────────────────────────────────────────┐
│                        CAPA DE PRESENTACIÓN (UI)                       │
│                                                                        │
│  ┌─────────────────────────┐  ┌────────────────┐  ┌─────────────────┐  │
│  │   Dashboard General     │  │ Standby Kiosk  │  │ Config Editor   │  │
│  │ (Tabs: Local + Remotos) │  │  (Screensaver) │  │  (In-App Config)│  │
│  └────────────┬────────────┘  └───────┬────────┘  └────────┬────────┘  │
│               │                       │                    │           │
│               ▼                       ▼                    ▼           │
│  ┌──────────────────────────────────────────────────────────────────┐  │
│  │     Componentes Reutilizables (System, Storage, Net, Weather,    │  │
│  │            Calendar, Remote Nodes, Addons, Alerts)               │  │
│  └──────────────────────────────────┬───────────────────────────────┘  │
└─────────────────────────────────────┼──────────────────────────────────┘
                                      │ Estado Actual (`App`)
                                      ▼
┌────────────────────────────────────────────────────────────────────────┐
│                      CAPA DE ESTADO Y CONTROL (`App`)                  │
│                                                                        │
│  - Modo de Vista: Dashboard | Standby | Config                         │
│  - Pestañas activas: Servidor Local (0) | Nodos Remotos (1..N)         │
│  - Anti Burn-in Pixel Shifter (Salvapantalla)                          │
│  - Brillo de Pantalla (sysfs / brightnessctl)                          │
│  - Gestor de Alertas Prioritarias (Criticas, Advertencias, Info)       │
│  - Borrador de Configuración y Persistencia en `config.yaml`           │
└─────────────────────────────────────▲──────────────────────────────────┘
                                      │ Eventos (`AppEvent`)
                                      │
┌─────────────────────────────────────┴──────────────────────────────────┐
│                   BUS REACTIVO ASÍNCRONO (`events.rs`)                 │
│                                                                        │
│  - `Key(KeyEvent)`           -> Teclado (lector que se recupera solo)  │
│  - `Tick` (250 ms)           -> Render UI, inactividad, anti-burnin    │
│  - `Data{generation,update}` -> Resultado de un colector (ver abajo)   │
│  - `InputError/Recovered`    -> Fallo / vuelta del lector de teclado   │
│  - `Shutdown`                -> SIGTERM/SIGINT/SIGHUP                  │
└─────────────────────────────────────▲──────────────────────────────────┘
                                      │ `AppEvent::Data` (una tarea por colector,
                                      │  timer Skip, nunca dentro del bucle)
┌─────────────────────────────────────┴──────────────────────────────────┐
│             SUPERVISOR DE COLECTORES (`runtime.rs`)                    │
│  sistema 1s · red 1s · discos 30s · nodos 5s · addons 10s · feed 60s   │
│  calendario 10m · clima 30m. Se reconstruye al aplicar una config.     │
└─────────────────────────────────────▲──────────────────────────────────┘
                                      │
┌─────────────────────────────────────┴──────────────────────────────────┐
│                   COLECTORES Y MÓDULOS DE RECOLECCIÓN                  │
│                                                                        │
│  ┌────────────────────────┐  ┌────────────────────────┐  ┌───────────┐ │
│  │ SystemCollector        │  │ DiskCollector          │  │ NetColl.  │ │
│  │ (/proc, sysinfo, docker│  │ (statvfs, mounts, CIFS)│  │ (/proc/net│ │
│  └────────────────────────┘  └────────────────────────┘  └───────────┘ │
│  ┌────────────────────────┐  ┌────────────────────────┐  ┌───────────┐ │
│  │ RemoteNodeCollector    │  │ AddonCollector         │  │ Weather   │ │
│  │ (HTTP Agent Client)    │  │ (Isolated subprocesses)│  │ & Calendar│ │
│  └────────────────────────┘  └────────────────────────┘  └───────────┘ │
└────────────────────────────────────────────────────────────────────────┘
```

---

## 3. Estructura de Directorios del Código Fuente

- `src/main.rs`: Punto de entrada, configuración de raw mode y salvaguarda de limpieza de terminal (`TerminalCleanup`).
- `src/cli.rs`: Parsing de argumentos (`--agent`, `--port`, `--config`, `--check-config`, `--help`, `--version`, `--json`) y texto de ayuda.
- `src/version.rs`: Versión y trazabilidad del binario (`--version` muestra `<versión>+<sha12>`; `build.rs` fija el commit y la fecha de compilación).
- `src/app.rs`: Estado global (`App`), enum `ViewMode` (`Dashboard`, `Standby`, `Config`), pestañas (`Tab`: `Local`, `Remote(n)`, `Nodes`, `Assistant`), páginas rotativas del salvapantallas (`StandbyPage`), historial para sparklines, overlay de ayuda, navegación por teclado, ajuste de configuración y verificación de inactividad.
- `src/config.rs`: Estructura fuertemente tipada de configuración deserializable/serializable desde `config.yaml` (`AppConfig`, `AddonsConfig`, `RemoteNodesConfig`, `BrightnessConfig`, etc.), con soporte para guardado en caliente (`save`).
- `src/events.rs`: Bus de eventos (canal tokio MPSC): lector de teclado con reintento y `InputHandle` (pausar/reanudar), tick coalescido de 250 ms, señales y los tipos `AppEvent`/`DataUpdate`.
- `src/runtime.rs`: Bucle principal (`run_loop`, testeable con `TestBackend` y `tokio::time::pause`) y supervisor de colectores: cada colector es una tarea de fondo con `MissedTickBehavior::Skip` y guarda "resultado sin aplicar"; al aplicar una config nueva se aborta el juego y se lanza otro con una generación nueva. Detalle en `docs/dev/kiosk-runtime.es.md`.
- `src/agent.rs`: Servidor HTTP mínimo sobre `tokio::net::TcpListener` (sin Hyper) para ejecutarse como demonio en nodos secundarios. Endpoints: `GET /health` (abierto), `GET /api/status` (métricas JSON, con `protocol` y `agent_version`), `GET /api/version` (`{protocol, agent_version}`), `GET /api/feed` (feed leído de `agent.feed_file`), `POST /api/action` (ack/done a `agent.actions_file`) y `POST /api/ask` (proxy al gateway loopback `agent.ask`). Las GET exigen `Authorization: Bearer <agent.api_token>` si está definido; las POST exigen SIEMPRE `agent.write_token` (distinto del de lectura; sin él responden `403`). Todas las respuestas llevan `X-Sentinux-Protocol` (versión del protocolo, hoy 1; cambiarla solo ante rupturas, los campos nuevos son opcionales con `serde(default)`). Si `bind_address` no es loopback y no hay `api_token` el agente NO arranca (salvo `agent.allow_insecure_no_token: true`). Defensas: accept + `try_acquire` con 503 inmediato, 8 conexiones por IP, timeout de cabeceras 2 s, límite de POST global y por IP, refresco de métricas single-flight en `spawn_blocking`, log limitado de 401/403/429/503 con IP. Detalle en `docs/dev/agente-protocolo.es.md`.
- `src/console_inhibit.rs`: Driver de bajo nivel para prevenir el apagado del monitor físico o suspensión en Linux Virtual Consoles (TTYs), emulando actividad e interactuando con sysfs y secuencias de escape ANSI.
- `src/self_metrics.rs` y `src/proc_util.rs`: Métricas propias del kiosk (RSS, CPU del proceso, retraso del bucle) y ejecución de subprocesos auxiliares (`setterm`, `brightnessctl`) con plazo máximo.
- `src/i18n.rs`: Motor de internacionalización bilingüe (Español / Inglés).
- `src/models/`: Modelos de datos del dominio:
  - `system.rs`: Métricas de CPU, RAM, Swap, temperatura y contenedores Docker.
  - `storage.rs`: Particiones de disco, almacenamiento libre/usado y detección de desconexión en red.
  - `network.rs`: Interfaces activas, ancho de banda (Rx/Tx) y ping.
  - `remote_node.rs`: Estado y métricas recibidas de otros servidores de la red; sanitiza los textos recibidos (`strip_control`).
  - `feed.rs`: Contrato del feed del asistente (`AssistantFeed`: briefing, clima, agenda, tareas, notificaciones), parseo tolerante y fechas RFC 3339 con o sin segundos, o fecha sola.
  - `history.rs`: Ring buffer en memoria (`History`) para las sparklines de 15 minutos.
  - `addon.rs`: Contrato de datos v1 de los addons (`AddonPayload` con `id`/`api` opcionales, `alert` y `alerts[]`, `key` estable), saneado de textos y estado (`AddonData`: obsoleto, fallos seguidos, rechazado).
  - `alerts.rs`: Cola priorizada y evaluación de incidentes.
  - `brightness.rs`: Estado del brillo de la pantalla.
  - `weather.rs` y `calendar.rs`: Clima y agenda local.
- `src/collectors/`:
  - Colectores especializados para cada subsistema con aislamiento contra fallos.
  - `addon_collector.rs`: Planificador de addons (kiosk y agente): redescubre cada `addons.update_interval_sec`, lanza cada addon a su intervalo en su propia tarea (nunca dos a la vez del mismo) y emite una instantánea solo cuando algo cambia.
- `src/addons/` (sistema de addons v1, ver `ADDONS_GUIDE.es.md` y `docs/dev/addons.es.md`):
  - `mod.rs`: tipos del manifiesto (`CommandSpec`, `EnvSpec`, `ViewKey`, `AddonSpec`), límites del núcleo y teclas reservadas.
  - `discover.rs`: activaciones del host (`/etc/sentinux/addons.enabled.d/<id>.yaml`) → catálogo (`/opt/sentinux/addons/<id>/addon.yaml`), `custom_addons` y `addons.d/` legado; validación (api, permisos, bit +x, ids y teclas únicos) con rechazos visibles.
  - `exec.rs`: ejecución acotada: `env_clear` + lista blanca, stdin nulo, tope de stdout/stderr, timeout que mata el grupo de procesos, `kill_on_drop`, semáforo, `run_as`, carpeta de estado.
  - `view.rs`: `kind: view`, "ceder la pantalla" detrás del trait `TerminalHandoff` (crossterm en producción, falso en tests).
  - `alert_evaluator.rs`: Motor de reglas que analiza umbrales y dispara alertas con tres niveles de severidad (`Info`, `Warning`, `Critical`).
  - `remote_node_collector.rs`: Cliente HTTP de los agentes, con token bearer opcional por servidor, respuesta acotada a 256 KB, concurrencia máxima 8, backoff exponencial con jitter para nodos caídos (muestra "reintento en N s") y conservación de las últimas métricas como obsoletas.
  - `feed_collector.rs`: Pide `/api/feed` al nodo configurado en `assistant.node_id`; ante un error conserva el último feed válido.
- `src/ui/`:
  - `theme/`: Sistema de temas (`def.rs`, `registry.rs`, reglas de contraste y los temas incorporados en `builtin.yaml`: `sec9` por defecto, `neotokyo`, `wired`, `bebop`, `valkyrie`, `claro`, `mocha`, `nord`, `cyberpunk`, `monochrome`) y estilos de borde.
  - `widgets/`: Componentes gráficos primitivos (reloj gigante de 7 segmentos con fuentes ASCII seguras, barras de progreso, iconos Unicode o Nerd Fonts).
  - `mod.rs`: Despacho de vistas según la pestaña, `Ctx` (tema, iconos, idioma y bordes), barra inferior y overlay de ayuda.
  - `components/`: Tarjetas reutilizables (`system_card`, `storage_card`, `network_card`, `trends_card`, `addons_card`, `remote_nodes_card`, `weather_card`, `calendar_card`, `alerts_banner`, `critical_banner`, `header`, `footer`, `help_overlay`, `ask_modal`, `history_overlay`, `status_line`, `freshness`).
  - `config_form.rs`: Formulario del editor de configuración.
  - `views/`:
    - `dashboard_view.rs`: Vista principal adaptativa: 3 columnas desde 180 columnas de ancho, 2 columnas en pantallas medianas y una sola columna compacta en 80x24.
    - `nodes_view.rs`: Grilla con el servidor local y todos los remotos lado a lado (también es página del salvapantallas).
    - `assistant_view.rs`: Vista del asistente: resumen, notificaciones, agenda, tareas (vencidas marcadas) y clima del feed.
    - `remote_node_view.rs`: Vista detallada centrada en un servidor remoto específico.
    - `wall_view.rs`: Vista de pared (tecla `w`), pensada para leerse a distancia: un mosaico con una tarjeta por nodo.
    - `standby_view.rs`: Modo salvapantalla ambiental con páginas rotativas (reloj y clima, nodos, asistente; cada `ui.standby_rotate_seconds`), anti-burnin y alertas.
    - `config_view.rs`: Editor interactivo de ajustes con guardado directo en `config.yaml`.
  - `tests.rs`: Tests de layout con `TestBackend` en 80x24, 120x40 y 227x54.

---

## 4. Gestión de Concurrencia y Resiliencia

1. **Aislamiento de Fallos en Subprocesos:**
   - Cada addon corre en su tarea de fondo con su timeout (por defecto 2 s, máximo 30 s); al vencer se mata su grupo de procesos entero. La salida está acotada (16 KiB por defecto) y el entorno es una lista blanca.
   - Si un addon imprime un JSON mal formado, devuelve un código de error o tiene un manifiesto roto, no afecta al resto: se marca individualmente en la tarjeta (el último dato bueno queda atenuado con "hace N s") y el dashboard sigue funcionando normalmente.
   - Un addon de vista toma la terminal mientras dura; los colectores siguen en segundo plano y al volver se redibuja todo.

2. **Aislamiento de Red:**
   - La recolección de nodos remotos y del clima tiene timeouts cortos (1.5s y 5s respectivamente). Si un servidor remoto se apaga o la conexión a internet cae, se registra como offline o se muestran los últimos datos en caché sin degradar la tasa de refresco de la TUI.

3. **Garantía de Restauración de Terminal:**
   - La estructura `TerminalCleanup` implementa el trait `Drop`. Tanto en caso de salida normal (`q`/`Esc`), como en retorno de error (`?`) o cierre inesperado, crossterm deshabilita el modo raw y abandona la pantalla alternativa, devolviendo al usuario exactamente a su cursor y prompt de bash.

## Seguridad del agente (resumen)

Ver `docs/dev/agente-protocolo.es.md#modelo-de-amenazas-del-agente`: HTTP plano solo para LAN/WireGuard (riesgo aceptado), tokens separados de lectura y escritura, comparación en tiempo constante, límites por IP (conexiones, POST, fallos de auth en GET y POST) y `/api/action` limitado a ack/done sin ejecución.
