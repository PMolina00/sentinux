//! Main kiosk loop and collector supervisor.
//!
//! No collector runs inside the loop: each one is a tokio task with its own timer
//! (`MissedTickBehavior::Skip`) that sends its result over the event bus
//! (`AppEvent::Data`). The loop only applies results and draws, so a down node, a hung
//! NFS mount or a slow addon never freezes the keyboard.
//!
//! "Already in flight" guard: each collector has an "unapplied result" flag. The
//! collector raises it when sending and the loop clears it when applying; while it is
//! raised the collector skips its ticks. So there is never more than one queued result
//! per collector, even if the loop falls behind.
//!
//! Config reload: `Supervisor::restart` aborts the current set of collectors and starts
//! a new one with the new config and a new `generation`; results still arriving from
//! the previous set are discarded.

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

/// What a collector task needs to deliver results.
#[derive(Clone)]
pub struct CollectorCtx {
    tx: UnboundedSender<AppEvent>,
    pub generation: u64,
    /// One "unapplied result" flag per collector, owned by this generation (an old
    /// task that has not been cancelled yet cannot block the new one)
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

    /// The last result of `kind` has not been applied yet.
    pub fn busy(&self, kind: CollectorKind) -> bool {
        self.pending[kind.index()].load(Ordering::Acquire)
    }

    /// Delivers a result. Returns false if the loop has already ended.
    pub fn emit(&self, update: DataUpdate) -> bool {
        self.pending[update.kind().index()].store(true, Ordering::Release);
        self.tx
            .send(AppEvent::Data {
                generation: self.generation,
                update,
            })
            .is_ok()
    }

    /// The loop applied the result of `kind`: the collector may measure again.
    pub fn applied(&self, kind: CollectorKind) {
        self.pending[kind.index()].store(false, Ordering::Release);
    }
}

/// Previous state some collectors use to keep their last valid result.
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

/// Spawns the collector tasks for a config. In production this is
/// [`spawn_collectors`]; tests inject fake collectors.
pub type Spawner = dyn Fn(&AppConfig, &CollectorCtx, Seed) -> Vec<JoinHandle<()>>;

