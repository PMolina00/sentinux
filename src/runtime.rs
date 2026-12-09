//! Bucle principal del kiosk y supervisor de colectores.
//!
//! Ningún colector corre dentro del bucle: cada uno es una tarea tokio con su
//! propio timer (`MissedTickBehavior::Skip`) que manda el resultado por el bus
//! de eventos (`AppEvent::Data`). El bucle solo aplica resultados y dibuja, así
//! que un nodo caído, un NFS colgado o un addon lento nunca congelan las teclas.
//!
//! Guarda "ya en curso": cada colector tiene una bandera "resultado sin aplicar".
//! El colector la levanta al enviar y el bucle la baja al aplicar; mientras esté
//! levantada el colector se salta sus ticks. Así nunca hay más de un resultado
//! por colector en cola, aunque el bucle se atrase.
//!
//! Recarga de configuración: `Supervisor::restart` aborta el juego de colectores
//! y lanza otro con la configuración nueva y una `generation` nueva; los
//! resultados que todavía vinieran del juego anterior se descartan.

use crate::app::App;
use crate::collectors::{
    AddonCollector, CalendarCollector, DiskCollector, FeedCollector, NetCollector,
    RemoteNodeCollector, SystemCollector, WeatherCollector,
};
use crate::config::AppConfig;
use crate::events::{AppEvent, CollectorKind, DataUpdate, EventHandler};
use crate::models::{AddonData, AssistantState, RemoteNodeMetrics};
use ratatui::backend::Backend;
use ratatui::Terminal;
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::Mutex as AsyncMutex;
use tokio::task::JoinHandle;
use tokio::time::{interval, MissedTickBehavior};

/// Lo que necesita una tarea colectora para entregar resultados.
#[derive(Clone)]
pub struct CollectorCtx {
    tx: UnboundedSender<AppEvent>,
    pub generation: u64,
    /// Una bandera "resultado sin aplicar" por colector (propia de esta generación:
    /// una tarea vieja que todavía no se canceló no puede bloquear a la nueva)
    pending: Arc<[AtomicBool; CollectorKind::COUNT]>,
}

impl CollectorCtx {
    pub fn new(tx: UnboundedSender<AppEvent>, generation: u64) -> Self {
        Self {
            tx,
            generation,
            pending: Arc::new(std::array::from_fn(|_| AtomicBool::new(false))),
        }
    }

    /// El último resultado de `kind` todavía no se aplicó.
    pub fn busy(&self, kind: CollectorKind) -> bool {
        self.pending[kind.index()].load(Ordering::Acquire)
    }

    /// Entrega un resultado. Devuelve false si el bucle ya terminó.
    pub fn emit(&self, update: DataUpdate) -> bool {
        self.pending[update.kind().index()].store(true, Ordering::Release);
        self.tx
            .send(AppEvent::Data {
                generation: self.generation,
                update,
            })
            .is_ok()
    }

    /// El bucle aplicó el resultado de `kind`: el colector puede volver a medir.
    pub fn applied(&self, kind: CollectorKind) {
        self.pending[kind.index()].store(false, Ordering::Release);
    }
}

/// Estado previo que algunos colectores usan para conservar lo último válido.
#[derive(Clone, Default)]
pub struct Seed {
    pub remote_nodes: Vec<RemoteNodeMetrics>,
    pub assistant: AssistantState,
    pub addons: Vec<AddonData>,
}

impl Seed {
    pub fn from_app(app: &App) -> Self {
        Self {
            remote_nodes: app.remote_nodes.clone(),
            assistant: app.assistant.clone(),
            addons: app.addons_data.clone(),
        }
    }
}

/// Lanza las tareas colectoras para una configuración. En producción es
/// [`spawn_collectors`]; los tests inyectan colectores falsos.
pub type Spawner = dyn Fn(&AppConfig, &CollectorCtx, Seed) -> Vec<JoinHandle<()>>;

/// Intervalos efectivos (con los mínimos de siempre).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Intervals {
    pub system: Duration,
    pub network: Duration,
    pub disks: Duration,
    pub weather: Duration,
    pub calendar: Duration,
    pub remote_nodes: Duration,
    pub addons: Duration,
    pub assistant: Duration,
}

