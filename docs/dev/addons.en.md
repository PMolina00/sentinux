# addons: addon system v1

**English** | [Español](addons.md)

Development note for whoever maintains the core's addon system. It describes what is already implemented in version 0.3.0 (first part) and a second iteration (configuration contract, per-addon user, resource limits and new addons), together with the decisions taken, the deployment risks and the project's pending items. `kind: action` is a design proposal that is not implemented. The examples use a fleet of example hosts (`nodo1` to `nodo4`; `nodo1` is the main kiosk, `nodo2` the second kiosk with the gallery, `nodo3` and `nodo4` only run the agent).

Area: `src/addons/` (new), `src/collectors/addon_collector.rs`, `src/models/addon.rs`,
the addons part of `alert_evaluator.rs`, `config.rs` (`AddonsConfig`, `CustomAddonConfig`),
`ui/components/addons_card.rs`, and the minimum in `app.rs`, `runtime.rs`, `events.rs`, `main.rs`,
`agent.rs`, `models/remote_node.rs`, `remote_node_collector.rs`, `footer.rs`, `help_overlay.rs`,
`ui/mod.rs` (1 line), `remote_node_view.rs`. Examples in `addons/` and `addons.d/`.
Guide for authors: `ADDONS_GUIDE.md` (contract, manifest, security, views, migration).

## What was done (by item)

| # | Done | Where |
|---|---|---|
| 1 | Hardened legacy: +x (unix), excluded extensions, permissions/owner (visible warning), ordering by id, duplicates rejected | `addons/discover.rs::discover_legacy`, `check_trusted` |
| 2 | Bounded execution: `kill_on_drop`, `process_group(0)` + `kill(-pgid)` on timeout, null stdin, bounded stdout/stderr, `env_clear` + allowlist, `SENTINUX_*`, `current_dir`, semaphore, limits, `run_as` | `addons/exec.rs` |
| 3 | Manifest + activation + `custom_addons` with array; empty = same as before; broken manifest isolated | `addons/discover.rs`, `config.rs` |
| 4 | Contract v1 (`id`/`api` optional, `alerts[]`+`alert`, `key`), sanitization, stable ids, `stale_since`/`consecutive_failures`, dimmed card with age and paginated | `models/addon.rs`, `alert_evaluator.rs`, `addons_card.rs` |
| 5 | Views: dynamic key with conflicts, footer and help, terminal handover after `TerminalHandoff`, `max_session_sec`, error toast | `addons/view.rs`, `runtime.rs::run_loop_with`, `app.rs` |
| 6 | `kind: action` modeled and rejected ("not supported yet") | `discover.rs::common_checks` |
| 7 | Agent: `data` addons in the background, optional `/api/status.addons` (without bumping `protocol`); kiosk: node view + alerts | `agent.rs::spawn_agent_addons`, `remote_node.rs`, `remote_node_view.rs` |
| 8 | `addons/adguard`, `addons/demo-vista`, `ejemplo_ups.sh`/`bateria.sh` fixed, +x in git | `addons/`, `addons.d/` |
| 9 | Docs: ADDONS_GUIDE (rewritten), ARCHITECTURE, CHANGELOG, this file, example `config.yaml` | |
| 10 | Tests (see below) | |

## Decisions (and why)

- **Scheduler instead of `join_all` per tick.** The addons task runs `tick()` every 1 s
  (`ADDON_TICK`): it rediscovers every `update_interval_sec`, collects results and launches the ones
  that are due, each in its own task of a `JoinSet`. This way each addon has its own interval and an addon with a
  30 s timeout does not delay the others. It only emits when something changed (it does not re-evaluate alerts
  every second). The first round waits for the first complete round, so the card is not shown
  empty for a moment (as before). Dropping the collector (config reload) aborts the
  `JoinSet` → `kill_on_drop` and the group guard kill the children.
- **`DataUpdate::Addons` became `Box<AddonsSnapshot>`** (data + views + new warnings).
  Minimal change in `events.rs`/`app.rs`/`runtime.rs` (see `kiosk-runtime.en.md`).
- **Process group**: data addons only. The `GroupKill` guard is dropped *before* the
  `Child`: the leader is still not reaped, so the pgid cannot have been reused. After a normal
  exit the group is **not** killed (this avoids killing a recycled pgid); a grandchild that keeps
  stdout open makes the timeout expire, and then the whole group does die.
