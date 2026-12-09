//! Bus de eventos del kiosk: teclado, tick de redibujado, resultados de los
//! colectores (que corren en tareas de fondo, ver `runtime`) y señales.
//!
//! Todos los productores están acotados, aunque el canal no tenga límite:
//! - el tick y el "despertar" (`request_redraw`) se coalescen con una bandera
//!   "pendiente" que el bucle limpia al recibirlos (nunca hay más de uno en cola);
//! - cada colector tiene su bandera "resultado sin aplicar" (`runtime`), así que
//!   como mucho hay un resultado por colector esperando;
//! - el teclado lo produce una persona.

use crate::models::{
    AssistantState, CalendarData, DiskMetrics, NetworkMetrics, RemoteNodeMetrics, SystemMetrics,
    WeatherData,
};
use crossterm::event::{
    Event as CrosstermEvent, EventStream, KeyCode, KeyEvent, KeyEventKind, KeyModifiers,
};
use futures::{Stream, StreamExt};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{mpsc, watch};
use tokio::time::{interval, MissedTickBehavior};

/// Período del tick de redibujado / inactividad.
pub const TICK: Duration = Duration::from_millis(250);

/// Colectores que corren en segundo plano.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CollectorKind {
    System,
    Network,
    Disks,
    Weather,
    Calendar,
    RemoteNodes,
    Addons,
    Assistant,
}

impl CollectorKind {
    pub const COUNT: usize = 8;
    pub const ALL: [CollectorKind; Self::COUNT] = [
        Self::System,
        Self::Network,
        Self::Disks,
        Self::Weather,
        Self::Calendar,
        Self::RemoteNodes,
        Self::Addons,
        Self::Assistant,
    ];

    pub fn index(self) -> usize {
        self as usize
    }
}

/// Resultado de un colector, listo para aplicar al estado.
#[derive(Debug)]
pub enum DataUpdate {
    System(Box<SystemMetrics>),
    Network(Box<NetworkMetrics>),
    Disks(Vec<DiskMetrics>),
    /// Datos y, si no se pudo actualizar, el aviso (va al registro de avisos)
    Weather(Box<WeatherData>, Option<String>),
    Calendar(Box<CalendarData>),
    RemoteNodes(Vec<RemoteNodeMetrics>),
    /// Addons: datos, vistas registradas y avisos nuevos
    Addons(Box<crate::addons::AddonsSnapshot>),
    Assistant(Box<AssistantState>),
}

impl DataUpdate {
    pub fn kind(&self) -> CollectorKind {
        match self {
            Self::System(_) => CollectorKind::System,
            Self::Network(_) => CollectorKind::Network,
            Self::Disks(_) => CollectorKind::Disks,
            Self::Weather(..) => CollectorKind::Weather,
            Self::Calendar(_) => CollectorKind::Calendar,
            Self::RemoteNodes(_) => CollectorKind::RemoteNodes,
            Self::Addons(_) => CollectorKind::Addons,
            Self::Assistant(_) => CollectorKind::Assistant,
        }
    }
}

