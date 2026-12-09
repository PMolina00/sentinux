# kiosk-runtime: loop, collectors and configuration reload

**English** | [Español](kiosk-runtime.es.md)

Development note for anyone who maintains kiosk mode. It describes what is already implemented (items K1-K9, K12, K13 and D1 of the robustness work, plus the configuration reload): how the main loop is kept free of blocking I/O, how the collectors are supervised and how the configuration is reloaded. At the end it lists the project's pending items. The examples use a fleet of example hosts (`nodo1` is the main kiosk with a physical panel).

Area: `src/main.rs`, `src/events.rs`, `src/runtime.rs`, `src/app.rs` (only the
runtime part), the system, disk, network, weather and calendar collectors, `config.rs`,
`brightness_manager.rs`, `console_inhibit.rs`, `proc_util.rs`, and the bare minimum of
`config_view`, `footer` and `i18n`.

## What changed

### Collectors out of the loop (K1, K2, K6, D1)
- `runtime::spawn_collectors` launches one tokio task per collector: system, network, disks, weather,
  calendar, remote nodes, addons (only if `addons.enabled`) and feed (only if configured).
  Each task uses `runtime::periodic`:
  - timer with `MissedTickBehavior::Skip`;
  - the first tick is immediate, so the initial load is asynchronous and the first frame is
    drawn with the empty state;
  - **"unapplied result" guard**: the collector raises its flag when it sends and the loop
    lowers it when it applies. While it stays raised, the collector skips its ticks. That is why there is never
    more than one result per collector in the queue, and since the task measures serially, two
    measurements never overlap either.
- Results arrive as `AppEvent::Data { generation, update: DataUpdate }`. The loop
  (`runtime::run_loop`) only applies them with `App::apply_update`.
- The system (sysinfo + Docker) runs entirely in `spawn_blocking`, and the `SystemCollector` is created
  inside the blocking thread. The calendar also runs in `spawn_blocking`.
- `App::reevaluate_alerts` is the single alert evaluation (there used to be 5 copies). It also
  adds the kiosk's own alerts: invalid config (critical) and keyboard down (warning).
- The 250 ms tick and the assistant's "wake-up" (`request_redraw`) are coalesced with a
  flag, so they do not pile up if the loop falls behind either. The channel is still unbounded, but
  all its producers are bounded.
- **Minor behavior change**: the network now uses its own `network.update_interval_sec`
  (before it ran on the system tick). Both default to 1.
- The addon_collector did not change internally: it was only moved to a background task, with its own last
  result as `existing_addons`. The same goes for remote nodes and the feed.

### Docker, brightnessctl and setterm (K3)
- The `docker ps` fallback was removed: it had no timeout and used the same socket (if the socket fails
  because of permissions, the CLI does too). The socket has a total deadline of 3 s and a cap of 4 MB.
  Before, `read_to_end` with a per-read timeout did not bound the total. Without the socket, only the
  `containerd-shim` processes are counted, as before.
- `proc_util::run_with_timeout` (spawn + `try_wait` + kill) for `setterm` (1 s).
  `brightnessctl` is launched with `spawn_with_timeout` (2 s) in `spawn_blocking`, without waiting for it
  from the key press.

### Disks (K4)
- On unix: `/proc/self/mounts` to know whether the path is a mount point (it does not touch the mounted FS,
  handles `\040`), and then `libc::statvfs` on the path. Before, `Disks::new_with_refreshed_list` was used
  for each mount on every tick, which did statvfs on **all** the system's mounts,
  including unrelated hung NFS mounts. Outside unix, sysinfo is kept.
- Mounts are queried in parallel (`join_all`), each in its own `spawn_blocking`.
- Circuit breaker: there is a global flag per path, which survives reloads. If the previous
  thread for that mount is still blocked, `Colgado (sin respuesta)` ("Hung (no response)") is reported and no
  other thread is launched. The flag is released by a `Drop` guard inside the thread, also on panic.
- `network_timeout_ms` applies only to network mounts. Local ones have a safety deadline
  of 5 s, so that a dying disk does not block the task forever.

### Keyboard (K5)
- `events::keyboard_reader` is generic over the stream, so that it can be tested. On an `Err` or
  an end of stream, it sends `AppEvent::InputError`, waits (backoff of 100 ms × 2ⁿ, maximum 5 s) and
  creates a new `EventStream`. On the first good event it sends `InputRecovered`.
- In the app, `InputError` shows an error toast and a "Fallo del teclado" ("Keyboard failure") alert until
  it recovers.
- **API for "yielding the screen"** (used by view addons, `kind: view`): `EventHandler::input()` returns an
  `InputHandle` with `pause()`, `resume()`, `is_paused()` and `wait_paused().await`.
  - `pause()` makes the reader **drop** its `EventStream` (crossterm stops reading stdin) and
    wait.
  - `resume()` creates a new one.
  - Expected sequence for a view addon: `pause()` → `wait_paused().await` → leave the
    alternate screen and raw mode → run the program → return to the alternate screen
    and raw mode → `terminal.clear()` → `resume()`.
  - While it lasts, it is best for the collectors to keep running (they do not draw).