impl Intervals {
    pub fn from_config(c: &AppConfig) -> Self {
        let s = |v: u64, min: u64| Duration::from_secs(v.max(min));
        // Perfil de bajo consumo: suelos de 2 s para sistema y red
        let lp = |min: u64| if c.ui.low_power { min.max(2) } else { min };
        Self {
            system: s(c.system.update_interval_sec, lp(1)),
            // Antes la red se medía en el tick de sistema; ahora respeta su propio
            // `network.update_interval_sec` (por defecto también 1 s)
            network: s(c.network.update_interval_sec, lp(1)),
            disks: s(c.storage.update_interval_sec, 5),
            weather: s(c.weather.update_interval_sec, 60),
            calendar: s(c.calendar.update_interval_sec, 30),
            remote_nodes: s(c.remote_nodes.update_interval_sec, 1),
            addons: s(c.addons.update_interval_sec, 2),
            assistant: s(c.assistant.update_interval_sec, 10),
        }
    }
}

/// Configuración de sistema efectiva: aplica el perfil `ui.low_power`
/// (sistema >= 2 s, procesos >= 5 s) sin tocar la configuración del usuario.
pub fn effective_system_config(c: &AppConfig) -> crate::config::SystemConfig {
    let mut s = c.system.clone();
    if c.ui.low_power {
        s.update_interval_sec = s.update_interval_sec.max(2);
        s.processes_interval_sec = s.processes_interval_sec.max(5);
    }
    s
}

/// Bucle de un colector: tick (el primero es inmediato: carga inicial async),
/// se salta el tick si el resultado anterior sigue sin aplicar, mide y envía.
pub async fn periodic<F, Fut>(ctx: CollectorCtx, kind: CollectorKind, period: Duration, mut f: F)
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Option<DataUpdate>>,
{
    let mut iv = interval(period);
    iv.set_missed_tick_behavior(MissedTickBehavior::Skip);
    loop {
        iv.tick().await;
        if ctx.busy(kind) {
            continue;
        }
        if let Some(update) = f().await {
            if !ctx.emit(update) {
                break;
            }
        }
    }
}

