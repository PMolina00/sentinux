# addons: sistema de addons v1

[English](addons.md) | **Español**

Nota de desarrollo dirigida a quien mantenga el sistema de addons del núcleo. Describe lo ya implementado en la versión 0.3.0 (primera parte) y una segunda iteración (contrato de configuración, usuario por addon, límites de recursos y addons nuevos), junto con las decisiones tomadas, los riesgos de despliegue y los pendientes del proyecto. `kind: action` es una propuesta de diseño no implementada. Los ejemplos usan una flota de hosts de ejemplo (`nodo1` a `nodo4`; `nodo1` es el kiosk principal, `nodo2` el segundo kiosk con la galería, `nodo3` y `nodo4` solo ejecutan el agente).

Área: `src/addons/` (nuevo), `src/collectors/addon_collector.rs`, `src/models/addon.rs`,
parte de addons de `alert_evaluator.rs`, `config.rs` (`AddonsConfig`, `CustomAddonConfig`),
`ui/components/addons_card.rs`, y lo mínimo en `app.rs`, `runtime.rs`, `events.rs`, `main.rs`,
`agent.rs`, `models/remote_node.rs`, `remote_node_collector.rs`, `footer.rs`, `help_overlay.rs`,
`ui/mod.rs` (1 línea), `remote_node_view.rs`. Ejemplos en `addons/` y `addons.d/`.
Guía para autores: `ADDONS_GUIDE.es.md` (contrato, manifiesto, seguridad, vistas, migración).

## Qué se hizo (por punto)

| # | Hecho | Dónde |
|---|---|---|
| 1 | Legado endurecido: +x (unix), extensiones excluidas, permisos/propietario (aviso visible), orden por id, duplicados rechazados | `addons/discover.rs::discover_legacy`, `check_trusted` |
| 2 | Ejecución acotada: `kill_on_drop`, `process_group(0)` + `kill(-pgid)` al vencer, stdin nulo, stdout/stderr acotados, `env_clear` + lista blanca, `SENTINUX_*`, `current_dir`, semáforo, límites, `run_as` | `addons/exec.rs` |
| 3 | Manifiesto + activación + `custom_addons` con array; vacío = igual que antes; manifiesto roto aislado | `addons/discover.rs`, `config.rs` |
| 4 | Contrato v1 (`id`/`api` opcionales, `alerts[]`+`alert`, `key`), saneado, ids estables, `stale_since`/`consecutive_failures`, tarjeta atenuada con edad y paginada | `models/addon.rs`, `alert_evaluator.rs`, `addons_card.rs` |
| 5 | Vistas: tecla dinámica con conflictos, pie y ayuda, cesión de terminal tras `TerminalHandoff`, `max_session_sec`, toast de error | `addons/view.rs`, `runtime.rs::run_loop_with`, `app.rs` |
| 6 | `kind: action` modelado y rechazado ("no soportado aún") | `discover.rs::common_checks` |
| 7 | Agente: addons `data` en fondo, `/api/status.addons` opcional (sin subir `protocol`); kiosk: vista del nodo + alertas | `agent.rs::spawn_agent_addons`, `remote_node.rs`, `remote_node_view.rs` |
| 8 | `addons/adguard`, `addons/demo-vista`, `ejemplo_ups.sh`/`bateria.sh` corregidos, +x en git | `addons/`, `addons.d/` |
| 9 | Docs: ADDONS_GUIDE (reescrita), ARCHITECTURE, CHANGELOG, este archivo, `config.yaml` de ejemplo | |
| 10 | Tests (ver abajo) | |

## Decisiones (y por qué)

