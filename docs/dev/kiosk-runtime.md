# kiosk-runtime: bucle, colectores y recarga de configuración

[English](kiosk-runtime.en.md) | **Español**

Nota de desarrollo dirigida a quien mantenga el modo kiosk. Describe lo ya implementado (puntos K1-K9, K12, K13 y D1 del trabajo de robustez, más la recarga de configuración): cómo el bucle principal queda libre de E/S bloqueante, cómo se supervisan los colectores y cómo se recarga la configuración. Al final lista los pendientes del proyecto. Los ejemplos usan una flota de hosts de ejemplo (`nodo1` es el kiosk principal con panel físico).

Área: `src/main.rs`, `src/events.rs`, `src/runtime.rs`, `src/app.rs` (solo la parte de
runtime), los colectores de sistema, discos, red, clima y calendario, `config.rs`,
`brightness_manager.rs`, `console_inhibit.rs`, `proc_util.rs`, y lo mínimo de
`config_view`, `footer` e `i18n`.

## Qué cambió

### Colectores fuera del bucle (K1, K2, K6, D1)
- `runtime::spawn_collectors` lanza una tarea tokio por colector: sistema, red, discos, clima,
  calendario, nodos remotos, addons (solo si `addons.enabled`) y feed (solo si está configurado).
  Cada tarea usa `runtime::periodic`:
  - timer con `MissedTickBehavior::Skip`;
  - el primer tick es inmediato, así que la carga inicial es asíncrona y el primer frame se
    dibuja con el estado vacío;
  - **guarda "resultado sin aplicar"**: el colector levanta su bandera al enviar y el bucle la
    baja al aplicar. Mientras siga levantada, el colector se salta sus ticks. Por eso nunca hay
    más de un resultado por colector en cola, y como la tarea mide en serie, tampoco se solapan
    dos mediciones.
- Los resultados llegan como `AppEvent::Data { generation, update: DataUpdate }`. El bucle
  (`runtime::run_loop`) solo los aplica con `App::apply_update`.
- El sistema (sysinfo + Docker) va entero en `spawn_blocking`, y el `SystemCollector` se crea
  dentro del hilo bloqueante. El calendario también va en `spawn_blocking`.
- `App::reevaluate_alerts` es la única evaluación de alertas (antes había 5 copias). Además
  agrega las alertas del propio kiosk: config inválida (crítica) y teclado caído (advertencia).
- El tick de 250 ms y el "despertar" del asistente (`request_redraw`) se coalescen con una
  bandera, así que tampoco se acumulan si el bucle se atrasa. El canal sigue sin límite, pero
  todos sus productores quedan acotados.
- **Cambio de comportamiento menor**: la red ahora usa su propio `network.update_interval_sec`
  (antes iba en el tick de sistema). Los dos valen 1 por defecto.
- El addon_collector no cambió por dentro: solo se movió a una tarea de fondo, con el último
  resultado propio como `existing_addons`. Lo mismo para nodos remotos y feed.

### Docker, brightnessctl y setterm (K3)
- Se quitó el respaldo `docker ps`: no tenía timeout y usaba el mismo socket (si el socket falla
  por permisos, el CLI también). El socket tiene un plazo total de 3 s y un tope de 4 MB.
  Antes, `read_to_end` con timeout por lectura no acotaba el total. Sin socket, solo se cuentan
  los `containerd-shim`, como antes.
- `proc_util::run_with_timeout` (spawn + `try_wait` + kill) para `setterm` (1 s).
  `brightnessctl` se lanza con `spawn_with_timeout` (2 s) en `spawn_blocking`, sin esperarlo
  desde la tecla.

### Discos (K4)
- En unix: `/proc/self/mounts` para saber si la ruta es un punto de montaje (no toca el FS montado,
  maneja `\040`), y luego `libc::statvfs` sobre la ruta. Antes se usaba `Disks::new_with_refreshed_list`
  por cada montaje en cada tick, que hacía statvfs de **todos** los montajes del sistema,
  incluidos los NFS colgados ajenos. Fuera de unix se mantiene sysinfo.
