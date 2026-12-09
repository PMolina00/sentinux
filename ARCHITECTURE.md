# System Architecture: Sentinux

**English** | [Español](ARCHITECTURE.es.md)

This document details the technical architecture, design principles and internal components of **Sentinux**, a terminal graphical monitor (TUI) and ambient kiosk for Linux servers, designed under strict requirements of robustness, non-intrusiveness, low resource use (<15MB RAM) and extensibility. It is aimed at anyone who wants to understand or modify the code; it describes the state of version 0.3.0.

---

## 1. Core Design Principles

1. **Non-Intrusiveness and Terminal Control:**
   - Unlike kiosk environments that permanently take over `/dev/tty1`, `sentinux` works as a standard console tool (similar to `htop`, `btop` or `ncdu`).
   - On startup, it enters the alternate screen (`EnterAlternateScreen`) and enables raw mode. When `q` or `Esc` is pressed (or on a SIGINT signal or a panic), the terminal automatically restores its original state immediately, leaving no garbage characters and without altering the user's bash session.

2. **Ultra Low Resource Use (< 15 MB RAM, ~0% CPU):**
   - The drawing and rendering cycle is not a continuous 60 FPS loop; it redraws only on real events (key presses, timed update ticks or window resizes).
   - Asynchronous non-blocking collection: the collection of disk, network, docker or remote node data runs in asynchronous threads through `tokio`, avoiding delays in the user interface.

3. **Portability and 100% Static Binary (`musl`):**
   - Release binaries are compiled against the `x86_64-unknown-linux-musl` and `aarch64-unknown-linux-musl` targets.
   - Zero dynamic dependencies on `glibc`. It works identically on any modern Linux distribution (Debian 11/12, Ubuntu 20.04/22.04/24.04, Alpine, Arch, Rocky Linux, etc.) without suffering GLIBC version incompatibilities (`GLIBC_2.36`, `GLIBC_2.39`).

4. **Decoupled Extensibility (Addon System):**
   - The application core does not need to be recompiled to support new devices or services. It supports both external local scripts (`addons.d/`) and remote nodes connected over HTTP (`sentinux --agent`).

---

## 2. Layered Architecture Diagram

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
│                   ASYNC REACTIVE BUS (`events.rs`)                     │
│                                                                        │
│  - `Key(KeyEvent)`           -> Keyboard (self-recovering reader)      │
│  - `Tick` (250 ms)           -> UI render, idle, anti-burn-in          │
│  - `Data{generation,update}` -> Result of a collector (see below)      │
│  - `InputError/Recovered`    -> Keyboard reader failure / recovery     │
│  - `Shutdown`                -> SIGTERM/SIGINT/SIGHUP                  │
└─────────────────────────────────────▲──────────────────────────────────┘
                                      │ `AppEvent::Data` (one task per collector,
                                      │  Skip timer, never inside the loop)
┌─────────────────────────────────────┴──────────────────────────────────┐
│             COLLECTOR SUPERVISOR (`runtime.rs`)                        │
│  system 1s · net 1s · disks 30s · nodes 5s · addons 10s · feed 60s     │
│  calendar 10m · weather 30m. Rebuilt when a config is applied.         │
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

## 3. Source Code Directory Structure