/// Effective intervals (with their minimums applied).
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
        // Low-power profile: 2 s floor for system and network
        let lp = |min: u64| if c.ui.low_power { min.max(2) } else { min };
        Self {
            system: s(c.system.update_interval_sec, lp(1)),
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

/// Effective system config: applies the `ui.low_power` profile
/// (system >= 2 s, processes >= 5 s) without touching the user's config.
pub fn effective_system_config(c: &AppConfig) -> crate::config::SystemConfig {
    let mut s = c.system.clone();
    if c.ui.low_power {
        s.update_interval_sec = s.update_interval_sec.max(2);
        s.processes_interval_sec = s.processes_interval_sec.max(5);
    }
    s
}

/// Collector loop: tick (the first one is immediate, for the async initial load), skip
/// the tick if the previous result is still unapplied, measure and send.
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

/// Real collectors.
pub fn spawn_collectors(cfg: &AppConfig, ctx: &CollectorCtx, seed: Seed) -> Vec<JoinHandle<()>> {
    let iv = Intervals::from_config(cfg);
    let mut handles = Vec::new();

    // System (sysinfo + Docker) is synchronous and runs entirely in spawn_blocking.
    // `periodic` awaits the JoinHandle, so while a measurement is still on the blocking
    // thread no other one of this generation starts (`busy` covers the unapplied
    // result). Known limitation: after `restart` the old task is aborted, but a blocking
    // thread already running cannot be cancelled and lives on until it finishes
    // (bounded: Docker has a 3 s deadline); the new collector has its own state. The
    // collector is created inside the blocking thread (the first process scan is slow
    // on modest CPUs).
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

    // Network (traffic + TCP latency with its own timeout)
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

    // Disks (each mount in its own spawn_blocking, with a circuit breaker)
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

    // Calendar (local file, still read off the runtime thread)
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

    // Remote nodes: keep the last result for the next poll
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

    // Addons: own scheduler (per-addon interval and timeout, rediscovery every
    // `addons.update_interval_sec`); polled every second and only emits on changes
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

    // Assistant feed (the HTTP client belongs to FeedCollector)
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

/// Owner of the current set of collectors.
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

    /// Aborts the current collectors and starts new ones with `app`'s config.
    pub fn restart(&mut self, app: &App, spawner: &Spawner) {
        self.abort_all();
        self.ctx = CollectorCtx::new(self.ctx.tx.clone(), self.ctx.generation + 1);
        self.handles = spawner(&app.config, &self.ctx, Seed::from_app(app));
    }

    /// True if the result belongs to the current generation (and marks it applied).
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

/// How the loop ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoopExit {
    /// Normal exit (q/Esc, signal or end of the event bus)
    Quit,
    /// Process restart requested from Config (Ctrl+R): the caller restores the
    /// terminal and re-execs its own binary
    Reexec,
}

/// Main loop: draw, wait for an event, apply it. Never waits on a collector.
///
/// `on_tick` runs on every tick (the real kiosk sends the console inhibitor heartbeat).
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

/// Like [`run_loop`], with the way to hand the terminal over to view addons.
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
    // The 250 ms tick only redraws when the displayed second (clock) changed; other
    // events bring new data and always redraw.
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
                app.log_notice(format!("{signal} received: exiting"));
                app.running = false;
            }
        }

        if let Some(spec) = app.take_view_request() {
            // Draw the "Opening <name>…" box before handing over the terminal (mpv can be slow).
            terminal.draw(|f| crate::ui::render(f, app))?;
            // Collectors keep running in their tasks; the loop waits for the view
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

/// During a view the terminal is in cooked mode: a Ctrl+C inside the program also
/// reaches the kiosk (same foreground process group) as SIGINT. That SIGINT was meant
/// for the view, not to quit the kiosk, so it is discarded.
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

    /// Remote node that takes 60 s to answer (network down with a long timeout).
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
                            "slow".into(),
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
        tx.send(key(KeyCode::Char('s'))).unwrap(); // to the screensaver
        tx.send(key(KeyCode::Char('x'))).unwrap(); // any key wakes it
        tx.send(key(KeyCode::Char('q'))).unwrap(); // quit
        tx.send(key(KeyCode::Char('q'))).unwrap(); // confirm quit
        let mut term = terminal();
        let exit = run_loop(&mut term, &mut app, &mut events, &slow_node_spawner, || {})
            .await
            .unwrap();
        assert_eq!(exit, LoopExit::Quit);
        assert!(!app.running);
        // With the clock paused, had the loop waited for the node it would have
        // advanced 60 s before processing the keys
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
        // 10 s without the loop applying anything: a single queued measurement
        tokio::time::sleep(Duration::from_secs(10)).await;
        assert_eq!(*calls.lock().unwrap(), 1);
        assert!(matches!(
            rx.try_recv(),
            Ok(AppEvent::Data { generation: 7, .. })
        ));
        assert!(rx.try_recv().is_err());
        // Applied: it measures again on the next tick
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

        // Record the config each set of collectors was started with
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

        // Open the Config view
        tx.send(key(KeyCode::Char('c'))).unwrap();
        let mut term = terminal();
        let driver = {
            let tx = tx.clone();
            let path = path.clone();
            async move {
                tokio::task::yield_now().await;
                // Full reload from disk with a different interval
                tokio::time::sleep(Duration::from_millis(10)).await;
                std::fs::write(
                    &path,
                    "theme: mocha\nsystem:\n  update_interval_sec: 9\nremote_nodes:\n  update_interval_sec: 3\n",
                )
                .unwrap();
                tx.send(key(KeyCode::Char('R'))).unwrap();
                tokio::time::sleep(Duration::from_millis(10)).await;
                tx.send(key(KeyCode::Esc)).unwrap(); // back to the dashboard
                tx.send(key(KeyCode::Char('q'))).unwrap();
                tx.send(key(KeyCode::Char('q'))).unwrap(); // confirm quit
            }
        };
        let (res, _) = tokio::join!(
            run_loop(&mut term, &mut app, &mut events, &spawner, || {}),
            driver
        );
        res.unwrap();

        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 2, "startup + reload");
        assert_eq!(seen[0].0, 1);
        assert_eq!(seen[0].1.system, Duration::from_secs(1));
        assert_eq!(seen[1].0, 2, "new generation");
        assert_eq!(seen[1].1.system, Duration::from_secs(9));
        assert_eq!(seen[1].1.remote_nodes, Duration::from_secs(3));
        assert_eq!(seen[1].2, "mocha");
        assert_eq!(app.config.theme, "mocha", "the new config was applied");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test(start_paused = true)]
    async fn stale_generation_results_are_dropped() {
        let mut app = App::new(AppConfig::default());
        let mut events = EventHandler::without_input();
        let tx = events.sender();
        let disk = crate::models::DiskMetrics {
            label: "stale".into(),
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
        tx.send(key(KeyCode::Char('q'))).unwrap(); // confirm quit
        let mut term = terminal();
        let none = |_: &AppConfig, _: &CollectorCtx, _: Seed| Vec::new();
        run_loop(&mut term, &mut app, &mut events, &none, || {})
            .await
            .unwrap();
        assert!(app.disks.is_empty());
    }

    // ------------------------------------------------ view addons

    use crate::addons::view::TerminalHandoff;
    use crate::addons::{AddonSpec, Origin, ViewKey};

    /// Fake terminal handoff: counts calls and, if asked, simulates a Ctrl+C inside
    /// the view (a SIGINT that also reaches the kiosk).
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
        tx.send(key(KeyCode::Char('q'))).unwrap(); // confirm quit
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
        // After returning, the full dashboard was redrawn (clear + draw)
        assert!(
            screen.contains("ADDONS") || screen.contains("SYS"),
            "{screen}"
        );
        assert_eq!((fake.suspended, fake.resumed), (1, 1));
        assert!(app.assist.toast.is_none(), "no error, no toast");
        // The SIGINT from Ctrl+C inside the view did not close the kiosk: it quit via q
        assert!(!app.notices.iter().any(|(_, n)| n.contains("SIGINT")));
    }

    #[tokio::test]
    async fn failing_or_missing_view_shows_a_toast_and_returns() {
        let (app, fake, _) = press_view(exit_cmd(3), false).await;
        assert_eq!((fake.suspended, fake.resumed), (1, 1));
        let toast = app.assist.toast.as_ref().expect("error toast");
        assert!(
            toast.is_error && toast.text.contains("code 3"),
            "{}",
            toast.text
        );

        let (app, fake, _) = press_view(vec!["/no/existe/vista-sentinux".into()], false).await;
        assert_eq!(
            fake.resumed, 1,
            "the terminal is restored even if the program is missing"
        );
        let toast = app.assist.toast.as_ref().expect("error toast");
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
        tx.send(key(KeyCode::Char('q'))).unwrap(); // confirm quit
        let mut term = terminal();
        let none = |_: &AppConfig, _: &CollectorCtx, _: Seed| Vec::new();
        run_loop(&mut term, &mut app, &mut events, &none, || {})
            .await
            .unwrap();
        assert!(app
            .assist
            .toast
            .as_ref()
            .is_some_and(|t| t.text.contains("hand over the terminal")));
    }

    /// Any key outside `RESERVED_CHARS` does nothing on the dashboard: if app.rs gains
    /// a new key, this test forces it to be reserved.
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
                    "key '{c}' is used by the core (tab {tab})"
                );
            }
        }
    }
}
