# Design decisions

**English** | [Español](decisiones.md)

This document gathers the Sentinux design decisions that most shape the code, with their context and consequences. It is a lightweight record in the style of an ADR: it does not aim to be exhaustive, and it grows when a new decision affects contributors. Dates come from the project history and the design notes; when a decision has no precise date, it is omitted. Resource figures on hardware outside the project are estimates, not measurements.

## A terminal TUI instead of a browser or graphical environment

**Context.** Sentinux is designed for physical screens attached to small, old servers (a spare monitor, a panel in a rack), with no desktop or browser installed. The goal is to use less than 15 MB of RAM and almost no CPU.

**Decision.** The interface is a terminal application ([Ratatui](https://github.com/ratatui/ratatui) and crossterm) that runs on the physical console (for example with kmscon) or in any terminal. There is no web server or browser in the path.

**Consequences.**
- It works over SSH, on a TTY or in a kiosk, with the same code.
- The interface is limited to what a console can draw (see "Physical console constraints").
- A browser in kiosk mode was evaluated and ruled out for the panel: on an old Atom processor it is estimated at 150 to 600 MB of RAM. A web view remains reasonable as a remote view (phone or PC), not as the server's own screen.
- The possible evolution to a dedicated graphical mode, without a browser, is studied in [docs/dev/modo-grafico.en.md](dev/modo-grafico.en.md); it is not implemented.

## Static musl binary

**Context.** The servers to monitor mix distributions and versions (Debian, Ubuntu, Alpine, Arch) and architectures (x86_64 and aarch64). A binary linked against glibc fails as soon as the library version does not match.

**Decision.** Release binaries are built against `x86_64-unknown-linux-musl` and `aarch64-unknown-linux-musl`, with no dynamic dependencies. (September 2026, already in the first versions.)

**Consequences.**
- A single file runs on any modern Linux distribution.
- Dynamic libraries cannot be loaded: that is why addons are external processes (see below) and a graphical frontend that depends on SDL or GL is out of the question.
- Building for aarch64 from x86_64 requires a cross linker; CI builds both targets.

## One binary for kiosk and agent

**Context.** There are two roles: the kiosk (the screen) and the agent (an HTTP service on each server to be viewed). Keeping them as separate programs would duplicate the metric collectors and the data model.

**Decision.** It is a single executable. With no arguments it starts the kiosk; with `--agent` it starts the agent. The collectors, the models and the configuration schema are the same. (September 2026.)

**Consequences.**
- All nodes carry the same package and the same version; each node's configuration decides which role it plays.
- The agent inherits dependencies that only the kiosk needs (and the other way around). In exchange, deployment is a single artifact.
- The data the kiosk shows for another node is exactly what the agent produces, which simplifies contract tests.

## Plain HTTP with a bearer token; why there is no TLS yet

**Context.** The agent is queried from the kiosk inside a home or office network. Version 0.2.0 (2026-10-25) added bearer token authentication, but traffic is still unencrypted HTTP. The 2026-11-10 review flagged this as a known risk: the read token travels in the clear over the local network.

**Decision.** The risk is accepted for now. Agents must sit on a trusted network or behind a VPN, and the port is not exposed to the internet. TLS is not implemented in the binary yet. The two alternatives considered are: (1) run the agents over a VPN such as WireGuard, and (2) optional TLS with your own certificate; the estimated effort is high.

**Consequences.**
- Anyone who needs encryption today must put the agent behind a VPN or a tunnel (`agent.bind_address` allows binding it to the VPN interface).
- Since 0.3.0 the agent refuses to start if it listens on a non-loopback address and has no `agent.api_token` (`agent.allow_insecure_no_token` exists, at the responsibility of whoever uses it).
- An attacker on the same network who can read the traffic can reuse the read token. That is why the write token is treated separately (see the next decision).
- It remains in the [ROADMAP](../ROADMAP.md) as a topic under study.

## Two tokens: read and write

**Context.** The agent exposes two kinds of operations: reading metrics and the feed, and two POST routes (`/api/action` and `/api/ask`) that the kiosk assistant uses. A single token would let someone who can only read also write.

**Decision.** `agent.api_token` grants read access. The POST routes require a separate `write_token` and are disabled if it does not exist. (2026-10-26.) In addition:
- `/api/action` only accepts `ack` and `done` with a validated identifier, and is limited to writing one line to a file; the agent executes nothing.
- `/api/ask` only forwards to a loopback URL, with no redirects or proxy, and with caps on size and frequency.
- POSTs are rate-limited per IP before the token is checked, to slow down attempts to guess the write token.

**Consequences.**
- The write token should only travel over an encrypted channel (a VPN).
- The agent's attack surface stays bounded: there is no way for an HTTP request to launch commands.

## Versioned protocol

**Context.** The nodes of a fleet are not all updated at the same time. Up to version 0.2.x `/api/status` did not declare a version: a new field without a default value would have made a new kiosk show JSON errors against old agents.

**Decision.** `/api/status` includes `protocol` and `agent_version`, `GET /api/version` exists, and responses carry the `X-Sentinux-Protocol` header. New fields are added with `#[serde(default)]`, and there are contract tests with frozen responses from earlier versions. The kiosk shows a discreet notice if the agent has a different protocol or version. (2026-11-09.)

**Consequences.**
- Fleets with mixed versions are tolerated; an agent older than the versioning will always warn "no protocol version" until it is updated, and that is expected.
- Optional fields (for example `addons`) can be added without raising `protocol`; an incompatible change does raise it.
- Every model change requires thinking about backward compatibility and maintaining the fixtures.

## Addons as external programs with a manifest and a JSON contract

**Context.** The core should not know about specific services (a backup manager, a media server), and Rust has no stable ABI for dynamic libraries, besides the binary being static.

**Decision.** An addon is an external program, in any language, described by an `addon.yaml` manifest (`id`, `api`, `kind`, `command` as a list with no shell, interval, timeout, maximum output size, allowed environment variables, required binaries). Those of kind `data` print a single JSON object to standard output. All nodes carry the same addon catalog; which addon is active on each host is decided by that host, in `/etc/sentinux/addons.enabled.d/`, and deployment does not modify it. The manifest is YAML so as not to add a TOML library. (2026-11-09.)

**Consequences.**
- With no folders or manifests, behavior is identical to what it was before addons.
- The agent publishes its host's data addons in `/api/status`, so the kiosk shows them in the remote node view.
- A legacy mode (loose scripts in `addons.d/`) is kept with stricter checks; manifests take priority over it. The agent never executes `addons.d/`.
- Writing an addon does not require recompiling Sentinux.

## View addons that take over the terminal

**Context.** Some features (a file explorer, a gallery that plays video) need the full screen and their own keyboard, and do not fit in a data card.

**Decision.** A `kind: view` addon is activated with a key. The kiosk pauses the keyboard reader and the drawing, leaves the alternate screen, launches the program with the terminal inherited in its own process group, and when it finishes restores the screen and forces a full redraw. The core keys are reserved, and a test prevents a new key from clashing with an addon. (2026-11-09.)

**Consequences.**
- While the view is open, the collectors keep working in the background.
- Critical alerts that arrive during that time cannot be drawn until the view ends.
- The terminal hand-off is covered by tests but is still pending validation on a real physical console; the `kind: action` type (an action with confirmation, without yielding the screen) is designed and not implemented.

## Bounded addon execution

**Context.** The kiosk usually runs with high privileges. Previously, any file in the addons folder was executed, a hung script blocked the screen, and its output could inject escape sequences into the terminal.

**Decision.** Every addon runs with limits: a maximum time per addon, which on expiry kills the entire process group; `kill_on_drop`; null standard input; an output cap (16 KiB by default); limited concurrency; a clean environment with an allowlist of variables; all returned text is sanitized before it reaches the screen. Legacy scripts must have the execute bit and must not be writable by group or others. `run_as` can be set to run an addon as an unprivileged user, along with per-addon resource limits. (2026-11-09 and 2026-11-10.)

**Consequences.**
- A broken addon only affects its own card.
- Addons that depend on the inherited environment must request those variables in the manifest.
- Memory limits via `RLIMIT_AS` can break runtimes that reserve a lot of virtual memory (Go, JVM); they are adjusted or disabled per addon.
- An addon that detaches from its process group (for example with `setsid`) can outlive the timeout; this is a known limitation.

## No new dependencies without an explicit decision

**Context.** The goal is a small, auditable binary, and every dependency is attack surface and maintenance burden.

**Decision.** Every new dependency requires opening an issue and explaining what it replaces and what it costs. That is why, for example, the addon manifest is YAML (`serde_yaml` is already used) and argument parsing is custom. CI checks security advisories, licenses and sources with `cargo deny`.

**Consequences.**
- Some features are written by hand instead of importing a library.
- The `serde_yaml` dependency is listed as unmaintained in a security advisory (RUSTSEC-2024-0449); it was explicitly accepted in `deny.toml` because only local configuration files are read, and its replacement is pending.

## Collectors in their own tasks

**Context.** In the first versions the main loop waited on the network and on subprocesses: with a dead node or a hung network mount, the screen froze for seconds and keystrokes piled up.

**Decision.** Each collector (system, network, disks, weather, calendar, remote nodes, addons, feed) runs in its own task and delivers results through a channel. The main loop only applies results and draws. Timers skip missed ticks instead of accumulating them, a collector does not start another measurement until the previous one has been applied, and mounts that do not respond are marked as hung without spawning more threads. The first frame is drawn immediately, with the empty state. (2026-11-09.)

**Consequences.**
- The interface keeps responding with dead nodes, hung disks or slow addons.
- Data arrives with its own order and latency; the state must tolerate stale data (it is marked as obsolete).
- Testing the loop requires a paused clock and fake collectors.

## Redraw only on change

**Context.** On modest machines a continuous redraw costs CPU and adds nothing if nothing changed.

**Decision.** Drawing is not a frames-per-second loop: it happens on new data, key presses, size changes and the clock's change of second. There is a `ui.low_power` profile with longer intervals.

**Consequences.**
- No animations are added that force continuous redrawing, except while waiting for an assistant response.
- The process refresh is spaced out (every few seconds) because it is the most expensive part of collection.

## Physical console constraints

**Context.** A server's text console (kmscon or the kernel TTY) has limited fonts: there is no emoji, and some glyphs are drawn as diamonds or do not exist. On 2026-09-13 glyphs that rendered badly were fixed, and in 0.1.1 (2026-10-25) emoji were replaced with status icons.

**Decision.** The default styles use no emoji; icons come from the theme's icon set, which has an ASCII variant (`icon_style: ascii`). Braille glyphs are limited to the card history on tall screens and have an ASCII fallback. Important state does not depend on color alone: the gauges warn with words (ALTO (HIGH), LÍMITE (LIMIT)) and the status lamps have fixed text. There is a `ui.display: vga_ruidoso` profile with minimal decoration and more contrast for poor displays.

**Consequences.**
- Render tests check specific screen sizes (80x24, 120x40 and 227x54).
- Any new symbol must be checked on a real console, not just in a terminal emulator.

## Deployment with a package, manifest, health-based rollback and optional signing

**Context.** Copying the binary by hand leaves loose copies with inconsistent names and makes it impossible to know which version each server is running. A deployment key that runs things as root is, by itself, an entry point.

**Decision.** Deployment is done with a package (binary, addons, a version manifest and checksums) installed by a server-side script (`deploy/sentinux-install`). It verifies the checksum, keeps previous versions, restarts the service and, if the health check fails, goes back to the previous version. An orchestration script (`deploy/sentinux-deploy`) reads the host list, builds for each architecture and can deploy to a canary node first. Minisign signatures are optional; once a public key is installed they become mandatory. A drift checker (`sentinux-drift-check`) compares the version each agent is running. (2026-11-09.)

**Consequences.**
- `--version` includes the commit (`0.3.0+<sha12>`), so it is known what runs on each node.
- Without a signature, the deployment key is equivalent to root access on every host; that is why signing and a restricted key are documented.
- Each host's own configuration files are not touched by deployment, except those explicitly marked as managed.

## Untrusted remote text

**Context.** The kiosk shows text that comes from other processes and other machines: remote agents, the assistant feed, addon output. A fake or compromised agent could send escape sequences or huge responses.

**Decision.** All external text is stripped of control characters and bounded before it reaches the screen (`clean_text`). Responses from agents and the feed are capped at 256 KB. There is never an `unwrap()` or `expect()` on data coming from outside the process: if the kiosk process dies, the screen goes back to the login prompt.

**Consequences.**
- Process and node names are trimmed by cell width and by grapheme, not by bytes.
- Every new parser must treat its input as hostile.

## Internationalization: Spanish and English

**Context.** The project was born in Spanish and is published for a wider community. The bilingual interface has existed since September 2026.

**Decision.** All interface text lives in `src/i18n.rs`, in Spanish and in English; there are no loose strings in the views. Public documentation is published in both languages. Code comments and commit messages are in Spanish.

**Consequences.**
- Every interface change touches the text catalog.
- If a documentation translation differs from its original, Spanish is the source.

## About the development process and the history

The project is planned with small user stories, each with a `SNX-NNN` identifier: observable acceptance criteria, a list of what is out of scope and the files that may be touched. Acceptance tests are written before implementing, each story is delivered on its own branch and merged with a `--no-ff` merge, so that each change remains visible as a unit.

That full process was followed only in the first stories: SNX-001 to SNX-003 (late October 2026). Afterwards, between late October and 10 November 2026, a full review of the project was resolved in work phases organized by area (core, agent, deployment, addons and interface). Those changes were integrated with commits that carry no story identifier, and no retroactive stories exist for them: this document does not invent numbers that never existed.

That is why the public repository starts with a new history, at version 0.3.1, on the tree already reviewed for publication. The earlier history is kept privately.

From here on, changes follow the conventions in [CONTRIBUTING.md](../CONTRIBUTING.md): branches and pull requests against `main`, `--no-ff` merges, the story identifier at the start of the subject when there is one and, if not, the area as a prefix (`agente:`, `deploy:`, `ui:`, `docs:`).