- Los montajes se consultan en paralelo (`join_all`), cada uno en su `spawn_blocking`.
- Circuit breaker: hay una bandera global por ruta, que sobrevive a las recargas. Si el hilo
  anterior de ese montaje sigue bloqueado, se informa `Colgado (sin respuesta)` y no se lanza
  otro hilo. La bandera la libera una guarda `Drop` dentro del hilo, también si hay pánico.
- `network_timeout_ms` se aplica solo a montajes de red. Los locales tienen un plazo de
  seguridad de 5 s, para que un disco muriendo no bloquee la tarea para siempre.

### Teclado (K5)
- `events::keyboard_reader` es genérico sobre el flujo, para poder testearlo. Ante un `Err` o
  un fin de flujo, manda `AppEvent::InputError`, espera (backoff de 100 ms × 2ⁿ, máximo 5 s) y
  crea un `EventStream` nuevo. Con el primer evento bueno manda `InputRecovered`.
- En la app, `InputError` muestra un toast de error y una alerta "Fallo del teclado" hasta que
  se recupera.
- **API para "ceder la pantalla"** (la usan los addons de vista, `kind: view`): `EventHandler::input()` devuelve un
  `InputHandle` con `pause()`, `resume()`, `is_paused()` y `wait_paused().await`.
  - `pause()` hace que el lector **suelte** su `EventStream` (crossterm deja de leer stdin) y
    espere.
  - `resume()` crea uno nuevo.
  - Secuencia esperada para un addon de vista: `pause()` → `wait_paused().await` → salir de la
    pantalla alternativa y del modo raw → ejecutar el programa → volver a la pantalla
    alternativa y al modo raw → `terminal.clear()` → `resume()`.
  - Mientras dure, conviene que los colectores sigan andando (no dibujan).

### Avisos sin eprintln (K7)
- `WeatherCollector::fetch_with_notice` devuelve el aviso en vez de imprimirlo.
- `App::log_notice` guarda los últimos 32 avisos en `App.notices` y, si existe `log_file`, los
  agrega a ese archivo en `spawn_blocking`. Los avisos repetidos seguidos se omiten.
- En runtime no queda ningún `eprintln!` en el modo kiosk. Los del agente (`agent.rs`) no son de
  esta área y van al journal.

### Configuración (K8)
- `AppConfig::load` devuelve un `ConfigLoadError` si el archivo existe pero no se puede leer o
  parsear. Si el archivo no existe, devuelve los valores por defecto, como siempre (primer
  arranque). `load_or_default` queda solo para tests y herramientas.
- `save` → `write_atomic`: escribe un temporal `.<nombre>.tmp-<pid>-<nanos>` en el mismo
  directorio (`create_new`, 0600), luego `fsync`, `rename` y `fsync` del directorio. Ante un
  error borra el temporal. Se guarda en `App.config_path`, que es la ruta de `--config`.