### Notices without eprintln (K7)
- `WeatherCollector::fetch_with_notice` returns the notice instead of printing it.
- `App::log_notice` stores the last 32 notices in `App.notices` and, if `log_file` exists, appends
  them to that file in `spawn_blocking`. Consecutive repeated notices are skipped.
- No `eprintln!` remains in kiosk mode at runtime. Those in the agent (`agent.rs`) are not in
  this area and go to the journal.

### Configuration (K8)
- `AppConfig::load` returns a `ConfigLoadError` if the file exists but cannot be read or
  parsed. If the file does not exist, it returns the default values, as always (first
  start). `load_or_default` remains only for tests and tools.
- `save` → `write_atomic`: writes a temporary file `.<name>.tmp-<pid>-<nanos>` in the same
  directory (`create_new`, 0600), then `fsync`, `rename` and `fsync` of the directory. On
  an error it deletes the temporary file. It is saved to `App.config_path`, which is the `--config` path.
- **Decision on invalid YAML at startup**:
  - **Kiosk**: starts with default values, with a fixed critical alert ("config.yaml
    inválido", i.e. invalid, visible on the dashboard and the screensaver), a 30 s toast and **saving
    blocked**, which is only lifted by a successful `R`. Reason: with `Restart=always`, exiting with
    an error leaves the screen black or in a restart loop, explaining nothing to whoever is looking at the
    kiosk. Blocking saving avoids the real damage of the old bug: saving defaults over the file and
    losing nodes and tokens.
  - **Agent**: exits with code 2 and a clear message on stderr. The agent's defaults listen
    on `0.0.0.0` without a token, and starting like that without warning would be a risk.
- It is still pending that serde loses the YAML comments when saving. It is documented in the
  code.

### Configuration reload
- Saving from Config (`s`, or Enter on "Guardar y aplicar", i.e. "Save and apply") does this:
  1. atomic `save`;
  2. `App::apply_config` (complete);
  3. the loop sees `take_collectors_restart()`;
  4. `Supervisor::restart` aborts the tasks and launches new ones with the new config and `generation + 1`;
  5. old results left in the channel are discarded by generation. Each
     generation has its own flags, so an old task that has not been cancelled yet cannot
     block the new one.
- `apply_config` rebuilds:
  - the screensaver timeout;
  - the `BrightnessManager`, if its section changed;
  - the `AssistantClient`, and resets the feed if the node changed;
  - the list of remote nodes: keeps the data of those that remain and adds the new ones as
    offline;
  - the remote CPU history, trimmed to the nodes that remain;
  - addons, weather and disks, which are cleared if they were disabled or changed;
  - the active tab, bounded to those that exist;
  - the alerts.

  Theme, language, icons and the rest of `ui.*` are read from `app.config` on every frame.
- **Full reload**: with **`R`** in Config, `App::hard_reload` rereads `config_path`. If the
  file is valid, it lifts the block, applies everything and shows "✓ Configuración recargada
  desde …" ("Configuration reloaded from …"). If not, it keeps the current config and shows "✗ Error en config.yaml …" with the fixed
  alert.
- **Last resort**: with **`Ctrl+R`** in Config, `run_loop` returns `LoopExit::Reexec` and
  `main` does this:
  1. restores the brightness and the terminal;
  2. performs `exec` of `current_exe()` with the same arguments. If Linux reports
     `"/path (deleted)"` because the binary was replaced in a deploy, the new
     file at that path is executed. The console inhibitor is not restored, because the new process
     reactivates it.

  Outside unix it shows "solo disponible en Linux" ("only available on Linux").
- The keys appear in the help (`?`), in the editor footer (chip `R RECARGAR`, the last one, which
  is hidden first on narrow screens) and in `--help`.

### K9
- Top 4 processes: `select_nth_unstable_by` over `(pid, cpu, &Process)`. Only the
  names of the 4 chosen ones are copied.
- `App::current_tab()` and `total_tabs()` no longer build the `Vec<Tab>` (they are queried several times per
  frame and per key). `tabs()` remains for the header.
- Caching of `I18n` and `Theme` was **not done**:
  - `I18n::new` only compares a string;
  - `Theme::resolve` copies about 50 colors, and `ColorMode::detect` already caches the environment;
  - besides, it lives in `ui/mod.rs`, which is outside the scope of this work.

  If `perf` on a real kiosk shows it as hot, it can be cached in `App` with
  `RefCell<(key, Theme)>`.

### K12 and K13
- Signals (unix): SIGTERM, SIGINT and SIGHUP → `AppEvent::Shutdown`, and it exits through the
  normal path: `brightness_mgr.restore_on_exit()` (leaves dimming), restore the terminal and
  `Drop` of the inhibitor (`setterm` with a deadline). On Windows only Ctrl+C is handled.
- `ui.allow_quit` (default `true`): with `false`, `q`/`Esc` do not leave the dashboard and the footer
  does not offer `q`.

## New tests
- `runtime::tests`, with `tokio::time::pause`:
  - `slow_node_does_not_freeze_keys`: a fake node takes 60 s; the keys s, x, q are processed
    in under 1 s of virtual clock.
  - `collectors_skip_ticks_while_result_is_unapplied`
  - `config_reload_rebuilds_collectors_with_new_intervals`: `c` → `R` with the new file on
    disk → generation 2 with intervals of 9 s and 3 s and the theme applied.
  - `stale_generation_results_are_dropped`
  - `intervals_follow_config_with_minimums`
- `events::tests`:
  - `keyboard_reader_recovers_after_an_error`
  - `pause_drops_the_stream_and_resume_recreates_it`
  - `ticks_are_coalesced_while_the_loop_is_busy`
  - `backoff_grows_and_is_capped`
- `app::runtime_tests`:
  - `invalid_config_on_disk_is_never_overwritten`: includes the alert, R with the broken file and
    then fixed.
  - `save_writes_to_the_config_path_and_applies_everything`
  - `allow_quit_false_keeps_the_kiosk_running`
  - `current_tab_without_allocating_matches_tabs`
  - `input_error_shows_and_clears`
- `config::tests`: atomic saving (no temporary files, 0600 on unix), nonexistent file versus
  invalid YAML (not touched), and new fields with defaults.
- `disk_collector::tests`: parsing of `/proc/mounts` with escapes, circuit breaker (does not requery
  a hung mount) and output order.
- `system_collector::tests`: `pick_top`, and top ≤ 4 sorted.
- `proc_util::tests`: nonexistent program, and `sleep 5` killed when the deadline expires (unix).

`Cargo.toml`: `tokio` with `test-util` **only in `[dev-dependencies]`**, for the paused clock.
It does not change the binary or `[profile]`.

## How to test by hand
1. A nonexistent node in `remote_nodes.servers` (for example `10.255.255.1:9095`) and
   `timeout_ms: 5000`: the keys respond instantly. Before, the screen froze for about
   5 s every 5 s.
2. Hung NFS: on a network mount, `iptables -A OUTPUT -d <nas> -j DROP` and then `df`. The
   card shows "Timeout" and then "Colgado (sin respuesta)", and the number of threads
   (`ls /proc/<pid>/task | wc -l`) does not grow. **Still to be verified on real hardware.**
3. Break `config.yaml` (for example, leave a bracket open) and start the kiosk: the critical
   alert appears, and saving in Config shows "✗ … no se guarda" ("not saved"). Fix the file and
   press `R`: it is applied. `sentinux --agent` with the same file exits with code 2.
4. In Config, change the theme or the language and press `s`: it is applied instantly and saved to the
   `--config` path. Edit `system.update_interval_sec` by hand and press `R`.
5. `systemctl stop sentinux` while on the screensaver: the brightness returns to the active value and the
   console recovers blanking. **Still to be verified on a real kiosk.**
6. `Ctrl+R` in Config: the process is replaced (the PID does not change with exec) and redraws.
   **Pending: only the compilation on Linux was verified, not interactive execution.**

## Verification done
- `cargo test` and `cargo clippy --all-targets -- -D warnings` pass with no warnings, on both Windows and Linux.
- Pending: the TUI was not run interactively on kmscon.

## Pending / discovered along the way
- **config.yaml comments**: saving from Config loses them (serde). If it is a nuisance, a YAML editor
  that preserves comments can be used, or only the touched fields can be saved.
- **setterm**: it runs with stdout on `null` (before it did too, with `.output()`). setterm's `--blank`
  and `--powersave` options write escape sequences to stdout, so they
  probably never had any effect: what works are the `print!("\x1b[9;0]…")` calls. It is worth
  verifying on a real kiosk and removing setterm if it is redundant.
- **Blocked NFS thread**: when the deadline expires, the `spawn_blocking` thread stays alive until
  the kernel returns control. The breaker guarantees there is at most one per mount, but
  cannot kill it. Mounting with `soft,timeo=` would solve it on the system side.
- **Mount point detection**: if there is no `/proc`, the path is assumed to be a mount. A
  bind mount is detected as a mount (correct).
- **The network now has its own interval**: if anyone had `network.update_interval_sec`
  set to something other than 1, it is now respected.
- **Assistant tab**: no feed data until the first response, because the feed is no longer
  awaited before the first frame. It is the same as any other collector, but the screensaver does not
  show the Assistant page until it arrives.
- **`App.notices`** is not shown yet in any view: pending (for
  example, a list of "notices" in the help or in Config).
- **The "Reloaded" state** is shown in Config with the "GUARDADO" ("SAVED") lamp (the view decides by
  the ✓/✗ prefix). The config_view redesign can distinguish it.
- **Config view protection** (K13, second half): it is still editable without a PIN; it remains pending.
- **`request_redraw`** uses a global `Mutex<Option<Sender>>`: if several `EventHandler`s are created in
  the same process (parallel tests), it keeps the last one. It does not affect the binary.