- `src/main.rs`: Entry point, raw mode setup and terminal cleanup safeguard (`TerminalCleanup`).
- `src/cli.rs`: Argument parsing (`--agent`, `--port`, `--config`, `--check-config`, `--help`, `--version`, `--json`) and help text.
- `src/version.rs`: Binary version and traceability (`--version` shows `<version>+<sha12>`; `build.rs` fixes the commit and the build date).
- `src/app.rs`: Global state (`App`), the `ViewMode` enum (`Dashboard`, `Standby`, `Config`), tabs (`Tab`: `Local`, `Remote(n)`, `Nodes`, `Assistant`), rotating screensaver pages (`StandbyPage`), history for sparklines, help overlay, keyboard navigation, configuration adjustment and inactivity checking.
- `src/config.rs`: Strongly typed configuration structure that can be deserialized/serialized from `config.yaml` (`AppConfig`, `AddonsConfig`, `RemoteNodesConfig`, `BrightnessConfig`, etc.), with support for hot saving (`save`).
- `src/events.rs`: Event bus (tokio MPSC channel): keyboard reader with retry and `InputHandle` (pause/resume), coalesced 250 ms tick, signals and the `AppEvent`/`DataUpdate` types.
- `src/runtime.rs`: Main loop (`run_loop`, testable with `TestBackend` and `tokio::time::pause`) and collector supervisor: each collector is a background task with `MissedTickBehavior::Skip` and keeps an "unapplied result"; when a new config is applied, the set is aborted and another one is launched with a new generation. Details in `docs/dev/kiosk-runtime.md`.
- `src/agent.rs`: Minimal HTTP server over `tokio::net::TcpListener` (no Hyper) to run as a daemon on secondary nodes. Endpoints: `GET /health` (open), `GET /api/status` (JSON metrics, with `protocol` and `agent_version`), `GET /api/version` (`{protocol, agent_version}`), `GET /api/feed` (feed read from `agent.feed_file`), `POST /api/action` (ack/done to `agent.actions_file`) and `POST /api/ask` (proxy to the loopback gateway `agent.ask`). GET requests require `Authorization: Bearer <agent.api_token>` if it is defined; POST requests ALWAYS require `agent.write_token` (different from the read token; without it they respond `403`). All responses carry `X-Sentinux-Protocol` (the protocol version, currently 1; change it only on breaking changes, new fields are optional with `serde(default)`). If `bind_address` is not loopback and there is no `api_token`, the agent does NOT start (unless `agent.allow_insecure_no_token: true`). Defenses: accept + `try_acquire` with an immediate 503, 8 connections per IP, 2 s header timeout, global and per-IP POST limit, single-flight metrics refresh in `spawn_blocking`, rate-limited logging of 401/403/429/503 with the IP. Details in `docs/dev/agente-protocolo.md`.
- `src/console_inhibit.rs`: Low-level driver to prevent the physical monitor from powering off or suspending on Linux Virtual Consoles (TTYs), emulating activity and interacting with sysfs and ANSI escape sequences.
- `src/self_metrics.rs` and `src/proc_util.rs`: The kiosk's own metrics (RSS, process CPU, loop delay) and execution of helper subprocesses (`setterm`, `brightnessctl`) with a maximum deadline.
- `src/i18n.rs`: Bilingual internationalization engine (Spanish / English).
- `src/models/`: Domain data models:
  - `system.rs`: CPU, RAM, Swap, temperature and Docker container metrics.
  - `storage.rs`: Disk partitions, free/used storage and detection of network disconnection.
  - `network.rs`: Active interfaces, bandwidth (Rx/Tx) and ping.
  - `remote_node.rs`: State and metrics received from other servers on the network; sanitizes the received texts (`strip_control`).
  - `feed.rs`: Contract of the assistant feed (`AssistantFeed`: briefing, weather, agenda, tasks, notifications), tolerant parsing and RFC 3339 dates with or without seconds, or a date alone.
  - `history.rs`: In-memory ring buffer (`History`) for the 15-minute sparklines.
  - `addon.rs`: Addon data contract v1 (`AddonPayload` with optional `id`/`api`, `alert` and `alerts[]`, stable `key`), text sanitization and state (`AddonData`: stale, consecutive failures, rejected).
  - `alerts.rs`: Prioritized queue and incident evaluation.
  - `brightness.rs`: Screen brightness state.
  - `weather.rs` and `calendar.rs`: Local weather and agenda.
- `src/collectors/`:
  - Specialized collectors for each subsystem with isolation against failures.
  - `addon_collector.rs`: Addon scheduler (kiosk and agent): rediscovers every `addons.update_interval_sec`, launches each addon at its interval in its own task (never two at once of the same one) and emits a snapshot only when something changes.