- **Planificador en vez de `join_all` por tick.** La tarea de addons hace `tick()` cada 1 s
  (`ADDON_TICK`): redescubre cada `update_interval_sec`, recoge resultados y lanza los que
  tocan, cada uno en su tarea de un `JoinSet`. Así cada addon tiene su intervalo y un addon de
  30 s de timeout no retrasa a los demás. Solo emite cuando algo cambió (no reevalúa alertas
  cada segundo). La primera vuelta espera a la primera ronda completa, para no mostrar la
  tarjeta vacía un instante (como antes). Soltar el colector (recarga de config) aborta el
  `JoinSet` → `kill_on_drop` y el guardián de grupo matan a los hijos.
- **`DataUpdate::Addons` pasó a `Box<AddonsSnapshot>`** (datos + vistas + avisos nuevos).
  Cambio mínimo en `events.rs`/`app.rs`/`runtime.rs` (ver `kiosk-runtime.es.md`).
- **Grupo de procesos**: solo addons de datos. El guardián `GroupKill` se suelta *antes* que el
  `Child`: el líder sigue sin cosechar, así que el pgid no puede estar reutilizado. Tras una
  salida normal **no** se mata el grupo (evita matar un pgid reciclado); un nieto que quede con
  stdout abierto hace vencer el timeout y entonces sí muere todo el grupo.
- **Vistas** (actualizado en la segunda iteración, ver más abajo): ahora llevan grupo propio y pasan a
  ser el grupo en primer plano de la TTY; antes compartían grupo con el kiosk (un Ctrl+C en la
  vista mandaba SIGINT también al kiosk: `drop_terminal_sigint` sigue descartando ese evento).
- **HOME**: datos → `HOME=$SENTINUX_STATE_DIR` (no leer `~/.netrc` y demás dotfiles del
  usuario del kiosk, que suele ser root; no escribir cachés en /root). Vistas → HOME real
  (un explorador de archivos lo necesita), salvo con `run_as`.
- **`env` acepta lista (heredar) o mapa (valor fijo)**: la forma original solo admitía la lista, pero sin el
  mapa la activación del host no podría fijar `ADGUARD_ENV` sin tocar el unit de systemd.
- **Precedencia**: manifiesto > custom > legado. Entre fuentes distintas el perdedor solo deja
  un aviso en el registro (migrar `adguard.sh` → `addons/adguard` no deja una fila roja); dentro de `addons.d/` el duplicado sí se rechaza visible (decisión D7).
- **Sin +x = aviso solo en el registro** (no fila en la tarjeta): quitar el bit es la forma
  clásica de desactivar un script (como `run-parts`). Permisos inseguros, manifiesto roto, api
  no soportada, tecla en conflicto, `action`: **fila visible** `FALLO rechazado: …`.
- **Dato obsoleto conserva sus alertas**: que el addon se rompa no debe borrar en silencio una
  alerta vigente. La tarjeta lo muestra atenuado con "hace N s".
- **El agente nunca ejecuta `addons.d/` ni vistas**: en un nodo con agente (nodo3, nodo4) podría existir
  `/opt/sentinux/addons.d` con scripts que hoy no corren; activarlos solos sería un cambio
  silencioso y como root. Solo activaciones explícitas o `custom_addons`.
- **Teclas reservadas** en `addons::RESERVED_CHARS`. El test
  `runtime::tests::reserved_keys_cover_every_core_key` pulsa cada carácter ASCII no reservado
  en cada pestaña y exige que no cambie nada: si app.rs gana una tecla, el test obliga a
  reservarla.
- **Límites del núcleo**: intervalo 2 s–24 h, timeout 100 ms–30 s (defecto 2 s, el de
  siempre), salida 1 KiB–1 MiB (defecto 16 KiB), stderr 4 KiB, concurrencia 1–16 (defecto 2),
  sesión de vista ≤ 24 h. Se acotan sin aviso.
- **Sin dependencias nuevas.** `serde_yaml`, `libc` (unix) y `tokio` ya estaban.

## `kind: action` (diseño propuesto, no implementado)

