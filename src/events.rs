//! Kiosk event bus: keyboard, redraw tick, collector results (collectors run as
//! background tasks, see `runtime`) and signals.
//!
//! Every producer is bounded even though the channel is not:
//! - the tick and the wake-up (`request_redraw`) are coalesced with a "pending"
//!   flag that the loop clears on receipt (never more than one queued);
//! - each collector has its own "unapplied result" flag (`runtime`), so at most
//!   one result per collector is waiting;
//! - the keyboard is driven by a human.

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

/// Redraw / idle tick period.
pub const TICK: Duration = Duration::from_millis(250);

/// Collectors that run in the background.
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

/// A collector result, ready to apply to the state.
#[derive(Debug)]
pub enum DataUpdate {
    System(Box<SystemMetrics>),
    Network(Box<NetworkMetrics>),
    Disks(Vec<DiskMetrics>),
    /// Data and, if the refresh failed, the warning (goes to the warning log)
    Weather(Box<WeatherData>, Option<String>),
    Calendar(Box<CalendarData>),
    RemoteNodes(Vec<RemoteNodeMetrics>),
    /// Addons: data, registered views and new warnings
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
    /// Text pasted at once (bracketed paste), not delivered as individual keys
    Paste(String),
    Tick,
    Resize(u16, u16),
    /// A collector result. `generation` identifies the collector set that produced
    /// it: after a config reload, results from the old set are discarded.
    Data {
        generation: u64,
        update: DataUpdate,
    },
    /// The keyboard reader failed and is retrying
    InputError(String),
    /// The keyboard reader is reading events again after a failure
    InputRecovered,
    /// SIGTERM / SIGINT / SIGHUP: exit, restoring console and brightness
    Shutdown(&'static str),
}

/// Channel that lets background tasks (action responses, assistant questions)
/// request a redraw without touching the main loop.
static WAKE_TX: Mutex<Option<mpsc::UnboundedSender<AppEvent>>> = Mutex::new(None);
/// A wake-up is queued but not processed yet (wake-ups are coalesced)
static WAKE_PENDING: AtomicBool = AtomicBool::new(false);

/// Synthetic key no terminal generates (Null with every modifier).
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

/// Asks the main loop to process pending results and redraw.
/// Does nothing if the event bus does not exist yet (tests). If a wake-up is
/// already queued, no other is queued.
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

// ------------------------------------------------------------------ keyboard

/// Keyboard reader control.
///
/// `pause()` releases the terminal: the reader stops reading and **drops** its
/// `EventStream` (crossterm stops consuming stdin). `resume()` creates a new one
/// and reads again. Meant for handing the screen to a view addon: the core
/// pauses the reader, leaves the alternate screen / raw mode, lets the external
/// program use the TTY, and on return resumes and redraws. The change applies
/// asynchronously (as soon as the reader task wakes up, within microseconds);
/// callers that need a guarantee that it no longer reads can await
/// [`InputHandle::wait_paused`].
#[derive(Clone)]
pub struct InputHandle {
    paused: Arc<watch::Sender<bool>>,
    /// The reader confirms here that it released (true) or retook (false) the terminal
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

