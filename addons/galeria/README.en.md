# sentinux-galeria

**English** | [Español](README.md)

The examples use a fleet of four hosts: `nodo1` (main kiosk with a physical panel), `nodo2` (second kiosk, with the gallery), `nodo3` (storage server, agent only) and `nodo4` (remote cloud server, agent only). This addon is intended for `nodo2`.

Sentinux view addon (`kind: view`, key `g`): a console media browser,
a gallery with preview (chafa, optional) and playback with `mpv --vo=drm`.
Standalone Rust program (not part of the root workspace).

```
cd addons/galeria && cargo build --release --locked   # -> target/release/sentinux-galeria
```

`sentinux-deploy` builds it for each musl target, and the package (`/opt/sentinux/addons/galeria/`)
ships only `addon.yaml`, `galeria.example.yaml`, this README and the `sentinux-galeria` binary (0755).

System dependencies: `mpv` (required), `kbd` (openvt, `vt` strategy), `chafa` and `ffprobe` (optional).
`sentinux-deploy --instalar-deps` installs `mpv` and `kbd` (the closed list of `sentinux-install`).

## Activation
`/etc/sentinux/addons.enabled.d/galeria.yaml` (the id is the file name; no `id` field):

```
enabled: true
```

Across the fleet, `sentinux-install addons-sync` creates it (with the `# gestionado-por: sentinux-deploy` marker) if the host
has `galeria` in `addons` of `deploy/hosts.yaml`. It requires `addons.enabled: true` in config.yaml. No restart is
needed: the kiosk rereads the activations every `addons.update_interval_sec`; on `nodo2` the kiosk runs under
`kmsconvt@tty1` (`systemctl restart kmsconvt@tty1` to force it).

## Keys
- Browser: `Enter`/`l` enter, `Backspace`/`h` go up, `Tab` switch root, `o`/space open the folder gallery, `.` hidden files, `q`/Esc quit.
- Gallery: `Enter` play the selected item, `p` image slideshow, `l` loop everything, `r` shuffle, `s` sort by name/date, `Esc` back to folders, `q` quit (returns to Sentinux, code 0).
- mpv: `q` quit, space pause, arrows seek.

## Configuration
See `galeria.example.yaml`. Lookup order: `$GALERIA_CONFIG`, `$SENTINUX_CONFIG_DIR/galeria.yaml`, `/etc/sentinux/galeria.yaml`, `$SENTINUX_STATE_DIR/../galeria.yaml`, `~/.config/sentinux/galeria.yaml`. The `vo` field (default `drm`, `sdl` on GPUs without DRM atomic); with no file, defaults apply.
Last folder: `$SENTINUX_STATE_DIR/galeria.yaml` (or `~/.config/sentinux/galeria-estado.yaml`).

mpv log: `$SENTINUX_STATE_DIR/mpv.log` (`/run/sentinux/addons/galeria/mpv.log`; without that variable,
`<temp>/sentinux-galeria-mpv.log`). It receives mpv's `--log-file` and the stderr of `openvt`/mpv; it is truncated on each
playback. If mpv exits with a code != 0, the status bar shows the last 2-3 useful lines (error lines first).

Performance warnings (`sw_decode_max_height`, `warn_codecs`, see `galeria.example.yaml`): with `ffprobe` installed and
`sw_decode_max_height` set, before playing a video a warning is shown ("puede verse a tirones en este equipo", i.e. it may stutter on this machine) if its
height exceeds the limit or its codec is in the list (default `hevc, av1, vp9`); it plays anyway. Off by default.

Strategies: `vt` (default) launches `openvt -s -w -c N -- mpv ...` because kmscon holds the DRM master of tty1; `directo` uses the same TTY.

Security: paths are resolved with `canonicalize` and must be under a canonical root (symlinks and `..` that escape are discarded). mpv is launched with an argument array, without a shell, with the paths after `--`.

Decisions and pending items: `docs/dev/galeria.md`.