Igual que una vista pero sin ceder la pantalla: tecla → cuadro de confirmación en la TUI
("¿Reiniciar AdGuard? Enter/Esc") → ejecución acotada como un addon de datos (timeout,
entorno limpio, sin TTY) → toast con el resultado (primera línea de stdout o el error).
Manifiesto: `kind: action`, `key`, `confirm: "texto"`, `timeout_ms`. Remotas: requerirían un
`POST /api/addon-action` con `write_token`, rate-limit y lista cerrada de ids en el agente;
no se hizo nada de eso. Hoy se rechaza con "kind: action no soportado aún".

## Cómo probar

- `cargo test --release` y `cargo clippy --release --all-targets -- -D warnings` (Windows y Linux; algunos tests de Linux se ignoran o se compilan solo en unix).
- Tests clave:
  - sin addons = idéntico: `addons::ui_tests::without_addons_the_dashboard_is_identical`
    (comparación de buffers con addons encendidos sin nada vs apagados, 3 tamaños). Además se
    comparó a mano el render con y sin el sistema de addons (dashboard en 3 tamaños + ayuda,
    dígitos enmascarados): idénticos.
  - carpeta inexistente: `discover::tests::nothing_configured_is_empty`,
    `addon_collector::tests::no_addons_gives_one_empty_snapshot_then_nothing`.
  - manifiesto roto aislado, api no soportada, action, id distinto, activación sin catálogo:
    `broken_manifest_is_isolated`.
  - colisión de ids / precedencia: `legacy_filters_extensions_and_duplicates`,
    `precedence_manifest_over_custom_over_legacy`.
  - permisos y +x (unix): `unix_permissions_and_exec_bit`.
  - timeout mata el grupo (Linux): `exec::tests::timeout_kills_the_whole_process_group`
    (un `sleep 60 &` nieto muere).
  - tope de salida: `output_cap_is_enforced` (corta sin esperar al timeout).
  - saneado: `models::addon::tests::sanitize_strips_escapes_and_caps_lengths`,
    `runs_with_null_stdin_and_parses`, `exit_code_and_stderr_are_reported`.
  - `alerts[]` y `alert`, ids estables: `models::addon::tests::*`.
  - cesión de terminal con comando falso: `runtime::tests::view_key_hands_over_the_terminal_and_redraws`,
    `failing_or_missing_view_shows_a_toast_and_returns`,
    `without_a_real_terminal_the_view_is_refused_with_a_toast`.
  - conflicto de teclas: `discover::tests::view_key_conflicts_are_rejected`,
    `reserved_keys_cover_every_core_key`.
  - `/api/status` con `addons` y JSON viejo sin el campo:
    `addons::ui_tests::status_payload_with_and_without_addons`; vista del nodo y alertas
    remotas: `remote_node_view_shows_the_node_addons`.
  - los ejemplos del repo validan: `repo_example_addons_are_valid`.
- Prueba de humo ya hecha en la máquina de build: `sentinux --agent` en 127.0.0.1 con `addons/adguard` activado
  (sin `adguard.env`) → `/api/status` trae `addons[0]` con "Falta adguard.env". OK.
- A mano en un kiosk (**pendiente de verificar**: no se ejecutó la TUI en una TTY real):
  1. `touch /etc/sentinux/addons.enabled.d/demo-vista.yaml` → a los ≤10 s aparece `V DEMO VISTA`
     en el pie; `v` → pantalla de la demo; una tecla → vuelve el dashboard redibujado.
  2. `chmod 777 /opt/sentinux/addons.d/x.sh` → fila `FALLO rechazado: … escribible`.
  3. Un addon `sleep 60 & sleep 60` con `timeout_ms: 500` → `pgrep sleep` vacío tras 1 s.

## Riesgos / despliegue