    /// Waits until the reader has dropped its `EventStream` after `pause()`.
    pub async fn wait_paused(&self) {
        let mut idle = self.idle.clone();
        let _ = idle.wait_for(|v| *v).await;
    }
}

/// Delay before retry `n` (1, 2, ...): 100 ms, 200 ms, ... up to 5 s.
pub fn input_backoff(attempt: u32) -> Duration {
    let ms = 100u64.saturating_mul(1u64 << attempt.saturating_sub(1).min(16));
    Duration::from_millis(ms.min(5_000))
}

fn map_terminal_event(event: CrosstermEvent) -> Option<AppEvent> {
    // Presses only: with the extended keyboard protocol a key also produces
    // release events, and it must not act twice.
    match event {
        CrosstermEvent::Key(key) if key.kind != KeyEventKind::Release => Some(AppEvent::Key(key)),
        CrosstermEvent::Paste(text) => Some(AppEvent::Paste(text)),
        CrosstermEvent::Resize(w, h) => Some(AppEvent::Resize(w, h)),
        _ => None,
    }
}

/// Keyboard reader that survives errors: if the stream yields an error or
/// ends, it reports it (`InputError`), backs off and creates a new one with
/// `make_stream`. Honours pause/resume (see [`InputHandle`]).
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
        // While paused, keep no stream open until resumed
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
                    None => break Some("terminal event stream closed".to_string()),
                }
            }
        };
        drop(stream);

        if let Some(msg) = failure {
            failures = failures.saturating_add(1);
            let text = format!("keyboard: {msg} (retry {failures})");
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

/// Tick period for the profile: 500 ms with `ui.low_power`, otherwise [`TICK`].
pub fn tick_for(low_power: bool) -> Duration {
    if low_power {
        Duration::from_millis(500)
    } else {
        TICK
    }
}

/// Maximum event-loop lag over a window: how late a tick arrives beyond its
/// period. The window rolls over in `WINDOW`-sized blocks.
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

    /// Records a tick received at `now` with expected period `period`.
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

    /// Maximum of the last closed window, or of the current one if larger.
    pub fn max_lag(&self) -> Duration {
        self.published.max(self.current_max)
    }
}

impl EventHandler {
    /// Full bus: terminal keyboard reader, tick and signals (unix).
    /// No `Default` on purpose: it spawns tasks and takes over the terminal.
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self::with_tick(TICK)
    }

    /// Like [`EventHandler::new`] with a different tick period (`low_power` profile).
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

    /// Bus without keyboard or signals (tests inject events through `sender`).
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
                // Do not queue a tick while the loop has not processed the previous one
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

    /// Tick period of this bus.
    pub fn tick_period(&self) -> Duration {
        self.tick
    }

    pub fn sender(&self) -> mpsc::UnboundedSender<AppEvent> {
        self.tx.clone()
    }

    /// Keyboard reader control (None on the test bus).
    pub fn input(&self) -> Option<&InputHandle> {
        self.input.as_ref()
    }

    pub async fn next(&mut self) -> Option<AppEvent> {
        let ev = self.rx.recv().await?;
        // Clear the coalescing flags as soon as the event leaves the queue
        match &ev {
            AppEvent::Tick => self.tick_pending.store(false, Ordering::Release),
            AppEvent::Key(k) if is_wake_key(k) => WAKE_PENDING.store(false, Ordering::Release),
            _ => {}
        }
        Some(ev)
    }
}

/// SIGTERM (systemd stop), SIGINT and SIGHUP become `AppEvent::Shutdown` so the
/// loop exits through the normal path (restoring terminal, brightness and console).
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
        l.observe(t0 + Duration::from_millis(1000), p); // 500 ms late
        assert_eq!(l.max_lag(), Duration::from_millis(500));
        l.observe(t0 + Duration::from_secs(11), p); // closes the window
        assert!(l.max_lag() >= Duration::from_millis(500));
        l.observe(t0 + Duration::from_secs(22), p);
        l.observe(t0 + Duration::from_millis(22_250), p);
        assert!(l.max_lag() >= Duration::from_secs(10)); // previous window published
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
                // First stream: an I/O error
                vec![Err(std::io::Error::other("EIO"))]
            } else {
                vec![key('a')]
            };
            // After the items the stream stays open with no events
            futures::stream::iter(items).chain(futures::stream::pending())
        }));
        assert!(matches!(rx.recv().await, Some(AppEvent::InputError(m)) if m.contains("EIO")));
        assert!(matches!(rx.recv().await, Some(AppEvent::InputRecovered)));
        assert!(matches!(rx.recv().await, Some(AppEvent::Key(k)) if k.code == KeyCode::Char('a')));
        assert_eq!(calls.load(Ordering::SeqCst), 2, "stream was recreated");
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
        assert!(rx.try_recv().is_err(), "nothing arrives while paused");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        handle.resume();
        assert!(matches!(rx.recv().await, Some(AppEvent::Key(k)) if k.code == KeyCode::Char('y')));
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test(start_paused = true)]
    async fn ticks_are_coalesced_while_the_loop_is_busy() {
        let mut ev = EventHandler::without_input();
        // The loop "hangs" for 5 s: a single tick is queued, not 20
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