/// Colectores reales.
pub fn spawn_collectors(cfg: &AppConfig, ctx: &CollectorCtx, seed: Seed) -> Vec<JoinHandle<()>> {
    let iv = Intervals::from_config(cfg);
    let mut handles = Vec::new();

    // Sistema (sysinfo + Docker): síncrono, va entero a spawn_blocking. `periodic`
    // espera el JoinHandle, así que mientras una medición siga en el hilo
    // bloqueante no se lanza otra de esta generación (el `busy` cubre el
    // resultado sin aplicar). Limitación conocida: tras `restart` la tarea vieja
    // se aborta pero un hilo bloqueante ya en marcha no se puede cancelar y
    // convive hasta terminar (acotado: Docker tiene plazo de 3 s); el colector
    // nuevo tiene su propio estado. El
    // colector se crea dentro del hilo bloqueante (la primera lectura de
    // procesos es lenta en CPUs modestas).
    {
        let sys_cfg = effective_system_config(cfg);
        let docker_cfg = cfg.docker.clone();
        let state: Arc<std::sync::Mutex<Option<SystemCollector>>> = Default::default();
        handles.push(tokio::spawn(periodic(
            ctx.clone(),
            CollectorKind::System,
            iv.system,
            move || {
                let state = state.clone();
                let (sys_cfg, docker_cfg) = (sys_cfg.clone(), docker_cfg.clone());
                async move {
                    tokio::task::spawn_blocking(move || {
                        let mut guard = state
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        let collector =
                            guard.get_or_insert_with(|| SystemCollector::new(sys_cfg, docker_cfg));
                        DataUpdate::System(Box::new(collector.collect()))
                    })
                    .await
                    .ok()
                }
            },
        )));
    }

    // Red (tráfico + latencia TCP con timeout propio)
    {
        let state = Arc::new(AsyncMutex::new(NetCollector::new(cfg.network.clone())));
        handles.push(tokio::spawn(periodic(
            ctx.clone(),
            CollectorKind::Network,
            iv.network,
            move || {
                let state = state.clone();
                async move {
                    let mut c = state.lock().await;
                    Some(DataUpdate::Network(Box::new(c.collect().await)))
                }
            },
        )));
    }

    // Discos (cada montaje en su spawn_blocking, con circuit breaker)
    {
        let disks = Arc::new(DiskCollector::new(cfg.storage.clone()));
        handles.push(tokio::spawn(periodic(
            ctx.clone(),
            CollectorKind::Disks,
            iv.disks,
            move || {
                let disks = disks.clone();
                async move { Some(DataUpdate::Disks(disks.collect().await)) }
            },
        )));
    }

    // Clima
    {
        let weather = Arc::new(WeatherCollector::new(
            cfg.weather.clone(),
            cfg.use_nerd_fonts,
        ));
        handles.push(tokio::spawn(periodic(
            ctx.clone(),
            CollectorKind::Weather,
            iv.weather,
            move || {
                let weather = weather.clone();
                async move {
                    let (data, notice) = weather.fetch_with_notice().await;
                    Some(DataUpdate::Weather(Box::new(data), notice))
                }
            },
        )));
    }

    // Calendario (archivo local; igual se lee fuera del hilo del runtime)
    {
        let calendar = Arc::new(CalendarCollector::new(cfg.calendar.clone()));
        handles.push(tokio::spawn(periodic(
            ctx.clone(),
            CollectorKind::Calendar,
            iv.calendar,
            move || {
                let calendar = calendar.clone();
                async move {
                    tokio::task::spawn_blocking(move || {
                        DataUpdate::Calendar(Box::new(calendar.collect()))
                    })
                    .await
                    .ok()
                }
            },
        )));
    }

    // Nodos remotos: conserva su último resultado para la próxima consulta
    {
        let remote = Arc::new(RemoteNodeCollector::new(cfg.remote_nodes.clone()));
        let last = Arc::new(AsyncMutex::new(seed.remote_nodes));
        handles.push(tokio::spawn(periodic(
            ctx.clone(),
            CollectorKind::RemoteNodes,
            iv.remote_nodes,
            move || {
                let (remote, last) = (remote.clone(), last.clone());
                async move {
                    let mut prev = last.lock().await;
                    let out = remote.collect(&prev).await;
                    *prev = out.clone();
                    Some(DataUpdate::RemoteNodes(out))
                }
            },
        )));
    }

    // Addons: planificador propio (intervalo y timeout por addon, redescubre
    // cada `addons.update_interval_sec`); se consulta cada segundo y solo
    // emite cuando algo cambió
    if cfg.addons.enabled {
        let addons = Arc::new(AddonCollector::new(cfg.addons.clone()).with_seed(&seed.addons));
        handles.push(tokio::spawn(periodic(
            ctx.clone(),
            CollectorKind::Addons,
            crate::collectors::addon_collector::ADDON_TICK,
            move || {
                let addons = addons.clone();
                async move { addons.tick().await.map(|s| DataUpdate::Addons(Box::new(s))) }
            },
        )));
    }

    // Feed del asistente (el cliente HTTP es del FeedCollector)
    let feed = FeedCollector::new(&cfg.assistant, &cfg.remote_nodes);
    if feed.is_configured() {
        let feed = Arc::new(feed);
        let last = Arc::new(AsyncMutex::new(seed.assistant));
        handles.push(tokio::spawn(periodic(
            ctx.clone(),
            CollectorKind::Assistant,
            iv.assistant,
            move || {
                let (feed, last) = (feed.clone(), last.clone());
                async move {
                    let mut prev = last.lock().await;
                    let out = feed.collect(&prev).await;
                    *prev = out.clone();
                    Some(DataUpdate::Assistant(Box::new(out)))
                }
            },
        )));
    }

    handles
}

/// Dueño del juego de colectores vigente.
pub struct Supervisor {
    ctx: CollectorCtx,
    handles: Vec<JoinHandle<()>>,
}

impl Supervisor {
    pub fn start(tx: UnboundedSender<AppEvent>, app: &App, spawner: &Spawner) -> Self {
        let ctx = CollectorCtx::new(tx, 1);
        let handles = spawner(&app.config, &ctx, Seed::from_app(app));
        Self { ctx, handles }
    }