- **Cambio incompatible** (CHANGELOG): en un host con scripts legados (como `nodo1`), los scripts de `/opt/sentinux/addons.d/` sin
  `+x`, con extensión excluida o con permisos abiertos dejan de ejecutarse. Revisar antes:
  `ls -l /opt/sentinux/addons.d/` (dueño root, sin `w` de grupo/otros, `x` en los que valen).
  El entorno ya no se hereda: si `respaldo-nube.sh` usa variables del unit (p. ej. rclone),
  hay que migrarlo a manifiesto con `env:`.
- `adguard.sh` legado leía `/opt/sentinux/adguard.env`; el addon nuevo lee por defecto
  `/etc/sentinux/adguard.env` (o `ADGUARD_ENV`). Al activar `addons/adguard`: mover el
  archivo o poner `env: {ADGUARD_ENV: /opt/sentinux/adguard.env}` en la activación.
- `/run/sentinux/addons` solo se puede crear como root. Con el kiosk como root funciona; si
  no, se usa `$TMPDIR/sentinux-addons-<uid>/<id>`. Mejor: `RuntimeDirectory=sentinux` en los
  units (ver `despliegue.es.md`). El unit del agente con `ProtectSystem=strict`/`PrivateTmp` puede
  forzar el respaldo en /tmp privado: **pendiente de verificar**.
- `run_as` desde el agente: si el unit tiene `CapabilityBoundingSet=` vacío (propuesta A7 de `agente-protocolo.es.md`), el
  proceso no podrá hacer setuid y todo addon fallará con aviso "sin permiso". Habría que
  añadir `CAP_SETUID CAP_SETGID` o no usar `run_as` ahí.

## Pendientes y hallazgos de paso

- **i18n**: textos nuevos en español fijo (motivos de rechazo, toasts). "hace N s" sí respeta
  el idioma. `i18n.no_addons()` ("No hay addons activos en addons.d/") y la etiqueta de Config
  "Ejecutar scripts addons (addons.d/)" quedaron viejos (pendiente).
- **Avisos no visibles en pantalla**: los avisos (sin +x, tapados por precedencia, `run_as`
  sin usuario) van a `App.notices` y a `log_file`; `App.notices` todavía no se muestra en
  ninguna vista (pendiente, ya anotado en kiosk-runtime.es.md).
- `remote_nodes_card` y `nodes_view` no muestran los addons remotos (solo la vista del nodo).
  Un nodo caído conserva sus addons (obsoletos) pero no genera alertas de addons.
- ~~El kiosk no comprueba `requires.bins`~~: resuelto en la segunda iteración (rechazo al descubrir).
- Vistas bajo **kmscon** y `mpv --vo=drm` en otra VT: sin prototipar (pendiente). Ctrl+Z dentro
  de una vista detendría también al kiosk (terminal en modo cocido).
- Sin `systemd-run`/cgroups por addon (pendiente): la CPU no se limita; la memoria y los procesos
  sí, con `setrlimit` (segunda iteración).
- No hay recarga por inotify: se redescubre por intervalo (≤ `update_interval_sec`).
- El aviso de desajuste de versión del agente seguirá saltando en despliegues escalonados
  (no relacionado, ya anotado en agente-protocolo.es.md).
- Hallazgo: el `ejemplo_ups.sh` y `ejemplo_backup.py` del repo nunca funcionaron con el código
  viejo (exigía `id`); y los `alerts[]` de `bateria.sh` se perdían. Con v1 funcionan.
- Hallazgo: los scripts de `addons.d/` estaban en git con modo 100644; con el bit obligatorio
  habrían dejado de correr en un checkout nuevo. Ahora son 100755.
- Hallazgo: `.gitattributes` no forzaba LF en scripts sin extensión (`addons/*/run`); un
  checkout en Windows los dejaría con CRLF. Añadido `addons/** addons.d/** eol=lf`.
- `respaldo-nube` (solo en nodo1): cómo convertirlo está en ADDONS_GUIDE.es.md §9.

---

# Segunda iteración: contrato de configuración, usuario por addon, límites y addons nuevos