- **Views** (updated in the second iteration, see below): they now get their own group and become
  the foreground group of the TTY; before, they shared a group with the kiosk (a Ctrl+C in the
  view also sent SIGINT to the kiosk: `drop_terminal_sigint` still discards that event).
- **HOME**: data → `HOME=$SENTINUX_STATE_DIR` (do not read `~/.netrc` and other dotfiles of the
  kiosk user, who is usually root; do not write caches in /root). Views → real HOME
  (a file explorer needs it), except with `run_as`.
- **`env` accepts a list (inherit) or a map (fixed value)**: the original form only allowed the list, but without the
  map the host activation could not set `ADGUARD_ENV` without touching the systemd unit.
- **Precedence**: manifest > custom > legacy. Between different sources the loser only leaves
  a warning in the log (migrating `adguard.sh` → `addons/adguard` does not leave a red row); inside `addons.d/` a duplicate is rejected visibly (decision D7).
- **No +x = warning only in the log** (no row in the card): removing the bit is the
  classic way of disabling a script (as with `run-parts`). Insecure permissions, broken manifest, unsupported
  api, key conflict, `action`: **visible row** `FALLO rechazado: …` ("FAILED rejected: …").
- **Stale data keeps its alerts**: an addon breaking must not silently erase a standing
  alert. The card shows it dimmed with "hace N s" ("N s ago").
- **The agent never runs `addons.d/` or views**: on a node with an agent (nodo3, nodo4) there could be
  an `/opt/sentinux/addons.d` with scripts that do not run today; enabling them on their own would be a silent
  change, and as root. Only explicit activations or `custom_addons`.
- **Reserved keys** in `addons::RESERVED_CHARS`. The test
  `runtime::tests::reserved_keys_cover_every_core_key` presses every non-reserved ASCII character
  on every tab and requires that nothing changes: if app.rs gains a key, the test forces it
  to be reserved.
- **Core limits**: interval 2 s–24 h, timeout 100 ms–30 s (default 2 s, as it always was), output 1 KiB–1 MiB (default 16 KiB), stderr 4 KiB, concurrency 1–16 (default 2),
  view session ≤ 24 h. They are clamped without warning.
- **No new dependencies.** `serde_yaml`, `libc` (unix) and `tokio` were already there.

## `kind: action` (proposed design, not implemented)

Like a view but without handing over the screen: key → confirmation dialog in the TUI
("Reiniciar AdGuard? Enter/Esc" — "Restart AdGuard? Enter/Esc") → bounded execution like a data addon (timeout,
clean environment, no TTY) → toast with the result (first line of stdout or the error).
Manifest: `kind: action`, `key`, `confirm: "text"`, `timeout_ms`. Remote ones would require a
`POST /api/addon-action` with `write_token`, rate limiting and a closed list of ids in the agent;
none of that was done. Today it is rejected with "kind: action no soportado aún" ("kind: action not supported yet").

## How to test

- `cargo test --release` and `cargo clippy --release --all-targets -- -D warnings` (Windows and Linux; some Linux tests are ignored or compiled only on unix).
- Key tests:
  - no addons = identical: `addons::ui_tests::without_addons_the_dashboard_is_identical`
    (buffer comparison with addons enabled with nothing vs disabled, 3 sizes). In addition, the render with and without the addons system
    was compared by hand (dashboard at 3 sizes + help, masked
    digits): identical.
  - nonexistent folder: `discover::tests::nothing_configured_is_empty`,
    `addon_collector::tests::no_addons_gives_one_empty_snapshot_then_nothing`.
  - broken manifest isolated, unsupported api, action, different id, activation without catalog:
    `broken_manifest_is_isolated`.
  - id collision / precedence: `legacy_filters_extensions_and_duplicates`,
    `precedence_manifest_over_custom_over_legacy`.
  - permissions and +x (unix): `unix_permissions_and_exec_bit`.
  - timeout kills the group (Linux): `exec::tests::timeout_kills_the_whole_process_group`
    (a grandchild `sleep 60 &` dies).
  - output cap: `output_cap_is_enforced` (cuts without waiting for the timeout).
  - sanitization: `models::addon::tests::sanitize_strips_escapes_and_caps_lengths`,
    `runs_with_null_stdin_and_parses`, `exit_code_and_stderr_are_reported`.
  - `alerts[]` and `alert`, stable ids: `models::addon::tests::*`.
  - terminal handover with a fake command: `runtime::tests::view_key_hands_over_the_terminal_and_redraws`,
    `failing_or_missing_view_shows_a_toast_and_returns`,
    `without_a_real_terminal_the_view_is_refused_with_a_toast`.
  - key conflict: `discover::tests::view_key_conflicts_are_rejected`,
    `reserved_keys_cover_every_core_key`.
  - `/api/status` with `addons` and old JSON without the field:
    `addons::ui_tests::status_payload_with_and_without_addons`; node view and remote
    alerts: `remote_node_view_shows_the_node_addons`.
  - the repo's examples validate: `repo_example_addons_are_valid`.