    pub fn generation(&self) -> u64 {
        self.ctx.generation
    }

    /// Aborta los colectores actuales y lanza otros con la configuración de `app`.
    pub fn restart(&mut self, app: &App, spawner: &Spawner) {
        self.abort_all();
        self.ctx = CollectorCtx::new(self.ctx.tx.clone(), self.ctx.generation + 1);
        self.handles = spawner(&app.config, &self.ctx, Seed::from_app(app));
    }

    /// true si el resultado es de la generación vigente (y lo marca aplicado).
    fn accept(&self, generation: u64, kind: CollectorKind) -> bool {
        if generation != self.ctx.generation {
            return false;
        }
        self.ctx.applied(kind);
        true
    }

    fn abort_all(&mut self) {
        for h in self.handles.drain(..) {
            h.abort();
        }
    }
}

impl Drop for Supervisor {
    fn drop(&mut self) {
        self.abort_all();
    }
}

/// Cómo terminó el bucle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoopExit {
    /// Salida normal (q/Esc, señal o fin del bus)
    Quit,
    /// Reinicio del proceso pedido desde Config (Ctrl+R): quien llama restaura
    /// la terminal y hace exec del propio binario
    Reexec,
}

/// Bucle principal: dibuja, espera un evento, lo aplica. Nunca espera a un colector.
///
/// `on_tick` corre en cada tick (el kiosk real manda el pulso del inhibidor de consola).
pub async fn run_loop<B: Backend>(
    terminal: &mut Terminal<B>,
    app: &mut App,
    events: &mut EventHandler,
    spawner: &Spawner,
    on_tick: impl FnMut(),
) -> anyhow::Result<LoopExit> {
    run_loop_with(
        terminal,
        app,
        events,
        spawner,
        &mut crate::addons::view::NoHandoff,
        on_tick,
    )
    .await
}

/// Como [`run_loop`], con la forma de ceder la terminal a los addons de vista.
pub async fn run_loop_with<B: Backend>(
    terminal: &mut Terminal<B>,
    app: &mut App,
    events: &mut EventHandler,
    spawner: &Spawner,
    handoff: &mut dyn crate::addons::view::TerminalHandoff<B>,
    mut on_tick: impl FnMut(),
) -> anyhow::Result<LoopExit> {
    let mut supervisor = Supervisor::start(events.sender(), app, spawner);
    let tick_period = events.tick_period();
    let mut lag = crate::events::LagTracker::new();
    let mut sampler = crate::self_metrics::SelfSampler::new(Duration::from_secs(5));
    // El tick de 250 ms solo redibuja si cambió el segundo mostrado (reloj); los
    // demás eventos traen datos nuevos y siempre redibujan.
    let mut needs_draw = true;
    let mut last_draw_second = 0;
    while app.running {
        if needs_draw {
            terminal.draw(|f| crate::ui::render(f, app))?;
            last_draw_second = chrono::Local::now().timestamp();
        }
        needs_draw = true;

        let Some(event) = events.next().await else {
            break;
        };
        match event {
            AppEvent::Key(key) => app.handle_key_event(key),
            AppEvent::Paste(text) => app.handle_paste(&text),
            AppEvent::Tick => {
                app.check_idle_timeout();
                on_tick();
                let now = std::time::Instant::now();
                lag.observe(now, tick_period);
                if let Some(m) = sampler.sample(now, lag.max_lag()) {
                    crate::self_metrics::publish(m);
                }
                needs_draw = chrono::Local::now().timestamp() != last_draw_second;
            }
            AppEvent::Resize(_, _) => {
                let _ = terminal.clear();
            }
            AppEvent::Data { generation, update } => {
                if supervisor.accept(generation, update.kind()) {
                    app.apply_update(update);
                } else {
                    needs_draw = false;
                }
            }
            AppEvent::InputError(msg) => app.report_input_error(msg),
            AppEvent::InputRecovered => app.clear_input_error(),
            AppEvent::Shutdown(signal) => {
                app.log_notice(format!("{signal} recibido: saliendo"));
                app.running = false;
            }
        }

        if let Some(spec) = app.take_view_request() {
            // U11: cuadro "Abriendo <nombre>…" antes de ceder la terminal (mpv puede tardar).
            terminal.draw(|f| crate::ui::render(f, app))?;
            // Los colectores siguen en sus tareas; el bucle espera a la vista
            let env = crate::addons::exec::ExecEnv::new(&app.config.addons);
            let result =
                crate::addons::view::hand_over(terminal, handoff, events.input(), &env, &spec)
                    .await;
            drop_terminal_sigint(events);
            app.finish_view(&spec, result);
            needs_draw = true;
        }
        if app.take_collectors_restart() {
            supervisor.restart(app, spawner);
        }
        if app.take_reexec_request() {
            return Ok(LoopExit::Reexec);
        }
    }
    Ok(LoopExit::Quit)
}