#[derive(Debug)]
pub enum AppEvent {
    Key(KeyEvent),
    /// Texto pegado de una vez (bracketed paste): no llega como teclas sueltas
    Paste(String),
    Tick,
    Resize(u16, u16),
    /// Resultado de un colector. `generation` identifica el juego de colectores
    /// que lo produjo: tras una recarga de configuración se descartan los viejos.
    Data {
        generation: u64,
        update: DataUpdate,
    },
    /// El lector de teclado falló y se está reintentando
    InputError(String),
    /// El lector de teclado volvió a leer eventos tras un fallo
    InputRecovered,
    /// SIGTERM / SIGINT / SIGHUP: salir restaurando consola y brillo
    Shutdown(&'static str),
}

/// Canal para que las tareas en segundo plano (respuestas de acciones y preguntas
/// del asistente) pidan un redibujado sin tocar el bucle principal.
static WAKE_TX: Mutex<Option<mpsc::UnboundedSender<AppEvent>>> = Mutex::new(None);
/// Hay un "despertar" en cola sin procesar (se coalescen)
static WAKE_PENDING: AtomicBool = AtomicBool::new(false);

/// Tecla sintética que ninguna terminal genera (Null con todos los modificadores).
pub fn wake_key() -> KeyEvent {
    KeyEvent::new(
        KeyCode::Null,
        KeyModifiers::SHIFT | KeyModifiers::CONTROL | KeyModifiers::ALT,
    )
}

pub fn is_wake_key(key: &KeyEvent) -> bool {
    key.code == KeyCode::Null
        && key
            .modifiers
            .contains(KeyModifiers::ALT | KeyModifiers::CONTROL)
}

/// Pide al bucle principal que procese resultados pendientes y redibuje.
/// No hace nada si el bus de eventos todavía no existe (tests). Si ya hay un
/// despertar en cola no se encola otro.
pub fn request_redraw() {
    if WAKE_PENDING.swap(true, Ordering::AcqRel) {
        return;
    }
    let guard = WAKE_TX
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    match guard.as_ref() {
        Some(tx) if tx.send(AppEvent::Key(wake_key())).is_ok() => {}
        _ => WAKE_PENDING.store(false, Ordering::Release),
    }
}

// ------------------------------------------------------------------ teclado

/// Control del lector de teclado.
///
/// `pause()` suelta la terminal: el lector deja de leer y **destruye** su
/// `EventStream` (crossterm deja de consumir stdin). `resume()` crea uno nuevo y
/// vuelve a leer. Pensado para "ceder la pantalla" a un addon de vista: el núcleo
/// pausa el lector, sale de la pantalla alternativa / modo raw, deja que el
/// programa externo use la TTY y al volver reanuda y redibuja. El cambio se
/// aplica de forma asíncrona (en cuanto la tarea del lector se despierta, en
/// microsegundos); quien necesite la garantía de que ya no lee puede esperar con
/// [`InputHandle::wait_paused`].
#[derive(Clone)]
pub struct InputHandle {
    paused: Arc<watch::Sender<bool>>,
    /// El lector confirma aquí que soltó (true) o retomó (false) la terminal
    idle: watch::Receiver<bool>,
}

impl InputHandle {
    pub fn pause(&self) {
        self.paused.send_replace(true);
    }

    pub fn resume(&self) {
        self.paused.send_replace(false);
    }

    pub fn is_paused(&self) -> bool {
        *self.paused.borrow()
    }

    /// Espera a que el lector haya soltado el `EventStream` tras `pause()`.
    pub async fn wait_paused(&self) {
        let mut idle = self.idle.clone();
        let _ = idle.wait_for(|v| *v).await;
    }
}

/// Espera antes del reintento `n` (1, 2, ...): 100 ms, 200 ms, ... hasta 5 s.
pub fn input_backoff(attempt: u32) -> Duration {
    let ms = 100u64.saturating_mul(1u64 << attempt.saturating_sub(1).min(16));
    Duration::from_millis(ms.min(5_000))
}

fn map_terminal_event(event: CrosstermEvent) -> Option<AppEvent> {
    // Solo pulsaciones: en terminales con protocolo extendido una tecla
    // también genera eventos de liberación y no debe actuar dos veces.
    match event {
        CrosstermEvent::Key(key) if key.kind != KeyEventKind::Release => Some(AppEvent::Key(key)),
        CrosstermEvent::Paste(text) => Some(AppEvent::Paste(text)),
        CrosstermEvent::Resize(w, h) => Some(AppEvent::Resize(w, h)),
        _ => None,
    }
}

/// Lector de teclado que sobrevive a errores: si el flujo devuelve un error o
/// se termina, avisa (`InputError`), espera con backoff y crea uno nuevo con
/// `make_stream`. Atiende pausa/reanudación (ver [`InputHandle`]).
pub async fn keyboard_reader<S, F>(
    tx: mpsc::UnboundedSender<AppEvent>,
    mut paused: watch::Receiver<bool>,
    idle: watch::Sender<bool>,
    make_stream: F,
) where
    S: Stream<Item = std::io::Result<CrosstermEvent>> + Unpin,
    F: Fn() -> S,
{
    let mut failures: u32 = 0;
    loop {
        // En pausa: sin flujo abierto hasta que se reanude
        if *paused.borrow_and_update() {
            idle.send_replace(true);
            if paused.wait_for(|p| !*p).await.is_err() {
                return;
            }
        }
        idle.send_replace(false);

        let mut stream = make_stream();
        let failure = loop {
            tokio::select! {
                changed = paused.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    if *paused.borrow() {
                        break None;
                    }
                }
                ev = stream.next() => match ev {
                    Some(Ok(event)) => {
                        if failures > 0 {
                            failures = 0;
                            if tx.send(AppEvent::InputRecovered).is_err() {
                                return;
                            }
                        }
                        if let Some(ev) = map_terminal_event(event) {
                            if tx.send(ev).is_err() {
                                return;
                            }
                        }
                    }
                    Some(Err(e)) => break Some(e.to_string()),
                    None => break Some("el flujo de eventos de la terminal se cerró".to_string()),
                }
            }
        };
        drop(stream);

        if let Some(msg) = failure {
            failures = failures.saturating_add(1);
            let text = format!("teclado: {msg} (reintento {failures})");
            if tx.send(AppEvent::InputError(text)).is_err() {
                return;
            }
            tokio::time::sleep(input_backoff(failures)).await;
        }
    }
}

