# Agent and protocol

**English** | [Español](agente-protocolo.es.md)

Development note for anyone who maintains the HTTP agent (`sentinux --agent`) and the remote-node client. It summarizes the changes already made to the agent protocol (items A1 to A10), their decisions, a systemd hardening proposal that was later applied with adjustments, the project's pending items and the threat model. The examples use a fleet of example hosts (`nodo1` to `nodo4`); `nodo2` and `nodo3` run an agent.

Area: `src/agent.rs`, `src/models/remote_node.rs`, `src/collectors/remote_node_collector.rs`,
the HTTP part of `feed_collector.rs`, the agent section of `config.rs`.

## What was done

| Item | Change |
|---|---|
| A1 | `AgentStatusPayload` with `protocol` (=1) and `agent_version`; `GET /api/version`; `X-Sentinux-Protocol` header on every response; mismatch warning on the node (`version_warning`) |
| A2 | Agent does not start with a non-loopback bind without `api_token` (`agent.allow_insecure_no_token`); default port 9095 |
| A3 | accept + `try_acquire` + immediate 503; 2 s headers; 8 conn./IP; 20 POST/min/IP |
| A4 | 256 KB cap, read in chunks, on the kiosk's `/api/status` and `/api/feed` |
| A6 | Single-flight metrics refresh; `collect()` in `spawn_blocking` |
| A8 | `buffer_unordered(8)`, exponential backoff with jitter, `no_proxy`, stale metrics, `connect_timeout` in feed |
| A9 | stderr log of 401/403/429/503 with IP, max. 10 lines per 10 s (+ notice of omitted ones) |
| A10 | ARCHITECTURE.md (agent section) |

## Decisions

- **A single version point**: `models/remote_node.rs::agent_version()` (returns `crate::version::version_string()`).
  Today it returns `<version>+<sha12>` (via `build.rs` and `src/version.rs`).
- **Version warning**: different protocol (including 0 = agent older than versioning) or different `agent_version`.
  An old agent always warns "agente sin versión de protocolo" ("agent without protocol version") until it is updated; this is expected.
  It is shown in `remote_nodes_card` (line 1, color `caution`) and `nodes_view` (row 0 if it fits).
  It is composed by `RemoteNodeMetrics::note()` (warning + "reintento en N s", i.e. "retry in N s").
- **Stale**: a node that is down keeps `system`/`disks` but with `is_online=false`; the views already
  filter by `is_online`, so visually nothing changes except that the data stays in the model
  (`is_stale()`). Showing them dimmed in the views is pending (they were not touched).
- **Backoff**: 2 consecutive failures retry on every tick; from the 3rd on it waits `2^(n-2)·update_interval_sec`
  up to 120 s, ±20 % jitter. A success resets it. The countdown is refreshed on every tick.
- **POST limit per IP** is applied before authentication, to hinder guessing `write_token`.
  GETs with a bad token are only logged (401), not limited.
- **Serde**: container-level `#[serde(default)]` on `SystemMetrics`, `CpuCoreInfo`,
  `ProcessInfo`, `DockerContainerInfo`, `DiskMetrics` (touched in `models/system.rs` and `storage.rs`;
  `DiskMetrics` gained `Default`).
- Contract tests: `src/models/fixtures/status_f421217.json` (frozen response from an earlier agent version,
  reconstructed by hand from the structs of that version, which were identical) and a
  `LegacyPayload` struct that replicates the old model.

## How to test

- `cargo test --release`. Manual smoke test:
  `printf 'agent:\n  port: 19095\n  bind_address: "127.0.0.1"\n' > t.yaml; sentinux --agent --config t.yaml`
  and `curl -si localhost:19095/api/version`. With the default `bind_address` and no token it must refuse to start.
- The tests run on Windows and Linux; the manual smoke test requires an environment where the port can be opened.

## Deployment requirement (incompatible)

nodo3 and nodo2 (and any other node with an agent) must have `agent.api_token` BEFORE updating the binary, and the same value in
the kiosk's `remote_nodes.servers[].token`. Otherwise the service exits with an error and systemd restarts it in a loop.

## A7: systemd hardening proposal

This was the original proposal. An adjusted version is already applied in `deploy/units/sentinux-agent.service.d/hardening.conf` (for example, with a different set of capabilities); what follows is kept as the starting reasoning.

What the agent really needs: to read `/proc` and `/sys` (sysinfo, temperatures), the Docker socket
(`/var/run/docker.sock`) to list containers, incoming TCP sockets (IPv4/IPv6) and outgoing ones to
127.0.0.1 (`agent.ask` gateway), `statvfs` of the mount points, and to write to `/var/lib/sentinux`
(actions_file). It does not need capabilities, raw sockets or modules.