- Smoke test already done on the build machine: `sentinux --agent` on 127.0.0.1 with `addons/adguard` enabled
  (without `adguard.env`) → `/api/status` returns `addons[0]` with "Falta adguard.env" ("adguard.env is missing"). OK.
- By hand on a kiosk (**pending verification**: the TUI was not run on a real TTY):
  1. `touch /etc/sentinux/addons.enabled.d/demo-vista.yaml` → within ≤10 s `V DEMO VISTA` appears
     in the footer; `v` → the demo's screen; any key → the dashboard returns, redrawn.
  2. `chmod 777 /opt/sentinux/addons.d/x.sh` → row `FALLO rechazado: … escribible` ("FAILED rejected: … writable").
  3. An addon `sleep 60 & sleep 60` with `timeout_ms: 500` → `pgrep sleep` empty after 1 s.

## Risks / deployment

- **Breaking change** (CHANGELOG): on a host with legacy scripts (such as `nodo1`), the scripts in `/opt/sentinux/addons.d/` without
  `+x`, with an excluded extension or with open permissions stop running. Check beforehand:
  `ls -l /opt/sentinux/addons.d/` (owner root, no group/other `w`, `x` on the ones that should run).
  The environment is no longer inherited: if `respaldo-nube.sh` uses unit variables (e.g. rclone),
  it must be migrated to a manifest with `env:`.
- The legacy `adguard.sh` read `/opt/sentinux/adguard.env`; the new addon reads by default
  `/etc/sentinux/adguard.env` (or `ADGUARD_ENV`). When enabling `addons/adguard`: move the
  file or put `env: {ADGUARD_ENV: /opt/sentinux/adguard.env}` in the activation.
- `/run/sentinux/addons` can only be created as root. With the kiosk as root it works; otherwise
  `$TMPDIR/sentinux-addons-<uid>/<id>` is used. Better: `RuntimeDirectory=sentinux` in the
  units (see `despliegue.en.md`). The agent's unit with `ProtectSystem=strict`/`PrivateTmp` may
  force the fallback into a private /tmp: **pending verification**.
- `run_as` from the agent: if the unit has an empty `CapabilityBoundingSet=` (proposal A7 of `agente-protocolo.en.md`), the
  process will not be able to setuid and every addon will fail with the warning "sin permiso" ("no permission"). `CAP_SETUID CAP_SETGID` would have to be
  added, or `run_as` not used there.

## Pending items and incidental findings

- **i18n**: new texts are in fixed Spanish (rejection reasons, toasts). "hace N s" does respect the
  language. `i18n.no_addons()` ("No hay addons activos en addons.d/" — "There are no active addons in addons.d/") and the Config label
  "Ejecutar scripts addons (addons.d/)" ("Run addon scripts (addons.d/)") were left outdated (pending).
- **Warnings not visible on screen**: the warnings (no +x, shadowed by precedence, `run_as`
  without a user) go to `App.notices` and to `log_file`; `App.notices` is still not shown in
  any view (pending, already noted in kiosk-runtime.en.md).
- `remote_nodes_card` and `nodes_view` do not show the remote addons (only the node view).
  A downed node keeps its (stale) addons but does not generate addon alerts.