// ------------------------------------------------------------------ bus

pub struct EventHandler {
    pub rx: mpsc::UnboundedReceiver<AppEvent>,
    tx: mpsc::UnboundedSender<AppEvent>,
    tick_pending: Arc<AtomicBool>,
    input: Option<InputHandle>,
    tick: Duration,
}

/// Período del tick según el perfil: 500 ms en `ui.low_power`, [`TICK`] si no.
pub fn tick_for(low_power: bool) -> Duration {
    if low_power {
        Duration::from_millis(500)
    } else {
        TICK
    }
}

/// Retraso máximo del bucle de eventos en una ventana: cuánto tarda un tick en
/// llegar por encima de su período. Ventana deslizante por bloques de `WINDOW`.
#[derive(Debug)]
pub struct LagTracker {
    last: Option<std::time::Instant>,
    window_start: Option<std::time::Instant>,
    current_max: Duration,
    published: Duration,
}

impl Default for LagTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl LagTracker {
    pub const WINDOW: Duration = Duration::from_secs(10);

    pub fn new() -> Self {
        Self {
            last: None,
            window_start: None,
            current_max: Duration::ZERO,
            published: Duration::ZERO,
        }
    }

    /// Registra un tick recibido en `now` con período esperado `period`.
    pub fn observe(&mut self, now: std::time::Instant, period: Duration) {
        if let Some(prev) = self.last {
            let lag = now.saturating_duration_since(prev).saturating_sub(period);
            self.current_max = self.current_max.max(lag);
        }
        self.last = Some(now);
        let start = *self.window_start.get_or_insert(now);
        if now.saturating_duration_since(start) >= Self::WINDOW {
            self.published = self.current_max;
            self.current_max = Duration::ZERO;
            self.window_start = Some(now);
        }
    }

    /// Máximo de la última ventana cerrada, o el de la ventana en curso si es mayor.
    pub fn max_lag(&self) -> Duration {
        self.published.max(self.current_max)
    }
}