- `src/addons/` (addon system v1, see `ADDONS_GUIDE.md` and `docs/dev/addons.md`):
  - `mod.rs`: manifest types (`CommandSpec`, `EnvSpec`, `ViewKey`, `AddonSpec`), core limits and reserved keys.
  - `discover.rs`: host activations (`/etc/sentinux/addons.enabled.d/<id>.yaml`) → catalog (`/opt/sentinux/addons/<id>/addon.yaml`), `custom_addons` and legacy `addons.d/`; validation (api, permissions, +x bit, unique ids and keys) with visible rejections.
  - `exec.rs`: bounded execution: `env_clear` + allowlist, null stdin, stdout/stderr cap, timeout that kills the process group, `kill_on_drop`, semaphore, `run_as`, state directory.
  - `view.rs`: `kind: view`, "yielding the screen" behind the `TerminalHandoff` trait (crossterm in production, a fake in tests).
  - `alert_evaluator.rs`: Rules engine that analyzes thresholds and triggers alerts with three severity levels (`Info`, `Warning`, `Critical`).
  - `remote_node_collector.rs`: HTTP client for the agents, with an optional bearer token per server, response capped at 256 KB, maximum concurrency of 8, exponential backoff with jitter for down nodes (shows "reintento en N s", i.e. retry in N s) and retention of the last metrics as stale.
  - `feed_collector.rs`: Requests `/api/feed` from the node configured in `assistant.node_id`; on an error it keeps the last valid feed.
- `src/ui/`:
  - `theme/`: Theme system (`def.rs`, `registry.rs`, contrast rules and the built-in themes in `builtin.yaml`: `sec9` by default, `neotokyo`, `wired`, `bebop`, `valkyrie`, `claro`, `mocha`, `nord`, `cyberpunk`, `monochrome`) and border styles.
  - `widgets/`: Primitive graphical components (giant 7-segment clock with ASCII-safe fonts, progress bars, Unicode or Nerd Fonts icons).
  - `mod.rs`: View dispatch according to the tab, `Ctx` (theme, icons, language and borders), bottom bar and help overlay.
  - `components/`: Reusable cards (`system_card`, `storage_card`, `network_card`, `trends_card`, `addons_card`, `remote_nodes_card`, `weather_card`, `calendar_card`, `alerts_banner`, `critical_banner`, `header`, `footer`, `help_overlay`, `ask_modal`, `history_overlay`, `status_line`, `freshness`).
  - `config_form.rs`: Form of the configuration editor.
  - `views/`:
    - `dashboard_view.rs`: Adaptive main view: 3 columns from 180 columns wide, 2 columns on medium screens and a single compact column at 80x24.
    - `nodes_view.rs`: Grid with the local server and all the remote ones side by side (it is also a screensaver page).
    - `assistant_view.rs`: Assistant view: summary, notifications, agenda, tasks (overdue ones marked) and weather from the feed.
    - `remote_node_view.rs`: Detailed view centered on a specific remote server.
    - `wall_view.rs`: Wall view (key `w`), meant to be read from a distance: a mosaic with one card per node.
    - `standby_view.rs`: Ambient screensaver mode with rotating pages (clock and weather, nodes, assistant; every `ui.standby_rotate_seconds`), anti-burn-in and alerts.
    - `config_view.rs`: Interactive settings editor with direct saving to `config.yaml`.
  - `tests.rs`: Layout tests with `TestBackend` at 80x24, 120x40 and 227x54.

---

## 4. Concurrency and Resilience Management

1. **Failure Isolation in Subprocesses:**
   - Each addon runs in its own background task with its own timeout (2 s by default, 30 s maximum); when it expires, its entire process group is killed. The output is capped (16 KiB by default) and the environment is an allowlist.
   - If an addon prints malformed JSON, returns an error code or has a broken manifest, it does not affect the rest: it is flagged individually on the card (the last good data stays dimmed with "hace N s", i.e. N s ago) and the dashboard keeps working normally.
   - A view addon takes over the terminal for as long as it runs; the collectors keep going in the background and when it returns everything is redrawn.

2. **Network Isolation:**
   - The collection of remote nodes and weather has short timeouts (1.5s and 5s respectively). If a remote server shuts down or the internet connection drops, it is recorded as offline or the last cached data is shown without degrading the refresh rate of the TUI.

3. **Terminal Restoration Guarantee:**
   - The `TerminalCleanup` structure implements the `Drop` trait. Whether on a normal exit (`q`/`Esc`), on an error return (`?`) or on an unexpected shutdown, crossterm disables raw mode and leaves the alternate screen, returning the user to exactly their cursor and bash prompt.

## Agent Security (summary)

See `docs/dev/agente-protocolo.md#modelo-de-amenazas-del-agente`: plain HTTP only for LAN/WireGuard (accepted risk), separate read and write tokens, constant-time comparison, per-IP limits (connections, POST, auth failures on GET and POST) and `/api/action` limited to ack/done without execution.