/// Durante una vista la terminal está en modo cocido: un Ctrl+C dentro del
/// programa también llega al kiosk (mismo grupo de primer plano) como SIGINT.
/// Ese SIGINT era para la vista, no para salir del kiosk: se descarta.
fn drop_terminal_sigint(events: &mut EventHandler) {
    let mut keep = Vec::new();
    while let Ok(ev) = events.rx.try_recv() {
        if !matches!(ev, AppEvent::Shutdown("SIGINT")) {
            keep.push(ev);
        }
    }
    let tx = events.sender();
    for ev in keep {
        let _ = tx.send(ev);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn low_power_raises_interval_floors_only() {
        let mut c = AppConfig::default();
        c.ui.low_power = true;
        let iv = Intervals::from_config(&c);
        assert_eq!(iv.system, Duration::from_secs(2));
        assert_eq!(iv.network, Duration::from_secs(2));
        let sys = effective_system_config(&c);
        assert_eq!(sys.processes_interval_sec, 5);
        c.system.update_interval_sec = 9;
        assert_eq!(Intervals::from_config(&c).system, Duration::from_secs(9));
        c.ui.low_power = false;
        assert_eq!(effective_system_config(&c).processes_interval_sec, 3);
    }

    use super::*;
    use crate::models::RemoteNodeMetrics;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use ratatui::backend::TestBackend;
    use std::sync::Mutex;

    fn key(code: KeyCode) -> AppEvent {
        AppEvent::Key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    fn terminal() -> Terminal<TestBackend> {
        Terminal::new(TestBackend::new(120, 40)).unwrap()
    }

    /// Nodo remoto que tarda 60 s en responder (red caída con timeout largo).
    fn slow_node_spawner(cfg: &AppConfig, ctx: &CollectorCtx, _seed: Seed) -> Vec<JoinHandle<()>> {
        let id = cfg
            .remote_nodes
            .servers
            .first()
            .map(|s| s.id.clone())
            .unwrap_or_default();
        vec![tokio::spawn(periodic(
            ctx.clone(),
            CollectorKind::RemoteNodes,
            Duration::from_secs(5),
            move || {
                let id = id.clone();
                async move {
                    tokio::time::sleep(Duration::from_secs(60)).await;
                    Some(DataUpdate::RemoteNodes(vec![
                        RemoteNodeMetrics::new_offline(
                            id,
                            "lento".into(),
                            "10.0.0.9:9095".into(),
                            true,
                        ),
                    ]))
                }
            },
        ))]
    }

    #[tokio::test(start_paused = true)]
    async fn slow_node_does_not_freeze_keys() {
        let mut app = App::new(AppConfig::default());
        let mut events = EventHandler::without_input();
        let tx = events.sender();
        let start = tokio::time::Instant::now();
        tx.send(key(KeyCode::Char('s'))).unwrap(); // al salvapantallas
        tx.send(key(KeyCode::Char('x'))).unwrap(); // cualquier tecla despierta
        tx.send(key(KeyCode::Char('q'))).unwrap(); // salir
        tx.send(key(KeyCode::Char('q'))).unwrap(); // confirma la salida
        let mut term = terminal();
        let exit = run_loop(&mut term, &mut app, &mut events, &slow_node_spawner, || {})
            .await
            .unwrap();
        assert_eq!(exit, LoopExit::Quit);
        assert!(!app.running);
        // Con el reloj pausado, si el bucle hubiera esperado al nodo habría
        // avanzado 60 s antes de procesar las teclas
        assert!(
            start.elapsed() < Duration::from_secs(1),
            "{:?}",
            start.elapsed()
        );
    }

    #[tokio::test(start_paused = true)]
    async fn collectors_skip_ticks_while_result_is_unapplied() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let ctx = CollectorCtx::new(tx, 7);
        let calls = Arc::new(Mutex::new(0u32));
        let c = calls.clone();
        let h = tokio::spawn(periodic(
            ctx.clone(),
            CollectorKind::Disks,
            Duration::from_secs(1),
            move || {
                *c.lock().unwrap() += 1;
                async { Some(DataUpdate::Disks(Vec::new())) }
            },
        ));
        // 10 s sin que el bucle aplique nada: una sola medición en cola
        tokio::time::sleep(Duration::from_secs(10)).await;
        assert_eq!(*calls.lock().unwrap(), 1);
        assert!(matches!(
            rx.try_recv(),
            Ok(AppEvent::Data { generation: 7, .. })
        ));
        assert!(rx.try_recv().is_err());
        // Aplicado: en el siguiente tick vuelve a medir
        ctx.applied(CollectorKind::Disks);
        tokio::time::sleep(Duration::from_millis(1500)).await;
        assert_eq!(*calls.lock().unwrap(), 2);
        h.abort();
    }

    #[test]
    fn intervals_follow_config_with_minimums() {
        let mut c = AppConfig::default();
        c.system.update_interval_sec = 0;
        c.storage.update_interval_sec = 1;
        c.remote_nodes.update_interval_sec = 7;
        let iv = Intervals::from_config(&c);
        assert_eq!(iv.system, Duration::from_secs(1));
        assert_eq!(iv.disks, Duration::from_secs(5));
        assert_eq!(iv.remote_nodes, Duration::from_secs(7));
    }

    #[tokio::test(start_paused = true)]
    async fn config_reload_rebuilds_collectors_with_new_intervals() {
        let dir = std::env::temp_dir().join(format!("sentinux-rt-reload-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.yaml");

        let mut app = App::new(AppConfig::default());
        app.config_path = path.clone();
        let mut events = EventHandler::without_input();
        let tx = events.sender();

        // Registra la configuración con que se lanzó cada juego de colectores
        let seen: Arc<Mutex<Vec<(u64, Intervals, String)>>> = Default::default();
        let s = seen.clone();
        let spawner = move |cfg: &AppConfig, ctx: &CollectorCtx, _seed: Seed| {
            s.lock().unwrap().push((
                ctx.generation,
                Intervals::from_config(cfg),
                cfg.theme.clone(),
            ));
            Vec::new()
        };

        // Config: cambiar el tema en el borrador y guardar (s) => aplica sin reiniciar
        tx.send(key(KeyCode::Char('c'))).unwrap();
        let mut term = terminal();
        let driver = {
            let tx = tx.clone();
            let path = path.clone();
            async move {
                tokio::task::yield_now().await;
                // Recarga completa desde disco con otro intervalo
                tokio::time::sleep(Duration::from_millis(10)).await;
                std::fs::write(
                    &path,
                    "theme: mocha\nsystem:\n  update_interval_sec: 9\nremote_nodes:\n  update_interval_sec: 3\n",
                )
                .unwrap();
                tx.send(key(KeyCode::Char('R'))).unwrap();
                tokio::time::sleep(Duration::from_millis(10)).await;
                tx.send(key(KeyCode::Esc)).unwrap(); // volver al dashboard
                tx.send(key(KeyCode::Char('q'))).unwrap();
                tx.send(key(KeyCode::Char('q'))).unwrap(); // confirma la salida
            }
        };
        let (res, _) = tokio::join!(
            run_loop(&mut term, &mut app, &mut events, &spawner, || {}),
            driver
        );
        res.unwrap();

        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 2, "arranque + recarga");
        assert_eq!(seen[0].0, 1);
        assert_eq!(seen[0].1.system, Duration::from_secs(1));
        assert_eq!(seen[1].0, 2, "generación nueva");
        assert_eq!(seen[1].1.system, Duration::from_secs(9));
        assert_eq!(seen[1].1.remote_nodes, Duration::from_secs(3));
        assert_eq!(seen[1].2, "mocha");
        assert_eq!(app.config.theme, "mocha", "la config nueva quedó aplicada");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test(start_paused = true)]
    async fn stale_generation_results_are_dropped() {
        let mut app = App::new(AppConfig::default());
        let mut events = EventHandler::without_input();
        let tx = events.sender();
        let disk = crate::models::DiskMetrics {
            label: "viejo".into(),
            mount_point: "/".into(),
            total_bytes: 0,
            used_bytes: 0,
            free_bytes: 0,
            used_percent: 0.0,
            is_network: false,
            is_accessible: true,
            temperature_celsius: None,
            status_text: "OK".into(),
        };
        tx.send(AppEvent::Data {
            generation: 99,
            update: DataUpdate::Disks(vec![disk]),
        })
        .unwrap();
        tx.send(key(KeyCode::Char('q'))).unwrap();
        tx.send(key(KeyCode::Char('q'))).unwrap(); // confirma la salida
        let mut term = terminal();
        let none = |_: &AppConfig, _: &CollectorCtx, _: Seed| Vec::new();
        run_loop(&mut term, &mut app, &mut events, &none, || {})
            .await
            .unwrap();
        assert!(app.disks.is_empty());
    }

    // ------------------------------------------------ addons de vista

    use crate::addons::view::TerminalHandoff;
    use crate::addons::{AddonSpec, Origin, ViewKey};

    /// Cesión de terminal falsa: cuenta las llamadas y, si se pide, simula un
    /// Ctrl+C dentro de la vista (SIGINT que también le llega al kiosk).
    struct FakeHandoff {
        suspended: u32,
        resumed: u32,
        sigint: Option<tokio::sync::mpsc::UnboundedSender<AppEvent>>,
    }

    impl<B: Backend> TerminalHandoff<B> for FakeHandoff {
        fn suspend(&mut self, _t: &mut Terminal<B>) -> std::io::Result<()> {
            self.suspended += 1;
            if let Some(tx) = &self.sigint {
                let _ = tx.send(AppEvent::Shutdown("SIGINT"));
            }
            Ok(())
        }
        fn resume(&mut self, _t: &mut Terminal<B>) -> std::io::Result<()> {
            self.resumed += 1;
            Ok(())
        }
    }

    fn view_spec(argv: &[&str]) -> AddonSpec {
        AddonSpec {
            id: "demo".into(),
            name: "Demo".into(),
            version: String::new(),
            api: 1,
            kind: crate::models::AddonKind::View,
            argv: argv.iter().map(std::string::ToString::to_string).collect(),
            cwd: None,
            interval: Duration::from_secs(10),
            timeout: Duration::from_secs(2),
            max_output: 16384,
            env: Vec::new(),
            key: Some(ViewKey::Char('g')),
            max_session: Some(Duration::from_secs(20)),
            origin: Origin::Custom,
            run: Default::default(),
        }
    }

    fn exit_cmd(code: u8) -> Vec<String> {
        if cfg!(windows) {
            vec!["cmd".into(), "/C".into(), format!("exit {code}")]
        } else {
            vec!["/bin/sh".into(), "-c".into(), format!("exit {code}")]
        }
    }

    async fn press_view(argv: Vec<String>, sigint: bool) -> (App, FakeHandoff, String) {
        let mut app = App::new(AppConfig::default());
        let refs: Vec<&str> = argv.iter().map(String::as_str).collect();
        app.addon_views = vec![view_spec(&refs)];
        let mut events = EventHandler::without_input();
        let tx = events.sender();
        tx.send(key(KeyCode::Char('g'))).unwrap();
        tx.send(key(KeyCode::Char('q'))).unwrap();
        tx.send(key(KeyCode::Char('q'))).unwrap(); // confirma la salida
        let mut fake = FakeHandoff {
            suspended: 0,
            resumed: 0,
            sigint: sigint.then(|| tx.clone()),
        };
        let mut term = terminal();
        let none = |_: &AppConfig, _: &CollectorCtx, _: Seed| Vec::new();
        let exit = run_loop_with(&mut term, &mut app, &mut events, &none, &mut fake, || {})
            .await
            .unwrap();
        assert_eq!(exit, LoopExit::Quit);
        let screen = format!("{:?}", term.backend().buffer());
        (app, fake, screen)
    }

    #[tokio::test]
    async fn view_key_hands_over_the_terminal_and_redraws() {
        let (app, fake, screen) = press_view(exit_cmd(0), true).await;
        // Tras volver se redibujó el dashboard completo (clear + draw)
        assert!(
            screen.contains("ADDONS") || screen.contains("SYS"),
            "{screen}"
        );
        assert_eq!((fake.suspended, fake.resumed), (1, 1));
        assert!(app.assist.toast.is_none(), "sin error no hay toast");
        // El SIGINT del Ctrl+C dentro de la vista no cerró el kiosk: salió por la q
        assert!(!app.notices.iter().any(|(_, n)| n.contains("SIGINT")));
    }

    #[tokio::test]
    async fn failing_or_missing_view_shows_a_toast_and_returns() {
        let (app, fake, _) = press_view(exit_cmd(3), false).await;
        assert_eq!((fake.suspended, fake.resumed), (1, 1));
        let toast = app.assist.toast.as_ref().expect("toast de error");
        assert!(
            toast.is_error && toast.text.contains("código 3"),
            "{}",
            toast.text
        );

        let (app, fake, _) = press_view(vec!["/no/existe/vista-sentinux".into()], false).await;
        assert_eq!(fake.resumed, 1, "la terminal se restaura aunque no exista");
        let toast = app.assist.toast.as_ref().expect("toast de error");
        assert!(
            toast.is_error && toast.text.contains("Demo"),
            "{}",
            toast.text
        );
    }

    #[tokio::test]
    async fn without_a_real_terminal_the_view_is_refused_with_a_toast() {
        let mut app = App::new(AppConfig::default());
        app.addon_views = vec![view_spec(&["x"])];
        let mut events = EventHandler::without_input();
        let tx = events.sender();
        tx.send(key(KeyCode::Char('g'))).unwrap();
        tx.send(key(KeyCode::Char('q'))).unwrap();
        tx.send(key(KeyCode::Char('q'))).unwrap(); // confirma la salida
        let mut term = terminal();
        let none = |_: &AppConfig, _: &CollectorCtx, _: Seed| Vec::new();
        run_loop(&mut term, &mut app, &mut events, &none, || {})
            .await
            .unwrap();
        assert!(app
            .assist
            .toast
            .as_ref()
            .is_some_and(|t| t.text.contains("ceder la terminal")));
    }

    /// Cualquier tecla fuera de `RESERVED_CHARS` no hace nada en el dashboard:
    /// si app.rs gana una tecla nueva, este test obliga a reservarla.
    #[test]
    fn reserved_keys_cover_every_core_key() {
        let mut cfg = AppConfig::default();
        cfg.remote_nodes.enabled = true;
        cfg.remote_nodes.servers = vec![crate::config::RemoteServerConfig {
            id: "n".into(),
            name: "N".into(),
            address: "http://127.0.0.1:1".into(),
            alert_on_disconnect: false,
            token: None,
        }];
        let base = App::new(cfg);
        let fp = |a: &App| {
            format!(
                "{:?} {} {} {} {} {:?}",
                a.view_mode, a.active_tab, a.show_help, a.running, a.assist.ask.open, a.brightness
            )
        };
        for tab in 0..base.total_tabs() {
            for c in (0x21u8..0x7f).map(char::from) {
                if crate::addons::RESERVED_CHARS.contains(c) {
                    continue;
                }
                let mut app = App::new(base.config.clone());
                app.active_tab = tab;
                let before = fp(&app);
                app.handle_key_event(crossterm::event::KeyEvent::new(
                    KeyCode::Char(c),
                    KeyModifiers::NONE,
                ));
                assert_eq!(
                    before,
                    fp(&app),
                    "la tecla '{c}' la usa el núcleo (pestaña {tab})"
                );
            }
        }
    }
}
