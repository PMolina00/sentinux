# Gallery (addon `kind: view`)

**English** | [Español](galeria.es.md)

Development note for anyone who maintains or modifies the `galeria` addon. It describes what is already implemented (modules, decisions and assumptions) and collects the project's pending items and unverified points. The examples use a fleet of example hosts: `nodo2` is the second kiosk, the one with the gallery.

Code: `addons/galeria/` (standalone Cargo project, empty `[workspace]`). General addons guide: `ADDONS_GUIDE.md`.

## What is there
Modules: `config` (YAML + state), `fsx` (confinement, listing, counts), `player` (mpv arguments, strategies),
`preview` (chafa -> Ratatui lines via an SGR parser, ffprobe), `app` (state/keys), `ui` (render), `main` (loop, panic hook).
Dependencies: ratatui 0.29, crossterm 0.28, serde, serde_yaml. No tokio. Release binary ~0.8 MB (aarch64, LTO, strip).

## Decisions
- Colors: only the 16 ANSI colors, which work in any terminal/kmscon with no fallback logic. The core's themes are not read (separate process); visual consistency: header with a cyan chip, gray frames, footer with keys.
- Confinement: `canonicalize` + `starts_with` by components (`/mnt2` does not fall under `/mnt`). It is applied when navigating, when listing (symlinks that escape are hidden) and again right before playing.
- The preview and ffprobe are computed only when there are no key presses (200 ms poll), one file at a time, with a one-entry cache. Synchronous: chafa on a huge image can freeze for a moment on modest machines.
- The folder's mtime is polled every `poll_secs` (3). A directory mtime does not detect content changes of an already existing file (only additions/removals).
- Esc in the gallery goes back to the browser; Esc/q in the browser exits. `q` always exits.
- `panic = "abort"` in release, with a hook that restores the terminal first.
- The openvt commands: `openvt -s -w -c N -- mpv ...`; after it finishes, `chvt return_vt` is run best-effort.

## Additional assumptions (configurable)
- Activation: `/etc/sentinux/addons.enabled.d/galeria.yaml`; the id comes from the file name (no `id` field),
  content `enabled: true` (or empty); `addons-sync` creates it with the mark `# gestionado-por: sentinux-deploy`. The kiosk
  re-reads it every `addons.update_interval_sec`; on nodo2 it runs under `kmsconvt@tty1`.
- Playback VT `2`, return VT `1` (config `vt`, `return_vt`).
- Config path (first existing file): `$GALERIA_CONFIG`, `$SENTINUX_CONFIG_DIR/galeria.yaml`, `/etc/sentinux/galeria.yaml`, `$SENTINUX_STATE_DIR/../galeria.yaml` (legacy), `~/.config/sentinux/galeria.yaml`. Field `vo` (default `drm`; `sdl` for GPUs without DRM atomic) and state in `$SENTINUX_STATE_DIR/galeria.yaml`.
- `requires: { bins: [mpv, openvt], apt: [mpv, kbd] }`; `chafa` is not in requires (optional). `openvt`/`chvt` come
  from `kbd`, which is in sentinux-install's closed list (`curl mpv chafa jq kbd`); `kbd` has no binary with its
  own name, which is why `--instalar-deps` also checks `dpkg-query`.

## Second iteration: mpv errors and decoding warning
- **A2a, visible mpv errors.** `player::run(cfg, cmd, log)` redirects the stderr of the launched process (openvt, or mpv in
  `directo`) to `$SENTINUX_STATE_DIR/mpv.log`, and `build_cmd_logged` adds `--log-file=<same file>` right before mpv's
  `--` (with `openvt` mpv's stdio is the VT, so the inherited stderr is not enough). If the exit code is not 0,
  `failure_message` puts the last 3 useful lines of the log's tail (16 KiB) into `app.error` (status bar, one truncated line):
  error lines first (`[e]`/`[f]`, "failed", "denied"...), without timestamps, the last one first
  because the bar truncates on the right. Tests: `player::tests::{cola_del_log_*, run_deja_stderr_en_el_log_y_lo_resume, log_*}`.
- **A4, software decoding warning.** `preview::ffprobe_video` (`-select_streams v:0 -show_entries
  stream=codec_name,width,height -of default=noprint_wrappers=1`) + `preview::playback_warning(cfg, info)` (pure logic).
  Config: `sw_decode_max_height` (default `null` = no warning; on a modest machine such as `nodo2` it would be advisable to set it to 720) and `warn_codecs` (`hevc, av1, vp9`).
  It warns if height > maximum **or** the codec is in the list, never if `sw_decode_max_height` is `null`. In `main::play`
  up to 8 videos of the selection are checked (those with a video extension); the warning is printed on the console 1.5 s before
  launching mpv, playback proceeds anyway, and the warning stays in the status bar (`app.notice`) if mpv does not fail. Synchronous ffprobe: ~50 ms per
  local file; on slow NFS it could be noticeable (hence the limit of 8).
- `build_cmd` remains only for tests; the code uses `build_cmd_logged`.
- Closing mpv through `max_session_sec`: the core now kills the view's process group, but the child of `openvt -w`
  calls `setsid` and does **not** belong to that group: if the session expires in the middle of a video with the `vt` strategy, mpv may
  keep running on the other VT. Pending for the project: do not set `max_session_sec` in the gallery, or kill mpv via VT/`chvt` on return.

## Not verified (pending for the project)

- Behavior of `mpv --vo=drm` under kmscon (whether kmscon releases DRM master when switching VT, whether it returns to tty1 cleanly, whether `directo` is needed). It could not be tested without mpv or a real kiosk. This is the main risk.
- Real performance on a modest machine (720p H.264 in software).
- The terminal handover by the core; only the binary was run in tests, not a real TTY: raw mode/alternate screen and the play->restore cycle have no automated test.
- chafa and ffprobe were never run (SGR parser tested with synthetic text).

## Pending / ideas
- Navigation in folders with thousands of files (list_dirs counts the media of each subfolder on entry: cost O(subfolders*files)).
- Unicode width of names (they are truncated by number of chars, not by cell width).
- Playlist playback with many files: they are passed as arguments; use `--playlist=` if it exceeds ARG_MAX.
- Asynchronous preview (thread) and video frame thumbnail (ffmpeg).
- Blocking/visibility of the `g` key if deps are missing (the core must do this with `requires`).
- There is no entry type for delete/rename (on purpose: read-only).

## Verification
The test suite of `addons/galeria/` (`cargo test`) and `cargo clippy --all-targets -- -D warnings` pass in CI; the symlink test only runs on Linux. The release binary is under 1 MB (aarch64, LTO, strip).