impl EventHandler {
    /// Bus completo: lector de teclado de la terminal, tick y señales (unix).
    /// Sin `Default` a propósito: lanza tareas y toma la terminal.
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self::with_tick(TICK)
    }

    /// Como [`EventHandler::new`] con otro período de tick (perfil `low_power`).
    pub fn with_tick(tick: Duration) -> Self {
        let mut handler = Self::without_input_tick(tick);
        let (pause_tx, pause_rx) = watch::channel(false);
        let (idle_tx, idle_rx) = watch::channel(false);
        tokio::spawn(keyboard_reader(
            handler.tx.clone(),
            pause_rx,
            idle_tx,
            EventStream::new,
        ));
        handler.input = Some(InputHandle {
            paused: Arc::new(pause_tx),
            idle: idle_rx,
        });
        spawn_signal_listener(handler.tx.clone());
        handler
    }

    /// Bus sin teclado ni señales (tests: los eventos se inyectan con `sender`).
    pub fn without_input() -> Self {
        Self::without_input_tick(TICK)
    }

    fn without_input_tick(tick: Duration) -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        {
            let mut wake = WAKE_TX
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            *wake = Some(tx.clone());
            WAKE_PENDING.store(false, Ordering::Release);
        }
        let tick_pending = Arc::new(AtomicBool::new(false));
        let tx_tick = tx.clone();
        let pending = tick_pending.clone();
        tokio::spawn(async move {
            let mut iv = interval(tick);
            iv.set_missed_tick_behavior(MissedTickBehavior::Skip);
            loop {
                iv.tick().await;
                // Si el bucle todavía no procesó el tick anterior no se encola otro
                if pending.swap(true, Ordering::AcqRel) {
                    continue;
                }
                if tx_tick.send(AppEvent::Tick).is_err() {
                    break;
                }
            }
        });
        Self {
            rx,
            tx,
            tick_pending,
            input: None,
            tick,
        }
    }

    /// Período de tick de este bus.
    pub fn tick_period(&self) -> Duration {
        self.tick
    }

    pub fn sender(&self) -> mpsc::UnboundedSender<AppEvent> {
        self.tx.clone()
    }

    /// Control del lector de teclado (None en el bus de tests).
    pub fn input(&self) -> Option<&InputHandle> {
        self.input.as_ref()
    }

    pub async fn next(&mut self) -> Option<AppEvent> {
        let ev = self.rx.recv().await?;
        // Liberar las banderas de coalescencia en cuanto el evento sale de la cola
        match &ev {
            AppEvent::Tick => self.tick_pending.store(false, Ordering::Release),
            AppEvent::Key(k) if is_wake_key(k) => WAKE_PENDING.store(false, Ordering::Release),
            _ => {}
        }
        Some(ev)
    }
}

/// SIGTERM (systemd stop), SIGINT y SIGHUP se convierten en `AppEvent::Shutdown`
/// para que el bucle salga por el camino normal (restaurar terminal, brillo y consola).
#[cfg(unix)]
fn spawn_signal_listener(tx: mpsc::UnboundedSender<AppEvent>) {
    use tokio::signal::unix::{signal, SignalKind};
    tokio::spawn(async move {
        let (Ok(mut term), Ok(mut int), Ok(mut hup)) = (
            signal(SignalKind::terminate()),
            signal(SignalKind::interrupt()),
            signal(SignalKind::hangup()),
        ) else {
            return;
        };
        loop {
            let name = tokio::select! {
                _ = term.recv() => "SIGTERM",
                _ = int.recv() => "SIGINT",
                _ = hup.recv() => "SIGHUP",
            };
            if tx.send(AppEvent::Shutdown(name)).is_err() {
                break;
            }
        }
    });
}