- ~~The kiosk does not check `requires.bins`~~: resolved in the second iteration (rejection on discovery).
- Views under **kmscon** and `mpv --vo=drm` on another VT: not prototyped (pending). Ctrl+Z inside
  a view would also stop the kiosk (terminal in cooked mode).
- No `systemd-run`/cgroups per addon (pending): CPU is not limited; memory and processes
  are, with `setrlimit` (second iteration).
- There is no reload via inotify: rediscovery happens on an interval (≤ `update_interval_sec`).
- The agent version mismatch warning will keep firing in staggered deployments
  (unrelated, already noted in agente-protocolo.en.md).
- Finding: the repo's `ejemplo_ups.sh` and `ejemplo_backup.py` never worked with the old
  code (it required `id`); and the `alerts[]` of `bateria.sh` were lost. With v1 they work.
- Finding: the scripts in `addons.d/` were in git with mode 100644; with the mandatory bit
  they would have stopped running on a fresh checkout. They are now 100755.
- Finding: `.gitattributes` did not force LF on scripts without an extension (`addons/*/run`); a
  checkout on Windows would leave them with CRLF. Added `addons/** addons.d/** eol=lf`.
- `respaldo-nube` (only on nodo1): how to convert it is in ADDONS_GUIDE.md §9.

---

# Second iteration: configuration contract, per-addon user, limits and new addons

Area: `src/addons/` (`exec.rs`, `discover.rs`, `view.rs`, `mod.rs`, `script_tests.rs`),
`addons/` (adguard, respaldo-nube, restic, smart), gallery (`docs/dev/galeria.en.md`), `ADDONS_GUIDE.md`.
Outside the area, one line in `runtime.rs` (test `view_spec`: `run: Default::default()` because of the new field).

