# Sentinux Roadmap

**English** | [Español](ROADMAP.es.md)

This is the direction of the project, not a schedule. Nothing here has a promised date, and the order inside each section is not a commitment. Items move when someone has time to build them; if one matters to you, comment on its issue or send a pull request. See [CONTRIBUTING.md](CONTRIBUTING.md). The detailed history is in [CHANGELOG.en.md](CHANGELOG.en.md).

## Released

### 0.3.1 (first public release)

- Publication hardening on top of 0.3.0: a root-run kiosk or agent only loads a `config.yaml` owned by root and not writable by others; weather is off by default and credits Open-Meteo; dependencies without known vulnerabilities; dual license MIT OR Apache-2.0; third-party notices in the release package; contribution rules (DCO, AI policy).

### 0.3.0 (internal, not published)

- Addons v1: `addon.yaml` manifests, per-host activation, bounded execution (timeouts, process-group kill, clean environment, output cap, optional `run_as`) and view addons that take over the terminal. Examples for AdGuard Home, restic, SMART, a demo view and a media gallery.
- Agent protocol versioning (`/api/version`, `protocol` and `agent_version`), connection and rate limits, a refusal to start without a token on a non-loopback address, and a separate write token for the two POST routes.
- The kiosk no longer freezes on a dead node, a hung mount or a slow addon: every collector runs in its own task. Configuration reloads without a restart.
- Redesigned interface: global status line, wall view with large digits, notice history, themes as data (including a light theme and a night mode), a VGA-friendly display profile.
- Traceable deployment (`deploy/`): packages with checksums, optional minisign signatures, health-checked rollback, a drift checker with optional ntfy notification.
- Corrected kiosk data (cache memory, CPU temperature sensor, stopped containers, rain probability).

### 0.2.0

- Bearer token for the agent (`agent.api_token`).
- Assistant tab fed by a JSON feed, 15-minute sparklines, nodes grid, rotating screensaver, key bar and help overlay, adaptive layout from 80x24 to wide panels.

### 0.1.0 (and 0.1.1)

- One static musl binary with two modes: kiosk/dashboard with an ambient screensaver, and `--agent` for remote nodes.
- Tabbed navigation between nodes, an in-app configuration editor, external addons in any language, and physical-console support (backlight control, screen-inhibit watchdog).
- 0.1.1: status icons instead of emoji for consoles without an emoji font.

## Next

Small, well-understood items. Most have a draft issue and are good places to start.

- **Alert output through ntfy.** Send critical alerts to an ntfy topic with debouncing. It needs either `kind: action` addons or a native output in the core.
- **Prometheus-style metrics endpoint.** A `GET /metrics` in text exposition format, protected by the read token, with no new dependency. Today `/metrics` is only an alias of the JSON status.
- **New addons.** Uptime Kuma (monitors that are down, as alerts); qBittorrent, Sonarr, Radarr and Jellyfin (queues, import errors, active sessions).
- **Process sorting and filtering.** Toggle the order between CPU and memory and filter by name or PID, in the local and the remote views. Sending signals stays out of this step.
- **Alerts for remote nodes.** CPU temperature and unhealthy Docker containers are evaluated locally but not for remote nodes.
- **Notice history.** Record alert activations and rejected addons in the history overlay.
- **Wall view.** Larger digits when there is room, and a per-node mini trend.
- **Configuration editor.** Expose the newer settings (`ui.confirm_quit`, `ui.display`, `ui.low_power`, `ui.layout`, `system.processes_interval_sec`, `system.exclude_self_from_top`) and show every save shortcut in the footer.
- **Core cleanups.** Show the kiosk's own metrics (memory, CPU, loop delay), apply `ui.low_power` on hot reload, make `--check-config` apply the same rules as the editor.
- **Calendar.** Hide past events, use the real number of days of each month and translate month names.
- **Smaller hardening of the HTTP parser.** Stricter header parsing, a sliding window for failed authentications, rejection of truncated GET requests, optional keep-alive.
- **Addon edge cases.** A view session limit that also reaches processes started through `openvt`, a persistent baseline for the SMART addon across reboots, and clearer documentation of resource limits for runtimes with large virtual memory.
- **Verify view hand-off on real hardware.** Terminal hand-off to view addons and `run_as` under the systemd hardening, on a physical console.
- **Deployment.** Manage the kiosk unit and the kmscon drop-in from the package, a catch-all error trap that rolls back, and removal of units that were dropped from the repository.
- **Dependencies.** Migrate away from `serde_yaml`, which is no longer maintained (the advisory is currently accepted in `deny.toml`).

## Later / under study

Larger ideas that need a design decision first.

- **Encrypted transport.** Agents over a VPN as a documented option, or optional TLS with a user-provided certificate. Today the agent speaks plain HTTP and relies on a trusted network or a VPN; see [docs/decisiones.en.md](docs/decisiones.en.md).
- **Graphical view mode.** A pixel-rendered frontend for old hardware with no GPU acceleration, alongside the TUI. Only a study exists: [docs/dev/modo-grafico.en.md](docs/dev/modo-grafico.en.md).
- **`kind: action` addons.** Actions with confirmation that do not take over the screen. The design exists; it is not implemented and the loader rejects it.
- **Interactive process control.** Terminate processes (`SIGTERM`, `SIGKILL`) from the dashboard, after sorting and filtering.
- **More alert channels.** Telegram, Discord and a generic JSON webhook, with anti-flapping and rate limits.
- **Historical metrics.** A small local store (embedded database or ring buffer) for 24 hours and 7 days, a trend view and disk-full forecasting.
- **Discovery and packaging.** mDNS discovery of agents, a tab bar that follows nodes joining and leaving, and ready-made images for small single-board computers with a screen.
- **Fleet extensions.** A multi-server overview and audit or availability reports have been mentioned as possible extensions. Nothing is committed to.

## Not planned

- **A browser as the kiosk front end.** It is too heavy for the machines Sentinux targets. A web view might still be useful as a remote view (phone or PC), but not as the server's own screen.
- **Plugins as dynamic libraries.** The binary is static and Rust has no stable ABI. Addons are external programs.