Área: `src/addons/` (`exec.rs`, `discover.rs`, `view.rs`, `mod.rs`, `script_tests.rs`),
`addons/` (adguard, respaldo-nube, restic, smart), galería (`docs/dev/galeria.es.md`), `ADDONS_GUIDE.es.md`.
Fuera del área, una línea en `runtime.rs` (test `view_spec`: `run: Default::default()` por el campo nuevo).

| Hallazgo | Qué se hizo | Dónde |
|---|---|---|
| A1 | `SENTINUX_CONFIG_DIR` = carpeta padre de `enabled_dir` (`/etc/sentinux`) en el entorno de todo addon; contrato documentado (`<id>.yaml`/`<id>.env` para config, `SENTINUX_STATE_DIR` para estado volátil) | `exec.rs::config_dir_of`, `ExecEnv::environment`, ADDONS_GUIDE §3 |
| A3 | `requires.bins` se comprueba en `PATH` al descubrir; si falta, rechazo `falta en PATH: x (instalar: apt install y)` → fila `rechazado` + aviso. `discover_with(cfg, mode, &has_bin)` inyecta la comprobación (tests) | `discover.rs::missing_bins_reason`, `bin_in_path` |
| A5 | `run_as` también en la activación (`pick_run_as`: el del addon prevalece sobre el global); los grupos suplementarios se **conservan**: se calculan en el padre con `getgrouplist` y el hijo hace `setgroups`+`setgid`+`setuid` en `pre_exec` (solo si es root); ya no se usa `cmd.uid()` de std, que borraba los grupos | `exec.rs::ChildSetup`, `lookup_user`, `user_groups` |
| A6 | Vistas con grupo propio + primer plano de la TTY (`take_foreground`/`reclaim_foreground`); al vencer `max_session_sec`: SIGTERM al grupo, 2 s, SIGKILL al grupo. Límites de datos: `RLIMIT_AS` (`max_memory_mb`, 1024 MiB por defecto en manifiestos, 0 = sin tope) y `RLIMIT_NPROC` (`max_procs`, sin tope por defecto), en manifiesto o activación | `view.rs::launch_view`, `exec.rs`, `mod.rs::RunOpts` |
| Migración | `addons/respaldo-nube` v1 (a partir de un script legado); `adguard` lee `$SENTINUX_CONFIG_DIR/adguard.env` con fallback a `/opt/sentinux/adguard.env`; tabla de diferencias en ADDONS_GUIDE §9 | `addons/` |
| Nuevos | `addons/restic` y `addons/smart` (python3 estándar), con fixtures y tests | `addons/*/fixtures`, `script_tests.rs` |
| Rechazos | `AddonsSnapshot::rejections() -> Vec<(&str id, &str motivo)>` | `mod.rs` |

## Mostrar los rechazos en la UI

Los rechazos ya llegan a la UI por dos caminos que no cambian: (1) filas `AddonData { rejected: true,
error_message: Some(motivo) }` en `AddonsSnapshot.data` (la tarjeta ya las pinta como `FALLO …`) y (2)
una línea `addon '<id>' rechazado: <motivo>` en `AddonsSnapshot.notices` (→ `App.notices`). Para una
vista de avisos (pendiente) usar **`AddonsSnapshot::rejections()`**, que devuelve `(id, motivo)` ya en texto claro
(ejemplos de motivo: `falta en PATH: smartctl (instalar: apt install smartmontools)`,
`activado pero no está en el catálogo (...)`, `archivo inseguro: ... escribible por grupo u otros`,
`la tecla 'g' ya la usa el addon x`). Los motivos están saneados al mostrarse (`AddonData::sanitize`,
tope 160 caracteres).

## Decisiones