- **Decisión ante un YAML inválido al arrancar**:
  - **Kiosk**: arranca con valores por defecto, con una alerta crítica fija ("config.yaml
    inválido", visible en el dashboard y el salvapantallas), un toast de 30 s y el **guardado
    bloqueado**, que solo se levanta con un `R` exitoso. Motivo: con `Restart=always`, salir con
    error deja la pantalla en negro o en un bucle de reinicios, sin explicar nada a quien mira el
    kiosk. Bloquear el guardado evita el daño real del bug viejo: guardar defaults encima y
    perder nodos y tokens.
  - **Agente**: sale con código 2 y un mensaje claro en stderr. Los defaults del agente escuchan
    en `0.0.0.0` sin token, y arrancar así sin avisar sería un riesgo.
- Sigue pendiente que serde pierde los comentarios del YAML al guardar. Va documentado en el
  código.

### Recarga de configuración
- Guardar desde Config (`s`, o Enter en "Guardar y aplicar") hace esto:
  1. `save` atómico;
  2. `App::apply_config` (completo);
  3. el bucle ve `take_collectors_restart()`;
  4. `Supervisor::restart` aborta las tareas y lanza otras con la config nueva y `generation + 1`;
  5. los resultados viejos que quedaran en el canal se descartan por generación. Cada
     generación tiene sus propias banderas, así que una tarea vieja que todavía no se canceló no
     puede trabar a la nueva.
- `apply_config` reconstruye:
  - el timeout del salvapantallas;
  - el `BrightnessManager`, si cambió su sección;
  - el `AssistantClient`, y resetea el feed si cambió el nodo;
  - la lista de nodos remotos: conserva los datos de los que siguen y agrega los nuevos como
    offline;
  - el historial de CPU remota, recortado a los nodos que siguen;
  - addons, clima y discos, que se limpian si se deshabilitaron o cambiaron;
  - la pestaña activa, acotada a las que existen;
  - las alertas.

  Tema, idioma, iconos y el resto de `ui.*` se leen de `app.config` en cada frame.
- **Recarga completa**: con **`R`** en Config, `App::hard_reload` relee `config_path`. Si el
  archivo es válido, levanta el bloqueo, lo aplica todo y muestra "✓ Configuración recargada
  desde …". Si no, deja la config actual y muestra "✗ Error en config.yaml …" con la alerta
  fija.
- **Último recurso**: con **`Ctrl+R`** en Config, `run_loop` devuelve `LoopExit::Reexec` y
  `main` hace esto:
  1. restaura el brillo y la terminal;
  2. hace `exec` de `current_exe()` con los mismos argumentos. Si Linux informa
     `"/ruta (deleted)"` porque el binario se reemplazó en un deploy, se ejecuta el archivo
     nuevo de esa ruta. El inhibidor de consola no se restaura, porque el proceso nuevo lo
     reactiva.

  Fuera de unix muestra "solo disponible en Linux".
- Las teclas aparecen en la ayuda (`?`), en el pie del editor (chip `R RECARGAR`, el último, que
  se oculta primero en pantallas angostas) y en `--help`.

### K9
- Top 4 de procesos: `select_nth_unstable_by` sobre `(pid, cpu, &Process)`. Solo se copian los
  nombres de los 4 elegidos.
- `App::current_tab()` y `total_tabs()` ya no arman el `Vec<Tab>` (se consultan varias veces por
  frame y por tecla). `tabs()` sigue para la cabecera.
- **No se hizo** el cacheo de `I18n` y `Theme`:
  - `I18n::new` solo compara un string;
  - `Theme::resolve` copia unos 50 colores, y `ColorMode::detect` ya cachea el entorno;
  - además vive en `ui/mod.rs`, que queda fuera del área de este trabajo.

  Si `perf` en un kiosk real lo muestra caliente, se puede cachear en `App` con
  `RefCell<(clave, Theme)>`.

### K12 y K13
- Señales (unix): SIGTERM, SIGINT y SIGHUP → `AppEvent::Shutdown`, y se sale por el camino
  normal: `brightness_mgr.restore_on_exit()` (sale del atenuado), restaurar la terminal y
  `Drop` del inhibidor (`setterm` con plazo). En Windows solo se maneja Ctrl+C.
- `ui.allow_quit` (por defecto `true`): con `false`, `q`/`Esc` no salen del dashboard y el pie
  no ofrece `q`.

## Tests nuevos
- `runtime::tests`, con `tokio::time::pause`:
  - `slow_node_does_not_freeze_keys`: un nodo falso tarda 60 s; las teclas s, x, q se procesan
    con menos de 1 s de reloj virtual.
  - `collectors_skip_ticks_while_result_is_unapplied`
  - `config_reload_rebuilds_collectors_with_new_intervals`: `c` → `R` con el archivo nuevo en
    disco → generación 2 con intervalos 9 s y 3 s y el tema aplicado.
  - `stale_generation_results_are_dropped`
  - `intervals_follow_config_with_minimums`
- `events::tests`:
  - `keyboard_reader_recovers_after_an_error`
  - `pause_drops_the_stream_and_resume_recreates_it`
  - `ticks_are_coalesced_while_the_loop_is_busy`
  - `backoff_grows_and_is_capped`
- `app::runtime_tests`:
  - `invalid_config_on_disk_is_never_overwritten`: incluye la alerta, R con el archivo roto y
    luego corregido.
  - `save_writes_to_the_config_path_and_applies_everything`
  - `allow_quit_false_keeps_the_kiosk_running`
  - `current_tab_without_allocating_matches_tabs`
  - `input_error_shows_and_clears`
- `config::tests`: guardado atómico (sin temporales, 0600 en unix), archivo inexistente frente
  a YAML inválido (no se toca), y campos nuevos con default.
- `disk_collector::tests`: parseo de `/proc/mounts` con escapes, circuit breaker (no reconsulta
  un montaje colgado) y orden de salida.
- `system_collector::tests`: `pick_top`, y top ≤ 4 ordenado.
- `proc_util::tests`: programa inexistente, y `sleep 5` muerto al vencer el plazo (unix).

`Cargo.toml`: `tokio` con `test-util` **solo en `[dev-dependencies]`**, para el reloj pausado.
No cambia el binario ni `[profile]`.

## Cómo probar a mano
1. Un nodo inexistente en `remote_nodes.servers` (por ejemplo `10.255.255.1:9095`) y
   `timeout_ms: 5000`: las teclas responden al instante. Antes la pantalla se congelaba unos
   5 s cada 5 s.
2. NFS colgado: en un montaje de red, `iptables -A OUTPUT -d <nas> -j DROP` y luego `df`. La
   tarjeta muestra "Timeout" y después "Colgado (sin respuesta)", y la cantidad de hilos
   (`ls /proc/<pid>/task | wc -l`) no crece. **Pendiente de verificar en hardware real.**
3. Romper `config.yaml` (por ejemplo, dejar un corchete abierto) y arrancar el kiosk: aparece
   la alerta crítica, y guardar en Config muestra "✗ … no se guarda". Corregir el archivo y
   pulsar `R`: se aplica. `sentinux --agent` con el mismo archivo sale con código 2.
4. En Config, cambiar el tema o el idioma y pulsar `s`: se aplica al instante y se guarda en la
   ruta de `--config`. Editar `system.update_interval_sec` a mano y pulsar `R`.
5. `systemctl stop sentinux` estando en el salvapantallas: el brillo vuelve al valor activo y la
   consola recupera el blanking. **Pendiente de verificar en un kiosk real.**
6. `Ctrl+R` en Config: el proceso se reemplaza (el PID no cambia con exec) y redibuja.
   **Pendiente: solo se verificó la compilación en Linux, no la ejecución interactiva.**

## Verificación hecha
- `cargo test` y `cargo clippy --all-targets -- -D warnings` pasan sin avisos, tanto en Windows como en Linux.
- Pendiente: no se ejecutó la TUI de forma interactiva en kmscon.

## Pendiente / descubierto de paso
- **Comentarios de config.yaml**: guardar desde Config los pierde (serde). Si molesta, se puede
  usar un editor YAML que preserve los comentarios, o guardar solo los campos tocados.
- **setterm**: se ejecuta con stdout en `null` (antes también, con `.output()`). Las opciones
  `--blank` y `--powersave` de setterm escriben secuencias de escape en stdout, así que
  probablemente nunca tuvieron efecto: lo que funciona son los `print!("\x1b[9;0]…")`. Conviene
  verificarlo en un kiosk real y quitar setterm si sobra.
- **Hilo NFS bloqueado**: cuando vence el plazo, el hilo de `spawn_blocking` sigue vivo hasta que
  el kernel devuelve el control. El breaker garantiza que haya como mucho uno por montaje, pero
  no lo puede matar. Montar con `soft,timeo=` lo resolvería del lado del sistema.
- **Detección de punto de montaje**: si no hay `/proc`, se asume que la ruta es un montaje. Un
  bind mount se detecta como montaje (correcto).
- **La red ahora tiene su intervalo propio**: si alguien tenía `network.update_interval_sec`
  distinto de 1, ahora se respeta.
- **Pestaña Asistente**: sin datos del feed hasta la primera respuesta, porque el feed ya no se
  espera antes del primer frame. Es igual que cualquier otro colector, pero el salvapantallas no
  muestra la página del Asistente hasta que llega.
- **`App.notices`** no se muestra todavía en ninguna vista: queda pendiente (por
  ejemplo, una lista de "avisos" en la ayuda o en Config).
- **El estado "Recargado"** se muestra en Config con la lámpara "GUARDADO" (la vista decide por
  el prefijo ✓/✗). El rediseño de config_view puede distinguirlo.
- **Protección de la vista Config** (K13, segunda mitad): sigue editable sin PIN; queda como pendiente.
- **`request_redraw`** usa un `Mutex<Option<Sender>>` global: si en un mismo proceso se crean
  varios `EventHandler` (tests en paralelo), se queda con el último. No afecta al binario.