#[cfg(not(unix))]
fn spawn_signal_listener(tx: mpsc::UnboundedSender<AppEvent>) {
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            let _ = tx.send(AppEvent::Shutdown("Ctrl+C"));
        }
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn lag_tracker_reports_max_over_period_and_rolls_window() {
        use std::time::Instant;
        let t0 = Instant::now();
        let p = Duration::from_millis(250);
        let mut l = LagTracker::new();
        l.observe(t0, p);
        l.observe(t0 + Duration::from_millis(250), p);
        l.observe(t0 + Duration::from_millis(1000), p); // 500 ms de retraso
        assert_eq!(l.max_lag(), Duration::from_millis(500));
        l.observe(t0 + Duration::from_secs(11), p); // cierra ventana
        assert!(l.max_lag() >= Duration::from_millis(500));
        l.observe(t0 + Duration::from_secs(22), p);
        l.observe(t0 + Duration::from_millis(22_250), p);
        assert!(l.max_lag() >= Duration::from_secs(10)); // ventana previa publicada
    }

    #[test]
    fn tick_period_depends_on_low_power() {
        assert_eq!(tick_for(false), TICK);
        assert_eq!(tick_for(true), Duration::from_millis(500));
    }

    use super::*;
    use crossterm::event::KeyEvent;
    use std::sync::atomic::AtomicUsize;

    fn key(c: char) -> std::io::Result<CrosstermEvent> {
        Ok(CrosstermEvent::Key(KeyEvent::new(
            KeyCode::Char(c),
            KeyModifiers::NONE,
        )))
    }

    #[test]
    fn backoff_grows_and_is_capped() {
        assert_eq!(input_backoff(1), Duration::from_millis(100));
        assert_eq!(input_backoff(2), Duration::from_millis(200));
        assert_eq!(input_backoff(4), Duration::from_millis(800));
        assert_eq!(input_backoff(30), Duration::from_secs(5));
    }

    #[tokio::test(start_paused = true)]
    async fn keyboard_reader_recovers_after_an_error() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let (_pause_tx, pause_rx) = watch::channel(false);
        let (idle_tx, _idle_rx) = watch::channel(false);
        let calls = Arc::new(AtomicUsize::new(0));
        let c = calls.clone();
        tokio::spawn(keyboard_reader(tx, pause_rx, idle_tx, move || {
            let n = c.fetch_add(1, Ordering::SeqCst);
            let items = if n == 0 {
                // Primer flujo: un error de E/S (el viejo lector moría aquí)
                vec![Err(std::io::Error::other("EIO"))]
            } else {
                vec![key('a')]
            };
            // Después de los ítems el flujo queda abierto sin eventos
            futures::stream::iter(items).chain(futures::stream::pending())
        }));
        assert!(matches!(rx.recv().await, Some(AppEvent::InputError(m)) if m.contains("EIO")));
        assert!(matches!(rx.recv().await, Some(AppEvent::InputRecovered)));
        assert!(matches!(rx.recv().await, Some(AppEvent::Key(k)) if k.code == KeyCode::Char('a')));
        assert_eq!(calls.load(Ordering::SeqCst), 2, "se recreó el flujo");
    }

    #[tokio::test(start_paused = true)]
    async fn pause_drops_the_stream_and_resume_recreates_it() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let (pause_tx, pause_rx) = watch::channel(false);
        let (idle_tx, idle_rx) = watch::channel(false);
        let handle = InputHandle {
            paused: Arc::new(pause_tx),
            idle: idle_rx,
        };
        let calls = Arc::new(AtomicUsize::new(0));
        let c = calls.clone();
        tokio::spawn(keyboard_reader(tx, pause_rx, idle_tx, move || {
            let n = c.fetch_add(1, Ordering::SeqCst);
            let ch = if n == 0 { 'x' } else { 'y' };
            futures::stream::iter(vec![key(ch)]).chain(futures::stream::pending())
        }));
        assert!(matches!(rx.recv().await, Some(AppEvent::Key(k)) if k.code == KeyCode::Char('x')));
        handle.pause();
        assert!(handle.is_paused());
        handle.wait_paused().await;
        tokio::time::sleep(Duration::from_secs(10)).await;
        assert!(rx.try_recv().is_err(), "en pausa no llega nada");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        handle.resume();
        assert!(matches!(rx.recv().await, Some(AppEvent::Key(k)) if k.code == KeyCode::Char('y')));
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test(start_paused = true)]
    async fn ticks_are_coalesced_while_the_loop_is_busy() {
        let mut ev = EventHandler::without_input();
        // El bucle "se cuelga" 5 s: se encola un solo tick, no 20
        tokio::time::sleep(Duration::from_secs(5)).await;
        let mut ticks = 0;
        while let Ok(e) = ev.rx.try_recv() {
            if matches!(e, AppEvent::Tick) {
                ticks += 1;
            }
        }
        assert_eq!(ticks, 1);
    }
}