| Finding | What was done | Where |
|---|---|---|
| A1 | `SENTINUX_CONFIG_DIR` = parent folder of `enabled_dir` (`/etc/sentinux`) in every addon's environment; documented contract (`<id>.yaml`/`<id>.env` for config, `SENTINUX_STATE_DIR` for volatile state) | `exec.rs::config_dir_of`, `ExecEnv::environment`, ADDONS_GUIDE §3 |
| A3 | `requires.bins` is checked in `PATH` on discovery; if missing, rejection `falta en PATH: x (instalar: apt install y)` → `rechazado` row + warning. `discover_with(cfg, mode, &has_bin)` injects the check (tests) | `discover.rs::missing_bins_reason`, `bin_in_path` |
| A5 | `run_as` also in the activation (`pick_run_as`: the addon's takes precedence over the global one); supplementary groups are **kept**: they are computed in the parent with `getgrouplist` and the child does `setgroups`+`setgid`+`setuid` in `pre_exec` (only if root); std's `cmd.uid()` is no longer used, since it wiped the groups | `exec.rs::ChildSetup`, `lookup_user`, `user_groups` |
| A6 | Views with their own group + TTY foreground (`take_foreground`/`reclaim_foreground`); when `max_session_sec` expires: SIGTERM to the group, 2 s, SIGKILL to the group. Data limits: `RLIMIT_AS` (`max_memory_mb`, 1024 MiB by default in manifests, 0 = no cap) and `RLIMIT_NPROC` (`max_procs`, no cap by default), in manifest or activation | `view.rs::launch_view`, `exec.rs`, `mod.rs::RunOpts` |
| Migration | `addons/respaldo-nube` v1 (from a legacy script); `adguard` reads `$SENTINUX_CONFIG_DIR/adguard.env` with fallback to `/opt/sentinux/adguard.env`; table of differences in ADDONS_GUIDE §9 | `addons/` |
| New | `addons/restic` and `addons/smart` (standard python3), with fixtures and tests | `addons/*/fixtures`, `script_tests.rs` |
| Rejections | `AddonsSnapshot::rejections() -> Vec<(&str id, &str reason)>` | `mod.rs` |

## Showing rejections in the UI

Rejections already reach the UI through two paths that do not change: (1) `AddonData { rejected: true,
error_message: Some(reason) }` rows in `AddonsSnapshot.data` (the card already draws them as `FALLO …`) and (2)
a line `addon '<id>' rechazado: <reason>` in `AddonsSnapshot.notices` (→ `App.notices`). For a
warnings view (pending) use **`AddonsSnapshot::rejections()`**, which returns `(id, reason)` already in plain text
(example reasons: `falta en PATH: smartctl (instalar: apt install smartmontools)`,
`activado pero no está en el catálogo (...)`, `archivo inseguro: ... escribible por grupo u otros`,
`la tecla 'g' ya la usa el addon x`). Reasons are sanitized when displayed (`AddonData::sanitize`,
cap of 160 characters).

## Decisions

- **The view's group and the TTY.** To kill the whole group the view needs its own pgid, but a background
  group receives SIGTTIN/SIGTTOU when using the TTY. Shell-style solution: the child calls `tcsetpgrp(0, getpid())`
  in `pre_exec` (SIGTTOU ignored for an instant, async-signal-safe) and the kiosk calls `reclaim_foreground()`
  as soon as it returns from `wait()`, **before** touching the keyboard or `enable_raw_mode`. If stdin is not a TTY (tests)
  it does nothing. **Pending verification on a real TTY and under kmscon** (it must be tested on a real kiosk such as `nodo2`: launch `demo-vista`,
  exit, and check that the keyboard responds; and with a short `max_session_sec`).
- **`openvt -w`**: the child of `openvt` calls `setsid`, so it does **not** belong to the view's group and survives the
  group kill. With the gallery's `vt` strategy, mpv has to be closed by other means (see galeria.en.md).
- **`setgroups` from the parent.** `initgroups` inside `pre_exec` is not async-signal-safe (NSS may allocate
  memory after a multithreaded `fork`); that is why the gids are computed before the `fork`.
- **Limits only for manifests.** `custom_addons` and legacy keep the previous behavior (no cap) so as not to
  break existing scripts with an unexpected `RLIMIT_AS`.
- **`RLIMIT_AS` and not `RLIMIT_DATA`**: `RLIMIT_DATA` does not cover `mmap` on kernels < 4.7 and is hard to predict; `AS`
  does cut off runtimes that reserve a lot (Go, JVM): raise `max_memory_mb` or set 0 for those addons.
- **The repo's data scripts use no external dependencies.** They parse with the standard library's `json` and
  degrade to a valid JSON (`warning`) if the tool is missing; they never exit with a code ≠ 0 except on a failure of the
  interpreter itself.

## How to test

- Linux (the group/limit tests are `cfg(target_os = "linux")` and the script ones `cfg(unix)`):
  `cargo test --locked addons` — includes `exec::tests::{resource_limits_are_applied_to_data_addons,
  view_timeout_kills_the_whole_process_group, per_addon_run_as_overrides_global, lookup_user_keeps_supplementary_groups}`,
  `discover::tests::{missing_required_bins_reject_with_clear_reason, activation_sets_run_as_and_limits,
  legacy_id_comes_from_file_stem_and_v1_replaces_it}` and `script_tests::*` (restic, smart, respaldo-nube, adguard
  with fixtures; skipped if there is no `python3`).
- By hand, an addon with a fixture: `cd addons/smart && SMART_FIXTURE=fixtures/ok SMART_MOUNTS=/ SENTINUX_STATE_DIR=/tmp ./run`
  and `cd addons/restic && RESTIC_FIXTURE=fixtures/nodo3.show RESTIC_NUBE_JSON=fixtures/respaldo-nube.json RESTIC_NOW=1794338100 ./run`.
- Real `setuid`/`setgroups` require root: there is no automatic test (only the resolution). Manual test:
  `addons.run_as: <user>` with the kiosk as root and a view that runs `id`.

## Pending items of the second iteration

- Pending: verify the TTY handover under kmscon (above) and the group kill with the gallery.
- The agent unit's hardening (`CapabilityBoundingSet`, `PrivateDevices`, `ProtectSystem=strict`) may prevent
  `setuid/setgroups` (run_as) and `smartctl`'s access to `/dev/sd*` (it needs `CAP_SYS_RAWIO`/`CAP_SYS_ADMIN` and visible
  devices): check on the storage host (`nodo3`) when deploying `smart`.
- `smart`: the "reallocated sectors growing" state lives in `/run` and is lost on reboot (the first pass after a
  boot only sets the baseline).
- The UI still does not show `App.notices`/`rejections()` (pending).