```ini
# Añadir a [Service] de sentinux-agent.service
CapabilityBoundingSet=
AmbientCapabilities=
RestrictAddressFamilies=AF_INET AF_INET6 AF_UNIX
SystemCallFilter=@system-service
SystemCallFilter=~@privileged @resources @mount @swap @reboot @raw-io @debug @cpu-emulation @obsolete
SystemCallArchitectures=native
ProtectKernelModules=yes
ProtectKernelLogs=yes
ProtectClock=yes
ProtectHostname=yes
ProtectControlGroups=yes
PrivateDevices=yes
RestrictNamespaces=yes
RestrictRealtime=yes
MemoryDenyWriteExecute=yes
MemoryMax=128M
TasksMax=64
LimitNOFILE=1024
UMask=0077
# Si el agente deja de correr como root (ver abajo), añadir:
# User=sentinux
# SupplementaryGroups=docker
```

Notes and risks (still to be verified on real servers):
- An empty `CapabilityBoundingSet=` with `User=root` removes CAP_DAC_OVERRIDE: root would no longer read files of
  other users with closed permissions. For `/proc/<pid>` of other processes, `CAP_SYS_PTRACE` is needed
  (names/cmdline of foreign processes) or `hidepid` without restriction. Try
  `CapabilityBoundingSet=CAP_DAC_READ_SEARCH CAP_SYS_PTRACE` if processes are missing from `top_processes`.
- Even better: `User=sentinux` + `SupplementaryGroups=docker` (socket access) and no capabilities; the
  docker group is equivalent to root on the host, so it does not improve things as much as it seems: consider a
  read-only proxy for the Docker socket.
- `MemoryDenyWriteExecute` is safe with Rust/musl; remove it if some future addon uses JIT.
- `PrivateDevices=yes` hides the real `/dev`: if temperatures are read through `/sys` it has no effect; if `/dev/sd*`
  is used for SMART, remove it.
- Validate with `systemd-analyze security sentinux-agent` before and after, and test `/api/status`.
- The existing `ProtectSystem=strict` and `ReadWritePaths` are kept.

## Pending / ideas (project pending items)

- Show stale metrics dimmed in the views (today they are kept in the model, not drawn).
- New texts ("reintento en N s", version warnings) are in fixed Spanish, not going through `i18n.rs`.
- `X-Sentinux-Protocol` is not yet read by the kiosk (the JSON field is used); it could be used to
  detect a mismatch even with non-JSON responses.
- Rate-limit GETs with an invalid token per IP (today only logged).
- The status cache is still shared by all clients with a 1.5 s TTL; the body is not compressed.
- `DiskCollector::collect` is `async` but does blocking `statvfs` I/O; with a downed NFS it could
  stall a worker (not verified).
- Verify that `to_canonical()` groups mapped IPv4 addresses correctly when the bind is `::`.
- The version warning can be noisy during a staggered deployment (different versions); consider
  limiting it to the protocol.
- In `main.rs` the kiosk does not use `/api/version`; it could probe it at startup for clearer diagnostics.

## Agent threat model

- **Transport**: plain HTTP. Accepted risk (S4): the agent must listen only on a trusted LAN or inside WireGuard; do not expose it to the Internet. A non-loopback bind without a token is rejected at startup.
- **Tokens**: `agent.api_token` (read: GET `/api/status`, `/metrics`, `/api/version`, `/api/feed`) and `agent.write_token` (write: POST). They are independent: the read token does not authorize POST and vice versa. Without `write_token`, every POST gets 403. `/health` and `/ping` are open and do not count toward any limit.
- **Token comparison**: constant time over max(len) with zero padding; duplicate `Authorization` headers are rejected.
- **Limits**: total and per-IP connections, headers (time and size), body according to `Content-Length` validated before reading (no `Transfer-Encoding`, no negative/non-numeric/duplicate values), total deadline per connection, POST per IP/min, and auth failures (401/403) per IP: 20 in 60 s give 429 for 5 min to that IP, also on GET (table bounded to 4096 IPs, purged by time).
- **POST routes**: `/api/action` only validates and records (ack/done) one line in the actions file; it does NOT run commands. `/api/ask` forwards to the configured local gateway (loopback only), one request at a time.
- **Contract**: the kiosk tolerates old agents (without `protocol`/`agent_version`/`addons`) and new ones (extra fields) and shows `version_warning`; there are contract tests with a real old fixture and the current serialized payload.
