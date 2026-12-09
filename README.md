# Sentinux

A lightweight terminal monitor and ambient kiosk for small groups of Linux servers, in one static binary.

**English** | [Español](README.es.md)

[![CI](https://github.com/PMolina00/sentinux/actions/workflows/ci.yml/badge.svg)](https://github.com/PMolina00/sentinux/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/PMolina00/sentinux)](https://github.com/PMolina00/sentinux/releases/latest)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/License-MIT%20OR%20Apache--2.0-blue.svg)](#license)
[![Rust 1.99.1](https://img.shields.io/badge/Rust-1.99.1-orange.svg)](rust-toolchain.toml)

Sentinux is a terminal monitor for small groups of Linux servers. It runs in two ways:

- **Kiosk**: a full-screen dashboard for a physical display attached to a server (a spare monitor, a panel in a rack), with an ambient screensaver for when nobody is looking.
- **Agent**: a small HTTP service on each of the other servers, which the kiosk polls to show them side by side.

It is one static binary written in Rust ([Ratatui](https://github.com/ratatui/ratatui), [Tokio](https://tokio.rs/)), with no graphical environment and no browser.

## Who it is for

People who run a handful of machines at home or in a small office and want an always-on screen that shows whether everything is fine. If you need long-term metrics, dashboards in a browser or alert routing, tools such as Prometheus with Grafana or Netdata are a better fit.

## What it looks like

![Sentinux dashboard](docs/demo/sentinux.gif)

Recorded with [vhs](https://github.com/charmbracelet/vhs) from [`docs/demo/sentinux.tape`](docs/demo/sentinux.tape) and a neutral demo configuration; regenerate it with [`scripts/demo-gif.sh`](scripts/demo-gif.sh).

A real 80x24 render, taken from the test suite with sample data (the interface is available in English and Spanish):

```text
 SENTINUX  01 LOCAL │ 02 NODO3 │ 03 NODO4 ● │ 04 NODES │ 05 ASSISTANT  01:44:00
 ● ALL NOMINAL  ▲ 1/2 NODES  ▲ DATA -- ─────────────────────────────────────────
┏━ SYSTEM ────────────────────────────────────────────────── NO DATA ─ SYS.01 ━┓
┃CPU ▰▰▰▰▰▰▰▰▰▰▱▱▱▱▱▱▱▱▱▱▱▱▱▱ 42.0%                                            ┃
│LOAD 0.00 0.00 0.00                                                           │
│CORES 0                                                                       │
│RAM ▰▰▰▰▰▰▰▰▰▰▰▰▰▰▰▱▱▱▱▱▱▱▱▱ 61.0%                                            │
│USED 2.00 / 3.00 GB  CACHE 0.00 GB                                            │
│● ACTIVE DOCKER 6 active                                                      │
│                                                                              │
┗━────────────────────────────────────────────────────────────────────────────━┛
┏━ STORAGE ──────────────────────────────────────────────────── NO DATA ─ STO ━┓
┃💾  OS (/)  USED 43.0 GB / 100.0 GB  FREE 57.0 GB                              ┃
│▰▰▰▰▰▰▰▰▰▰▱▱▱▱▱▱▱▱▱▱▱▱▱▱ 43.0%                                                │
│                                                                              │
│                                                                              │
┗━────────────────────────────────────────────────────────────────────────────━┛
┏━ REMOTE NODES ─────────────────────────────────────────────── NO DATA ─ NOD ━┓
┃ 2  ● ONLINE Nodo3 Server · 0003 ms                                           ┃
│    CPU 42 %  RAM 61 % (2.00 GB / 3.00 GB)  DISK / 43 %                       │
│ 3  ● FAULT Nodo4 Cloud · no data since startup                               │
│    Invalid or missing token (HTTP 401)                                       │
┗━────────────────────────────────────────────────────────────────────────────━┛
 TAB/1-9  TABS   N  GO TO   W  WALL   P  ASK   C  CONFIG   ?  HELP   Q  QUIT
```

To print the current screens yourself: `cargo test dump_screens -- --ignored --nocapture` (the test fixtures render the Spanish locale, so labels and node names in that dump are in Spanish).

## Features

- **Dashboard** for the local host: CPU, memory, disks, network, Docker containers, weather and a local agenda. The layout adapts from 80x24 up to wide panels.
- **Remote nodes**: one tab per server, a grid with all of them and a wall view with large digits that can be read from across a room.
- **Ambient screensaver** after a period of inactivity: large clock, rotating pages, pixel shifting against burn-in and backlight dimming through `/sys/class/backlight`.
- **Alerts** for thresholds and for nodes that stop answering, shown as a banner that stays visible in the screensaver.
- **Addons**: external programs in any language that print JSON (data addons) or take over the screen until they exit (view addons). The repository includes AdGuard Home, restic, SMART, a demo view and a media gallery that plays files with mpv.
- **Configuration editor** inside the application (`c`), with live reload.
- **Themes**, ASCII or Unicode icons, and a colour mode for consoles with few colours.
- **Fleet deployment scripts** (`deploy/`) with checksum verification, optional minisign signatures, health checks and automatic rollback.

## Install

Each release publishes a static binary for x86_64 and aarch64, a `SHA256SUMS` file and a GitHub build provenance attestation.

### Download and verify (recommended)

```bash
curl --proto '=https' --tlsv1.2 -fLO https://github.com/PMolina00/sentinux/releases/latest/download/sentinux-linux-x86_64.tar.gz
curl --proto '=https' --tlsv1.2 -fLO https://github.com/PMolina00/sentinux/releases/latest/download/sentinux-linux-x86_64.tar.gz.sha256
sha256sum -c sentinux-linux-x86_64.tar.gz.sha256

# Optional, with the GitHub CLI: proves the file was built by this repository's CI
gh attestation verify sentinux-linux-x86_64.tar.gz --repo PMolina00/sentinux

tar -xzf sentinux-linux-x86_64.tar.gz
cd sentinux
sudo ./install.sh
```

`install.sh` copies the binary to `/opt/sentinux`, creates `config.yaml` and `events.yaml` if they do not exist, and installs two systemd units without enabling them. The example addons in `addons.d/` are copied without the execute bit, so nothing runs until you turn it on. It also adds a udev rule that lets the `video` group change the display backlight.

### One-line installer

```bash
curl --proto '=https' --tlsv1.2 -fsSL https://raw.githubusercontent.com/PMolina00/sentinux/main/get-sentinux.sh | bash
```

This downloads the latest release, checks its SHA-256 and runs `install.sh` with `sudo`. It executes downloaded code as root, so read [`get-sentinux.sh`](get-sentinux.sh) first. Set `SENTINUX_VERSION=v0.3.1` to pin a version.

### Build from source

Rust 1.99.1 is pinned in `rust-toolchain.toml`.

```bash
git clone https://github.com/PMolina00/sentinux.git
cd sentinux
cargo build --release
./target/release/sentinux
```

For a static binary: `cargo build --release --target x86_64-unknown-linux-musl` (needs `musl-tools`).

## Minimal configuration

Sentinux reads `config.yaml` from the working directory, or from the path given with `--config`. The file in this repository is a commented example; the settings most people change first are:

```yaml
language: "en"          # "es" or "en"
theme: "sec9"

weather:
  enabled: true         # off by default; see "Privacy and outbound connections"
  city_name: "Greenwich"
  latitude: 51.4779
  longitude: 0.0

remote_nodes:
  enabled: true
  servers:
    - id: "nas"
      name: "NAS"
      address: "http://192.0.2.20:9095"
      token: "the-agent-api-token-of-that-server"
```

The weather card is **disabled by default**. When you enable it, Sentinux queries the free [Open-Meteo](https://open-meteo.com/) API with the configured coordinates. That API is for **non-commercial use only** (a commercial plan exists; check [their terms](https://open-meteo.com/en/terms)), and its data is licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/): the card shows the attribution "Weather data: Open-Meteo.com (CC BY 4.0)".

When Sentinux runs as root, `config.yaml` must be owned by root and not writable by group or others; otherwise it is not loaded (it can declare commands in `custom_addons`). `install.sh` creates it with mode 0600.

Run `sentinux` in a terminal to try it. Press `?` for help and `q` to quit.

To use it as a kiosk on the physical console, enable `sentinux.service` (plain TTY) or see `deploy/kmscon-kiosk.conf` for kmscon, which renders more colours and glyphs.

## Agent mode

On every server you want to watch:

```yaml
# /opt/sentinux/config.yaml
agent:
  port: 9095
  bind_address: "0.0.0.0"
  api_token: "paste the output of: openssl rand -hex 32"
```

```bash
sudo systemctl enable --now sentinux-agent
curl -s http://127.0.0.1:9095/health
```

Then add the server and the same token under `remote_nodes.servers` in the kiosk's configuration.

The agent refuses to start when it listens on a non-loopback address without `api_token`. The HTTP API is described in [docs/dev/agente-protocolo.md](docs/dev/agente-protocolo.md).

## Security

- Tokens travel in clear text because the agent has no TLS. Keep port 9095 closed to the internet and reachable only from the kiosk, ideally through a firewall rule or a VPN interface (`bind_address`).
- `api_token` gives read access to metrics. Write operations (`/api/action`, `/api/ask`) need a separate `write_token` and are disabled without it.
- Addons are programs that Sentinux runs with its own privileges. Install only addons you have read, keep their directories owned by root and not writable by others (Sentinux rejects them otherwise), and set `addons.run_as` to an unprivileged user where possible.
- The deployment key used by `deploy/sentinux-install` is equivalent to root on each host unless you install a minisign public key, which makes signatures mandatory.
- `/api/ask` forwards questions to a chat gateway on the same host. If that gateway gives the model tools (shell, files), anyone with the `write_token` can steer them: use a profile without tools.

The threat model is in [SECURITY.md](SECURITY.md), which is also where to report a vulnerability.

## Privacy and outbound connections

Sentinux sends no telemetry and has no analytics. Data leaves the machine only in these cases:

- **Weather** (off by default): the configured latitude and longitude go to `api.open-meteo.com` every `update_interval_sec`, and Open-Meteo sees your IP address (their terms say server logs are kept for up to 90 days).
- **Remote nodes**: the kiosk requests `/api/status` (and `/api/feed`) from the agents you list, with their tokens, over plain HTTP.
- **Assistant** (`/api/ask`, off by default): the question goes only to a loopback URL. What the gateway does with it, for example sending it to a cloud LLM, depends on that gateway.
- **Network card**: a latency probe to `network.ping_target` (`1.1.1.1` in the example).
- **Addons** are arbitrary programs chosen by you; they can connect wherever their authors made them connect.

## Addons

A data addon is any executable that prints one JSON object:

```json
{"api": 1, "title": "UPS", "status": "ok",
 "metrics": [{"label": "Battery", "value": "100 %", "status": "ok"}]}
```

It is described by an `addon.yaml` manifest and enabled per host in `/etc/sentinux/addons.enabled.d/`. The full contract, including view addons and alerts, is in [ADDONS_GUIDE.md](ADDONS_GUIDE.md).

## Keys

| Key | Action |
|---|---|
| `q` or `Esc` | Quit, after a confirmation (`ui.confirm_quit`, `ui.allow_quit`) |
| `Tab`, `Shift+Tab`, `←`, `→` | Next or previous tab |
| `1`..`9`, `0` | Go to a tab (`0` is the tenth) |
| `n` + initial | Go to the tab whose name starts with that letter |
| `w` | Wall view |
| `L` or `F2` | History of notices, actions and alerts |
| `c` | Configuration editor (`s` saves and applies) |
| `p` or `/` | Ask the assistant, when it is enabled |
| `s` or `Space` | Screensaver |
| `+` / `-` | Brightness |
| `?` or `F1` | Help |

## Deploying to several hosts

`deploy/sentinux-deploy` builds the static binaries, packages them with a manifest and installs them on the hosts listed in `deploy/hosts.yaml` through a restricted SSH key. The server side (`deploy/sentinux-install`) verifies the package, keeps previous releases and rolls back if the health check fails. Start with [deploy/INSTALAR-LADO-SERVIDOR.md](deploy/INSTALAR-LADO-SERVIDOR.md).

Note: the `deploy/` command-line vocabulary (options such as `--salida` or `--nodos`, subcommands such as `limpiar`) and some file names (`INSTALAR-LADO-SERVIDOR.md`, `retirar`, `retirados/`) are intentionally in Spanish, because they are part of deployed setups. Their output messages are in English.

## Documentation

Every document exists in English (`X.md`) and Spanish (`X.es.md`); each file links to its counterpart at the top.

- [ARCHITECTURE.md](ARCHITECTURE.md): internal design.
- [ADDONS_GUIDE.md](ADDONS_GUIDE.md): how to write addons.
- [docs/dev/](docs/dev/): developer notes on the agent protocol, addons and the galeria addon.
- [docs/decisiones.md](docs/decisiones.md): design decisions and their reasons.
- [ROADMAP.md](ROADMAP.md) and [CHANGELOG.md](CHANGELOG.md).

## Project status

Version 0.3.1 is the first public release. Sentinux is maintained by one person and has been used daily on a few x86_64 and aarch64 machines running Debian and Ubuntu. Expect rough edges.

Known limitations:

- **The agent speaks plain HTTP.** There is no TLS. Use it only on a trusted LAN or over a VPN such as WireGuard or Tailscale. See [Security](#security).
- **The kiosk normally runs as root** (it needs the console, the backlight and the Docker socket), and so do addons unless you set `addons.run_as`.
- Linux only. CI builds and tests on Linux x86_64; other systems are not supported.
- Addons of `kind: action` are not implemented.
- The Assistant tab needs two things this repository does not provide: a JSON feed that you generate yourself, and an OpenAI-compatible chat gateway on the node that serves it.

## Contributing

Bug reports, addons and pull requests are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md) and the [code of conduct](CODE_OF_CONDUCT.md) first. In short:

- Every change, including the maintainer's, goes through a pull request and needs the owner's approval (`.github/CODEOWNERS`). CI must be green: fmt, clippy, tests, cargo-deny and the secret scan.
- Every commit carries a [DCO](https://developercertificate.org/) sign-off (`git commit -s`); CI checks it.
- Open an issue before large changes, and keep one change per pull request.

## AI policy

AI tools are allowed, on these conditions:

- **Declare it.** The pull request template asks whether AI was used, which tool and for which parts. Commits with substantial AI-generated code should carry an `Assisted-by: <tool> (<model>)` trailer.
- **You answer for the change.** Whoever opens the pull request is its author: you must understand every line, be able to explain it in review, and have run the checks and tested the change yourself. "The AI wrote it" is not an answer.
- **The sign-off is yours.** An AI cannot sign the DCO for you; by signing you certify you have the right to submit the code under the project licenses.
- Do not paste secrets, tokens or real host data into AI tools. Unreviewed, untested or out-of-scope AI output may be closed without a detailed review.

Sentinux itself was developed with AI assistance (Claude Code). The author designed, reviewed and tested it, and remains responsible for it.

## License

Sentinux is dual licensed under **MIT OR Apache-2.0**: you may use it under either license, at your option. (GitHub lists a single license for a dual-licensed repository; the SPDX expression in `Cargo.toml` is `MIT OR Apache-2.0`.)

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or <https://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option. Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in Sentinux by you, as defined in the Apache-2.0 license, shall be dual licensed as
above, without any additional terms or conditions.

Release packages include `THIRD-PARTY-LICENSES.md` with the notices of the dependencies compiled
into the binary.

## Trademarks

Linux® is the registered trademark of Linus Torvalds in the U.S. and other countries. Sentinux is
an independent project and is not affiliated with, endorsed or sponsored by the Linux Foundation,
Open-Meteo, Docker, AdGuard, Google, OpenClaw or any other company or project named in this
repository; those names are used only to describe compatibility. The `mocha` and `nord` themes use
the colour palettes of the [Catppuccin](https://github.com/catppuccin/catppuccin) and
[Nord](https://www.nordtheme.com/) projects (MIT).
