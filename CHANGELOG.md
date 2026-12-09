# Changelog

**English** | [Español](CHANGELOG.es.md)

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project follows [Semantic Versioning](https://semver.org/).

The names `nodo1` to `nodo4` that appear in the entries are example hosts of a fleet of four machines.

## [Unreleased]

### Changed

- The interface language now defaults to English when `config.yaml` has no `language`.
- The built-in storage defaults monitor only `/`; the site-specific `/mnt/storage` network mount no longer raises a false critical alert on a clean machine.
- `--config` pointing to a missing file is now an error (exit 2) in both modes; without `--config` a missing `config.yaml` still means "use the defaults".
- `--help` describes a terminal monitor and the `q` confirmation.
- Addon manifests use English display names; the root `events.yaml` sample uses far-future dates.
- Contribution docs no longer reference internal story identifiers; comments and commit messages are in English.

## [0.3.1] - 2026-12-08

First public release. 0.3.0 was only used internally.

### Security

- When Sentinux runs as root, `config.yaml` is only loaded if it is owned by root and not writable by group or others (checked on the open file). Before, `sudo sentinux` in a directory writable by another user could run that user's `custom_addons` as root. The agent refuses to start; the kiosk starts with defaults and an alert.
- Dependencies updated to versions without known advisories: serde_json 1.0.157, url 2.5.9, quinn-udp 0.5.16, serde 1.0.230, pin-project-lite 0.2.19. `chrono` (unmaintained, no vulnerability) is an accepted exception in `deny.toml` and `.cargo/audit.toml`.
- `SECURITY.md` describes the threat model: plain-HTTP agent for LAN/VPN only, agent running as root and its capabilities, the `ask` proxy and gateways with tools, physical access to the kiosk.

### Changed

- **Weather is disabled by default** and there is no default city; the example coordinates are neutral. When it has data, the card shows the attribution "Weather data: Open-Meteo.com (CC BY 4.0)" (the screensaver shows "Open-Meteo" in its label). The README notes that the free Open-Meteo API is for non-commercial use.
- The example `config.yaml` is in English, uses `language: en` and Unicode icons (no Nerd Fonts needed on a TTY) and has no paths from the author's network. `events.yaml` has future dates.
- The assistant prompt says "Ask the assistant" instead of a third-party product name; the default system prompt for `ask` is neutral.
- `install.sh` and `get-sentinux.sh` print their messages in English.
- License: **MIT OR Apache-2.0** (`LICENSE-MIT`, `LICENSE-APACHE`).
- Release packages include `THIRD-PARTY-LICENSES.md` (generated with cargo-about) and both license files.
- CI jobs with stable names: `fmt`, `clippy`, `tests`, `scripts`, `cargo-deny`, `gitleaks`, `dco`.

### Added

- README: privacy and outbound connections, AI policy, trademark and non-affiliation notice.
- CONTRIBUTING: pull requests with owner approval, mandatory DCO sign-off, AI policy. `.github/CODEOWNERS` and a pull request template with AI declaration, tests run and scope.

## [0.3.0] - 2026-11-10

### Added

- Addon manifest `addon.yaml` (`id`, `api`, `kind: data|view`, `command` array, `interval_sec`, `timeout_ms`, `max_output_bytes`, `env`, `key`, `requires`) and per-host activation in `/etc/sentinux/addons.enabled.d/<id>.yaml` (with overrides; the `# gestionado-por: sentinux-deploy` header is used by the deploy). New config: `addons.enabled_dir`, `addons.catalog_dir`, `addons.run_as`, `addons.max_concurrency`. Adding or removing addons does not require a restart (addons v1, see `ADDONS_GUIDE.md`).
- Bounded execution for all addons: per-addon timeout that kills the process group, `kill_on_drop`, null stdin, output cap, concurrency semaphore (2), `SENTINUX_API`, `SENTINUX_ADDON_ID`, `SENTINUX_STATE_DIR`, and `addons.run_as` (requires creating the user on the host).
- Addon contract v1: optional `id`, `alerts[]` in addition to `alert`, `alert.key` for alerts with a stable id (`addon_<id>_<key>`), sanitization of all text. `ejemplo_ups.sh` and the alerts of `bateria.sh` work again.
- The addons card shows stale data dimmed with "hace N s" (N s ago) and rotates through pages instead of cutting off at 3; rejected addons appear with their reason.
- View addons (`kind: view`): their key yields the screen to the program and when it finishes you return to the dashboard; they appear in the bottom bar and in the help. Example `addons/demo-vista` (key `v`).
- The agent runs the data addons of its host (activated or `custom_addons`, never `addons.d/`) at their interval and publishes them in `/api/status` (`addons`, optional, without changing `protocol`); the kiosk shows them in the node view and generates their alerts.
- `custom_addons[].command` also accepts an array (no shell); the string form is kept.
- Addon `addons/adguard` (migrated from `addons.d/adguard.sh`, which becomes deprecated).
- Agent protocol versioning: `/api/status` includes `protocol` and `agent_version`; new `GET /api/version`; `X-Sentinux-Protocol` header. The kiosk discreetly warns if the agent has a different protocol or version.
- The agent limits connections per IP (8) and POST requests per IP (20/min), and responds 503 immediately when saturated; it logs 401/403/429/503 with the IP to stderr (limited to 10 lines/10 s).
- The kiosk caps `/api/status` and `/api/feed` responses at 256 KB, queries up to 8 nodes at a time, spaces out retries for down nodes (backoff with jitter, "reintento en N s", i.e. retry in N s) and keeps their last metrics.
- Traceable deployment (`deploy/`, see `deploy/INSTALAR-LADO-SERVIDOR.md`): `sentinux-install` (server side with sha256/signature verification, releases, automatic rollback via `/health`, `addons-sync`), new `sentinux-deploy` with `deploy/hosts.yaml` (includes nodo2), canary and drift in `--estado`, `sentinux-drift-check`, sudoers/authorized_keys templates and the runbook `deploy/INSTALAR-LADO-SERVIDOR.md`.
- `--version` shows `0.3.0+<sha12>` (`build.rs`, `src/version.rs`); `rust-toolchain.toml` pins Rust 1.99.1; `Cargo.lock` is versioned.
- Release profile with thin LTO and `strip` (binary ~42 % smaller); systemd units with additional hardening; CI with `cargo audit` and musl x86_64+aarch64 builds on tags.
- Themes `sec9` (default), `neotokyo`, `wired` (light), `bebop` and `valkyrie`. The previous themes remain available.
- `ui.color_mode` (`auto`, `truecolor`, `256`, `16`, `mono`); `NO_COLOR` is respected.
- `ui.jp_echo` (Japanese echoes, off: the kiosk font has no kanji), `ui.scanlines` (scan lines, off) and `ui.paint_background` (theme background, on).
- Disk temperature and addon progress gauge when the data exists.
- `ui.allow_quit` (default `true`): with `false`, `q`/`Esc` do not close the kiosk.
- `log_file` (optional): file where runtime warnings are recorded.
- Hot configuration reload: saving in the editor (`c` → `s`) applies **all** the configuration (intervals, nodes, weather, theme, language, addons, feed) without restarting. In the editor, `R` rereads `config.yaml` from disk and applies it; `Ctrl+R` restarts the process (exec of the same binary, Linux only).

### Changed

- **Breaking:** the agent (`sentinux --agent`) no longer starts if `agent.bind_address` is not loopback (default `0.0.0.0`) and there is no `agent.api_token`. Deployment requirement: every node running an agent must have `agent.api_token` configured, and the same token in `remote_nodes.servers[].token` of the kiosk, BEFORE updating the binary. Emergency escape hatch, at your own risk: `agent.allow_insecure_no_token: true`.
- **Breaking:** default agent port 9090 -> 9095 when `agent.port` is not in the config (the example `config.yaml` already used 9095).
- **Breaking:** legacy addons (`addons.d/`): on Linux only files with the **execute bit** (`chmod +x`) are run; the extensions `.bak .md .env .json .yaml .yml .txt .conf .old .orig .swp .tmp .disabled .dist .rej .log` and `*.dpkg-*` are ignored; scripts or the directory that are group/other-writable or owned by someone other than root or the process user are rejected (with a warning on the card). They also run with a clean environment (allowlist: `PATH`, `LANG`, `LC_*`, `TZ`; `HOME` = state directory) and stdout limited to 16 KiB. Before updating: `chmod +x` the scripts that must keep running, `chmod go-w` the directory and the scripts, and pass through `env:` whatever they read from the environment.
- First open source release: examples, fixtures and documents use generic hosts and addresses.
- Interface redesigned with the DENNŌ visual system: panels with corner marks, header with a channel code (`SYS.01`, `NET`, `NOD.02`…) and a rule; segmented gauges that warn with a word (ALTO from 75 %, LÍMITE from 90 %); status lamps with a fixed word (EN LÍNEA, ACTIVO, PROCESANDO, PRECAUCIÓN, FALLO, EN ESPERA); readings with leading zeros (`PING 0014 ms`); striped hazard banner for critical alerts.
- Header with numbered tabs (`01 LOCAL │ 02 NODO3 …`) and a down-node marker; key bar with chips.
- Assistant: the AI in the signal color and the operator in the text color; PROCESANDO indicator with a scanner while waiting; tasks with ATRASADA / VENCE HOY / MAÑANA; task confirmation as a banner (Esc cancels it without quitting).
- Screensaver: block clock in the signal color with a `:` that blinks at 1 Hz and a session line (`SESIÓN 304 · SÁBADO 31 OCT`); page indicator.
- Configuration editor: `[ OFF │ ON ]` switches, `‹ value ›` lists and a theme color swatch.
- A down node now says FALLO (previously DESCONECTADO) in the cards and node views.

### Fixed

- Cached RAM reads `Cached`+`Buffers`+`SReclaimable` from /proc/meminfo (previously ~0); the CPU temperature picks the right sensor (coretemp Package, k10temp, x86_pkg_temp, cpu_thermal; then acpitz; discards battery, wifi and nvme) and sorts thermal_zone by number; stopped Docker containers are counted (`all=1`); the rain probability is the real one from Open-Meteo (`precipitation_probability_max`) and is not derived from the mm.
- The screen no longer freezes with a down node, a hung NFS, the weather or a slow addon: all collectors run in the background and the first frame is drawn right away.
- A hung NFS no longer accumulates threads: it is marked "Colgado" (hung) and is not queried again until the previous read finishes. Disks are read with `statvfs` on the configured path.
- Docker is queried only through the socket, with a total deadline; the `docker ps` fallback without a timeout was removed. `brightnessctl` and `setterm` have a deadline and do not stall the loop.
- The keyboard reader recovers from errors (retry with increasing wait) and warns on screen.
- SIGTERM/SIGINT restore the terminal, the brightness and the console on exit.
- Weather without a network no longer writes over the screen.
- The configuration is saved at the `--config` path and atomically (0600 temporary file + fsync + rename). If `config.yaml` does not parse: the kiosk starts with default values, a fixed critical alert and saving blocked (it does not overwrite nodes or tokens); the agent exits with code 2.
- Process names, nodes and texts are truncated by cell width and grapheme: ideographs and emoji no longer overflow the column.
- Pasting text into the question box no longer sends it when a line break arrives (bracketed paste).

### Security

- Dependencies with security advisories updated (rustls, rustls-webpki, webpki-roots, quinn-proto, tokio).
- `addons.run_as` fails closed: if Sentinux is not running as root or as that user, the addon is not run.
- An addon's `id` is never interpreted as a path.
- The HTTP clients toward agents and feed do not follow redirects.
- `get-sentinux.sh` verifies the sha256 of the package and allows pinning the version with `SENTINUX_VERSION`.
- `install.sh` copies the example addons without the execute bit.
- `sentinux-drift-check` no longer passes the token on the command line.
- Releases publish `SHA256SUMS` and a provenance attestation.

## [0.2.0] - 2026-10-25

### Added

- Bearer token for the agent: `agent.api_token`. `/api/status` and `/api/feed` respond `401` without `Authorization: Bearer <token>`; `/health` and `/ping` remain open. The client sends `remote_nodes.servers[].token`, and a 401 is shown on the card as an invalid token.
- Endpoint `/api/feed`, which serves the JSON of `agent.feed_file` (max. 256 KB, only if it is valid JSON).
- **Assistant** tab (`assistant.enabled`, `assistant.node_id`, `assistant.update_interval_sec`): summary of the day, notifications by severity, agenda for today and tomorrow ("Sin eventos" (no events) if empty), pending tasks with overdue ones marked and weather from the feed (or the local one). It shows how long ago the feed was generated and marks it as old after 30 minutes.
- **Nodes** tab: grid with the local server and the remote ones side by side, gauges, disk, containers and a CPU sparkline.
- **Trends** card: 15-minute sparklines for CPU, RAM, RX and TX (in-memory ring buffer).
- Screensaver with rotating pages (clock and weather, nodes, assistant), configurable with `ui.standby_rotate_seconds` (0 = do not rotate).
- Bottom bar with the keys, which prioritizes quit and help when they do not all fit, and a help overlay with `?` or `F1`.
- Left and right arrows to switch tabs, and `1`-`9` for any of them.
- Tests for the agent, feed, history, i18n and layout with `TestBackend` (80x24, 120x40, 227x54).

### Changed

- Adaptive dashboard: 3 columns from 180 columns wide, compact on small screens.
- The header adapts to the width: it shortens node names and hides the uptime, the date and the brightness on narrow screens.
- The network history keeps 15 minutes, and the network card draws only the most recent samples that fit.
- Key release events are ignored (terminals with the extended protocol).
- Repository URLs corrected to `PMolina00/sentinux`.

### Fixed

- Clippy warnings (`cargo clippy --all-targets -- -D warnings` passes without warnings).

## [0.1.1] - 2026-10-25

### Changed

- Status icons instead of emoji (kmscon has no emoji font).
- More compact nodes card, with the age of the last data.
- Sanitization of texts received from remote agents.