- **El grupo de la vista y la TTY.** Para matar el grupo entero la vista necesita pgid propio, pero un grupo
  en segundo plano recibe SIGTTIN/SIGTTOU al usar la TTY. Solución tipo shell: el hijo hace `tcsetpgrp(0, getpid())`
  en `pre_exec` (SIGTTOU ignorado un instante, async-signal-safe) y el kiosk llama a `reclaim_foreground()`
  nada más volver de `wait()`, **antes** de tocar el teclado o `enable_raw_mode`. Si stdin no es una TTY (tests)
  no hace nada. **Pendiente de verificar en una TTY real y bajo kmscon** (hay que probarlo en un kiosk real como `nodo2`: lanzar `demo-vista`,
  salir, y comprobar que el teclado responde; y con `max_session_sec` corto).
- **`openvt -w`**: el hijo de `openvt` hace `setsid`, así que **no** pertenece al grupo de la vista y sobrevive al
  kill de grupo. Con la estrategia `vt` de la galería hay que cerrar mpv por otro medio (ver galeria.es.md).
- **`setgroups` desde el padre.** `initgroups` dentro de `pre_exec` no es async-signal-safe (NSS puede asignar
  memoria tras un `fork` multihilo); por eso los gids se calculan antes del `fork`.
- **Límites solo a manifiestos.** `custom_addons` y legado conservan el comportamiento anterior (sin tope) para no
  romper scripts existentes con un `RLIMIT_AS` inesperado.
- **`RLIMIT_AS` y no `RLIMIT_DATA`**: `RLIMIT_DATA` no cubre `mmap` en kernels < 4.7 y es poco predecible; `AS`
  sí corta a runtimes que reservan mucho (Go, JVM): subir `max_memory_mb` o poner 0 en esos addons.
- **Los scripts de datos del repo no usan dependencias externas.** Parsean con `json` de la biblioteca estándar y
  degradan a un JSON válido (`warning`) si falta la herramienta; nunca salen con código ≠ 0 salvo un fallo del propio
  intérprete.

## Cómo probar

- Linux (los tests de grupos/límites son `cfg(target_os = "linux")` y los de scripts `cfg(unix)`):
  `cargo test --locked addons` — incluye `exec::tests::{resource_limits_are_applied_to_data_addons,
  view_timeout_kills_the_whole_process_group, per_addon_run_as_overrides_global, lookup_user_keeps_supplementary_groups}`,
  `discover::tests::{missing_required_bins_reject_with_clear_reason, activation_sets_run_as_and_limits,
  legacy_id_comes_from_file_stem_and_v1_replaces_it}` y `script_tests::*` (restic, smart, respaldo-nube, adguard
  con fixtures; se omiten si no hay `python3`).
- A mano, un addon con fixture: `cd addons/smart && SMART_FIXTURE=fixtures/ok SMART_MOUNTS=/ SENTINUX_STATE_DIR=/tmp ./run`
  y `cd addons/restic && RESTIC_FIXTURE=fixtures/nodo3.show RESTIC_NUBE_JSON=fixtures/respaldo-nube.json RESTIC_NOW=1794338100 ./run`.
- `setuid`/`setgroups` reales requieren root: no hay test automático (solo la resolución). Prueba manual:
  `addons.run_as: <usuario>` con el kiosk como root y una vista que ejecute `id`.

## Pendientes de la segunda iteración

- Pendiente: verificar bajo kmscon el traspaso de TTY (arriba) y el kill de grupo con la galería.
- El hardening del unit del agente (`CapabilityBoundingSet`, `PrivateDevices`, `ProtectSystem=strict`) puede impedir
  `setuid/setgroups` (run_as) y el acceso de `smartctl` a `/dev/sd*` (necesita `CAP_SYS_RAWIO`/`CAP_SYS_ADMIN` y dispositivos
  visibles): comprobar en el host de almacenamiento (`nodo3`) al desplegar `smart`.
- `smart`: el estado de "reasignados crecen" vive en `/run` y se pierde al reiniciar (la primera pasada tras un
  arranque solo fija la base).
- La UI aún no enseña `App.notices`/`rejections()` (pendiente).
