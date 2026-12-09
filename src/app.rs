use crate::collectors::{
    AlertEvaluator, AssistantClient, BrightnessManager, ASK_MAX_CHARS, WRITE_DISABLED_MSG,
};
use crate::config::AppConfig;
use crate::events::{self, DataUpdate};
use crate::i18n::I18n;
use crate::models::{
    actionable_items, critical_unacked, is_critical, local_key, ActionItem, Alert, AlertManager,
    AlertSeverity, AssistantState, BrightnessMetrics, CalendarData, DiskMetrics, History, ItemKind,
    NetworkMetrics, SystemMetrics, WeatherData, LOCAL_HISTORY_LEN, REMOTE_HISTORY_LEN,
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::cell::Cell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
use tokio::task::JoinHandle;

/// Window to confirm quitting (`ui.confirm_quit`) or finish an `n`+initial jump
const PREFIX_WINDOW: Duration = Duration::from_secs(5);
/// How long a transient toast lasts (e.g. an acknowledge error)
const TOAST_SECS: u64 = 6;
/// Action keys are ignored for this long after an action (key repeat / bounce)
const ACTION_COOLDOWN: Duration = Duration::from_millis(400);
/// Window for the second press that confirms a task is done
const CONFIRM_WINDOW: Duration = Duration::from_secs(3);
/// In the screensaver, a critical item pins the page for at most this long
pub const CRITICAL_STANDBY_MAX: Duration = Duration::from_secs(30 * 60);
/// The countdown page is hidden if the next event is further away than this
pub const NEXT_EVENT_WINDOW_SECS: i64 = 24 * 3600;

/// Is a pending wait (quit confirmation, `n` prefix) still active?
fn pending(at: Option<Instant>) -> bool {
    at.is_some_and(|u| Instant::now() < u)
}

/// Content of each tab, in display order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Local,
    Remote(usize),
    Nodes,
    Assistant,
}

/// Pages that rotate in the screensaver.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StandbyPage {
    Clock,
    Nodes,
    Assistant,
    NextEvent,
}

/// Short message shown in place of the key bar.
#[derive(Debug, Clone)]
pub struct Toast {
    pub text: String,
    pub is_error: bool,
    pub until: Instant,
}

/// Phase of the OpenClaw question dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AskPhase {
    /// Typing the question
    Input,
    /// Waiting for the answer (one question at a time)
    Waiting,
    /// Showing the answer
    Answer,
    /// The question failed; the reason is in `error`
    Failed,
}

/// Turns remembered by the question dialog
const ASK_MAX_TURNS: usize = 6;

impl AskState {
    /// Prompt with the history as context; trimmed from the oldest end to fit `ASK_MAX_CHARS`.
    fn prompt_with_context(&self, question: &str) -> String {
        if self.history.is_empty() {
            return question.to_string();
        }
        let context: String = self
            .history
            .iter()
            .map(|(q, a)| format!("P: {q}\nR: {a}\n"))
            .collect();
        let last = format!("P: {question}");
        // Question near the limit: not even the prefix fits, send it alone
        if last.chars().count() > ASK_MAX_CHARS {
            return question.to_string();
        }
        let room = ASK_MAX_CHARS.saturating_sub(last.chars().count());
        let skip = context.chars().count().saturating_sub(room);
        let kept: String = context.chars().skip(skip).collect();
        format!("{kept}{last}")
    }
}

/// State of the "Ask OpenClaw" modal.
pub struct AskState {
    pub open: bool,
    pub phase: AskPhase,
    pub input: String,
    /// Last question sent (shown above the answer)
    pub question: String,
    /// Answered turns of the session (question, answer), oldest first
    pub history: Vec<(String, String)>,
    pub answer: String,
    pub error: String,
    /// Answer scroll offset; the view clamps it to the real maximum
    pub scroll: Cell<u16>,
    /// Highlighted suggestion (Up/Down)
    pub preset: Option<usize>,
    pub started: Option<Instant>,
    req_id: u64,
    task: Option<JoinHandle<()>>,
}

impl Default for AskState {
    fn default() -> Self {
        Self {
            open: false,
            phase: AskPhase::Input,
            input: String::new(),
            question: String::new(),
            history: Vec::new(),
            answer: String::new(),
            error: String::new(),
            scroll: Cell::new(0),
            preset: None,
            started: None,
            req_id: 0,
            task: None,
        }
    }
}

/// Assistant feed interaction state (selection, hidden items, toast, question).
#[derive(Default)]
pub struct AssistUi {
    /// Identity of the selected item; survives feed refreshes. Without it (or if the
    /// item is gone) no action key does anything until the selection moves again.
    pub selected_key: Option<String>,
    /// Ids acknowledged locally (hidden right away, before the agent answers) and
    /// `local:` keys of id-less critical items dismissed in this session
    pub hidden: HashSet<String>,
    /// Time of the last action (to ignore action keys briefly)
    pub last_action: Option<Instant>,
    /// Task awaiting a confirming second press, and until when it is valid
    pub confirm: Option<(String, Instant)>,
    /// When each critical item started showing in the current screensaver
    pub critical_seen: HashMap<String, Instant>,
    pub toast: Option<Toast>,
    pub ask: AskState,
    /// Remembered scroll offset of each list (the view adjusts it when drawing)
    pub notif_scroll: Cell<usize>,
    pub task_scroll: Cell<usize>,
}

/// Results of background tasks.
#[derive(Debug)]
enum AssistMsg {
    ActionDone {
        id: String,
        result: Result<(), String>,
    },
    AskDone {
        req: u64,
        result: Result<String, String>,
    },
}

/// Config editor state (the view draws its status lamp from this).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigState {
    Idle,
    /// Save requested: written on the next tick
    Saving,
    /// Written and applied; waiting for the loop to restart the collectors
    Applying,
    /// The new config is in use (since that instant)
    Applied(Instant),
    /// Reloaded from disk (R)
    Reloaded(Instant),
    /// Validation, write or reload error (the text is in the message)
    Failed,
    /// Esc with changes: another Esc before this instant discards them
    ConfirmDiscard(Instant),
    /// Ctrl+R: pressing it again before this instant restarts the process
    ConfirmReexec(Instant),
    /// Restart requested: shows the reloading state until the loop exits
    Reexecuting,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    Dashboard,
    Standby,
    Config,
}

/// Minimum spacing between data-triggered alert evaluations.
const ALERTS_MIN_INTERVAL: Duration = Duration::from_secs(2);

pub struct App {
    pub config: AppConfig,
    pub config_draft: AppConfig,
    pub config_selected_idx: usize,
    pub config_status_message: Option<String>,
    pub config_state: ConfigState,
    /// Notice log panel open (L in Config)
    pub show_notices: bool,
    /// `q`/`Esc` pressed with `ui.confirm_quit`: another `q` before this instant quits
    pub quit_pending: Option<Instant>,
    /// `n` pressed: the next key is the initial of the tab to jump to
    pub jump_pending: Option<Instant>,
    /// Wall view (`w` key): big numbers per node instead of the cards
    pub wall: bool,
    /// Notice history scroll offset (the view clamps it)
    pub history_scroll: Cell<usize>,
    /// Name of the addon view being opened, from its key press until it returns
    /// (`finish_view`). Whoever hands over the terminal can draw an "Opening…"
    /// box with this name just before (see `ui::render`).
    opening_name: Option<String>,
    pending_save: bool,
    pending_reexec: bool,
    pub view_mode: ViewMode,
    pub running: bool,
    pub last_interaction: Instant,
    pub screensaver_timeout: Duration,
    pub active_tab: usize,

    // Collected data
    pub system: SystemMetrics,
    pub disks: Vec<DiskMetrics>,
    pub network: NetworkMetrics,
    pub weather: WeatherData,
    pub calendar: CalendarData,
    pub alert_manager: AlertManager,
    pub brightness: BrightnessMetrics,
    pub brightness_mgr: BrightnessManager,
    pub remote_nodes: Vec<crate::models::RemoteNodeMetrics>,
    pub addons_data: Vec<crate::models::AddonData>,
    /// Registered view addons (key -> hand over the screen)
    pub addon_views: Vec<crate::addons::AddonSpec>,
    /// View requested with its key: the loop launches it (see runtime)
    view_request: Option<crate::addons::AddonSpec>,
    pub assistant: AssistantState,
    pub assist: AssistUi,
    assist_client: Option<AssistantClient>,
    assist_tx: UnboundedSender<AssistMsg>,
    assist_rx: UnboundedReceiver<AssistMsg>,

    // Short in-memory history for sparklines
    pub cpu_history: History,
    pub ram_history: History,
    pub remote_cpu_history: HashMap<String, History>,

    // Help overlay (? key) and when the screensaver was entered
    pub show_help: bool,
    pub standby_since: Instant,

    // Anti-burn-in shift offset (for always-on screens)
    pub burnin_offset_x: u16,
    pub burnin_offset_y: u16,
    pub last_burnin_shift: Instant,

    // ------------------------------------------------ runtime (reload, notices)
    /// Path of config.yaml (from `--config`): saved to and reloaded from here
    pub config_path: PathBuf,
    /// config.yaml failed to parse at startup or reload: shown as a persistent
    /// alert, and saving is blocked so the file is not overwritten
    pub config_load_error: Option<String>,
    /// Last keyboard reader failure (while retrying)
    pub input_error: Option<String>,
    /// Recent runtime notices (weather offline, reloads, signals...)
    pub notices: VecDeque<(chrono::DateTime<chrono::Local>, String)>,
    /// The loop must rebuild the collectors from `config` (after applying a config)
    restart_collectors: bool,
    /// The loop must exit to re-exec the binary (Ctrl+R in Config)
    reexec_requested: bool,
    /// Themes (built-in + user) with a resolution cache; reloaded when a config
    /// is applied
    pub themes: crate::ui::theme::ThemeStore,
    /// When the last result of each collector was applied (indexed by
    /// `CollectorKind::index`); `None` = no data yet. The UI uses it for each
    /// card's freshness (fresh/late/stale).
    pub data_at: [Option<Instant>; events::CollectorKind::COUNT],
    /// Last alert evaluation (apply_update spaces them >= 2 s apart)
    alerts_eval_at: Option<Instant>,
}

/// Notices kept in memory.
const MAX_NOTICES: usize = 100;

impl App {
    pub fn new(config: AppConfig) -> Self {
        let screensaver_timeout = Duration::from_secs(config.screensaver_timeout_seconds);
        let brightness_mgr = BrightnessManager::new(config.brightness.clone());
        let brightness = brightness_mgr.get_metrics();

        let remote_nodes = config
            .remote_nodes
            .servers
            .iter()
            .map(|s| {
                crate::models::RemoteNodeMetrics::new_offline(
                    s.id.clone(),
                    s.name.clone(),
                    s.address.clone(),
                    s.alert_on_disconnect,
                )
            })
            .collect();

        let assist_client = AssistantClient::new(&config.assistant, &config.remote_nodes);
        let (assist_tx, assist_rx) = unbounded_channel();

        let wall = config.ui.is_wall();
        Self {
            assist_client,
            assist_tx,
            assist_rx,
            assist: AssistUi::default(),
            config: config.clone(),
            config_draft: config,
            config_selected_idx: 0,
            config_status_message: None,
            config_state: ConfigState::Idle,
            show_notices: false,
            quit_pending: None,
            jump_pending: None,
            wall,
            history_scroll: Cell::new(0),
            opening_name: None,
            pending_save: false,
            pending_reexec: false,
            view_mode: ViewMode::Dashboard,
            running: true,
            last_interaction: Instant::now(),
            screensaver_timeout,
            active_tab: 0,
            system: SystemMetrics::default(),
            disks: Vec::new(),
            network: NetworkMetrics::new(),
            weather: WeatherData::default(),
            calendar: CalendarData::default(),
            alert_manager: AlertManager::new(),
            brightness,
            brightness_mgr,
            remote_nodes,
            addons_data: Vec::new(),
            addon_views: Vec::new(),
            view_request: None,
            assistant: AssistantState::default(),
            cpu_history: History::new(LOCAL_HISTORY_LEN),
            ram_history: History::new(LOCAL_HISTORY_LEN),
            remote_cpu_history: HashMap::new(),
            show_help: false,
            standby_since: Instant::now(),
            burnin_offset_x: 0,
            burnin_offset_y: 0,
            last_burnin_shift: Instant::now(),
            config_path: PathBuf::from("config.yaml"),
            config_load_error: None,
            input_error: None,
            notices: VecDeque::new(),
            restart_collectors: false,
            reexec_requested: false,
            themes: crate::ui::theme::ThemeStore::default(),
            data_at: [None; events::CollectorKind::COUNT],
            alerts_eval_at: None,
        }
    }

    // ---------------------------------------------------------------- runtime

    /// Applies a collector result and re-evaluates alerts when relevant.
    pub fn apply_update(&mut self, update: DataUpdate) {
        self.data_at[update.kind().index()] = Some(Instant::now());
        let alerts = match update {
            DataUpdate::System(m) => {
                self.system = *m;
                self.record_system_sample();
                true
            }
            DataUpdate::Network(n) => {
                self.network = *n;
                true
            }
            DataUpdate::Disks(d) => {
                self.disks = d;
                true
            }
            DataUpdate::Weather(w, notice) => {
                self.weather = *w;
                if let Some(n) = notice {
                    self.log_notice_once(n);
                }
                false
            }
            DataUpdate::Calendar(c) => {
                self.calendar = *c;
                false
            }
            DataUpdate::RemoteNodes(nodes) => {
                self.remote_nodes = nodes;
                self.record_remote_samples();
                true
            }
            DataUpdate::Addons(snap) => {
                let snap = *snap;
                for n in snap.notices {
                    self.log_notice(format!("addons: {n}"));
                }
                // Ignore the result if addons were disabled while it was running
                if self.config.addons.enabled {
                    self.addons_data = snap.data;
                    self.addon_views = snap.views;
                } else {
                    self.addons_data.clear();
                    self.addon_views.clear();
                }
                true
            }
            DataUpdate::Assistant(s) => {
                self.assistant = *s;
                false
            }
        };
        // Evaluating alerts on every result (several per second) is expensive on
        // modest CPUs, so evaluations are spaced >= 2 s apart. The kiosk's own state
        // changes call `reevaluate_alerts` directly, without waiting.
        if alerts
            && self
                .alerts_eval_at
                .is_none_or(|t| t.elapsed() >= ALERTS_MIN_INTERVAL)
        {
            self.reevaluate_alerts();
        }
    }

    /// The single alert evaluation: metric alerts plus the kiosk's own
    /// (invalid config, keyboard down).
    pub fn reevaluate_alerts(&mut self) {
        self.alerts_eval_at = Some(Instant::now());
        let mut alerts = AlertEvaluator::evaluate(
            &self.config,
            &self.system,
            &self.disks,
            &self.network,
            &self.remote_nodes,
            &self.addons_data,
        );
        alerts.extend(self.runtime_alerts());
        self.alert_manager.set_alerts(alerts);
    }

    fn runtime_alerts(&self) -> Vec<Alert> {
        let mut out = Vec::new();
        if self.config_load_error.is_none() && self.input_error.is_none() {
            return out; // common case: no I18n construction, no clock read
        }
        let i18n = I18n::new(&self.config.language);
        let now = chrono::Local::now();
        if let Some(e) = &self.config_load_error {
            out.push(Alert {
                id: "runtime_config_invalid".into(),
                title: i18n.alert_config_invalid().into(),
                message: e.clone(),
                severity: AlertSeverity::Critical,
                timestamp: now,
            });
        }
        if let Some(e) = &self.input_error {
            out.push(Alert {
                id: "runtime_input_failed".into(),
                title: i18n.alert_input_failed().into(),
                message: e.clone(),
                severity: AlertSeverity::Warning,
                timestamp: now,
            });
        }
        out
    }

    /// Addon view requested with its key (consumed by the loop).
    pub fn take_view_request(&mut self) -> Option<crate::addons::AddonSpec> {
        self.view_request.take()
    }

    /// Name of the view addon being opened (for the "Opening…" box).
    pub fn opening_view(&self) -> Option<&str> {
        self.opening_name.as_deref()
    }

    /// An addon view returned: on failure, show an error toast and log a notice.
    pub fn finish_view(&mut self, spec: &crate::addons::AddonSpec, result: Result<(), String>) {
        // Time spent in the view counts as activity: do not jump to the screensaver
        self.last_interaction = Instant::now();
        self.opening_name = None;
        if let Err(e) = result {
            let msg = format!("{}: {e}", spec.name);
            self.log_notice(format!("view addon {msg}"));
            self.set_toast(msg, true);
        }
    }

    /// Records a runtime notice in memory and, if `log_file` is set, appends it to
    /// that file (in the background). Never writes to the terminal.
    pub fn log_notice(&mut self, msg: String) {
        let now = chrono::Local::now();
        if let Some(path) = self.config.log_file.clone().filter(|p| !p.is_empty()) {
            let line = format!("{} {msg}\n", now.format("%Y-%m-%d %H:%M:%S"));
            let write = move || {
                use std::io::Write;
                if let Ok(mut f) = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&path)
                {
                    let _ = f.write_all(line.as_bytes());
                }
            };
            match tokio::runtime::Handle::try_current() {
                Ok(h) => {
                    h.spawn_blocking(write);
                }
                Err(_) => write(),
            }
        }
        self.notices.push_back((now, msg));
        while self.notices.len() > MAX_NOTICES {
            self.notices.pop_front();
        }
    }

    /// Like `log_notice` but skips an immediate repeat (e.g. weather offline every 30 min).
    fn log_notice_once(&mut self, msg: String) {
        if self.notices.back().is_some_and(|(_, m)| *m == msg) {
            return;
        }
        self.log_notice(msg);
    }

    /// The keyboard reader failed (and is retrying): show a visible warning.
    pub fn report_input_error(&mut self, msg: String) {
        let first = self.input_error.is_none();
        self.set_toast(msg.clone(), true);
        self.input_error = Some(msg.clone());
        if first {
            self.log_notice(msg);
            self.reevaluate_alerts();
        }
    }

    pub fn clear_input_error(&mut self) {
        if self.input_error.take().is_some() {
            self.log_notice("keyboard: reader recovered".into());
            self.reevaluate_alerts();
        }
    }

    /// config.yaml failed to parse at startup: persistent alert + saving blocked.
    pub fn set_config_load_error(&mut self, err: String) {
        self.log_notice(format!("invalid config: {err}"));
        self.set_toast_for(
            format!(
                "{}: {err}",
                I18n::new(&self.config.language).alert_config_invalid()
            ),
            true,
            Duration::from_secs(30),
        );
        self.config_load_error = Some(err);
        self.reevaluate_alerts();
    }

    /// Applies a full configuration without restarting the process: everything
    /// that depends on it is rebuilt here and the loop restarts the collectors
    /// (intervals, nodes, weather, addons, feed...). Theme, language, icons and
    /// other UI options are read from `config` on every frame.
    pub fn apply_config(&mut self, new: AppConfig) {
        let old = std::mem::replace(&mut self.config, new);
        let cfg = self.config.clone();
        self.config_draft = cfg.clone();
        self.screensaver_timeout = Duration::from_secs(cfg.screensaver_timeout_seconds);

        // Brightness: recreate the manager only if its section changed
        if !same(&old.brightness, &cfg.brightness) {
            self.brightness_mgr = BrightnessManager::new(cfg.brightness.clone());
            if self.view_mode == ViewMode::Standby {
                self.brightness_mgr.set_dimmed(true);
            }
            self.brightness = self.brightness_mgr.get_metrics();
        }

        // Assistant: new client; if the node changed, the old feed is invalid
        self.assist_client = AssistantClient::new(&cfg.assistant, &cfg.remote_nodes);
        if !cfg.assistant.enabled
            || old.assistant.node_id != cfg.assistant.node_id
            || old.assistant.enabled != cfg.assistant.enabled
        {
            self.assistant = AssistantState::default();
            self.assist.hidden.clear();
            self.assist.selected_key = None;
        }

        // Nodes: keep data for the ones that remain, add the new ones
        self.remote_nodes = if cfg.remote_nodes.enabled {
            cfg.remote_nodes
                .servers
                .iter()
                .map(|s| match self.remote_nodes.iter().find(|n| n.id == s.id) {
                    Some(prev) => {
                        let mut n = prev.clone();
                        n.name = s.name.clone();
                        n.address = s.address.clone();
                        n.alert_on_disconnect = s.alert_on_disconnect;
                        n
                    }
                    None => crate::models::RemoteNodeMetrics::new_offline(
                        s.id.clone(),
                        s.name.clone(),
                        s.address.clone(),
                        s.alert_on_disconnect,
                    ),
                })
                .collect()
        } else {
            Vec::new()
        };
        let ids: HashSet<&str> = self.remote_nodes.iter().map(|n| n.id.as_str()).collect();
        self.remote_cpu_history
            .retain(|id, _| ids.contains(id.as_str()));

        if !cfg.addons.enabled {
            self.addons_data.clear();
            self.addon_views.clear();
        }
        if !cfg.weather.enabled {
            self.weather = WeatherData::default();
        }
        if !same(&old.storage.mounts, &cfg.storage.mounts) {
            // Old mounts must not stay on screen until the next reading
            let paths: HashSet<&str> = cfg.storage.mounts.iter().map(|m| m.path.as_str()).collect();
            self.disks
                .retain(|d| paths.contains(d.mount_point.as_str()));
        }
        self.clamp_active_tab();
        self.reevaluate_alerts();
        self.reload_themes();
        self.restart_collectors = true;
    }

    /// Age of a collector's last data and its configured interval.
    pub fn data_age(&self, kind: events::CollectorKind) -> (Option<Duration>, Duration) {
        let iv = crate::runtime::Intervals::from_config(&self.config);
        let interval = match kind {
            events::CollectorKind::System => iv.system,
            events::CollectorKind::Network => iv.network,
            events::CollectorKind::Disks => iv.disks,
            events::CollectorKind::Weather => iv.weather,
            events::CollectorKind::Calendar => iv.calendar,
            events::CollectorKind::RemoteNodes => iv.remote_nodes,
            events::CollectorKind::Addons => iv.addons,
            events::CollectorKind::Assistant => iv.assistant,
        };
        (self.data_at[kind.index()].map(|t| t.elapsed()), interval)
    }

    /// User themes folder: `ui.themes_dir` or `themes/` next to config.yaml.
    pub fn themes_dir(&self) -> PathBuf {
        match self
            .config
            .ui
            .themes_dir
            .as_deref()
            .filter(|d| !d.trim().is_empty())
        {
            Some(d) => PathBuf::from(d),
            None => self
                .config_path
                .parent()
                .map_or_else(|| PathBuf::from("themes"), |p| p.join("themes")),
        }
    }

    /// Current theme registry (loaded on first use).
    pub fn theme_registry(&self) -> std::sync::Arc<crate::ui::theme::ThemeRegistry> {
        self.themes.get(|| Some(self.themes_dir()))
    }

    /// Re-reads the user themes and logs their warnings (and a missing-theme
    /// warning) to the notice log.
    pub fn reload_themes(&mut self) {
        self.themes.invalidate();
        let reg = self.theme_registry();
        for w in &reg.warnings {
            self.log_notice_once(format!("themes: {w}"));
        }
        if !reg.contains(&self.config.theme) {
            let msg = I18n::new(&self.config.language).theme_missing(&self.config.theme);
            self.log_notice_once(msg);
        }
    }

    /// Full reload: re-reads config.yaml from disk and applies everything. If the
    /// file is invalid the current configuration is kept and the error is shown.
    pub fn hard_reload(&mut self) {
        let path = self.config_path.display().to_string();
        match AppConfig::load(&self.config_path) {
            Ok(cfg) => {
                self.config_load_error = None;
                self.apply_config(cfg);
                let msg = I18n::new(&self.config.language).cfg_reloaded(&path);
                self.log_notice(msg.clone());
                self.set_config_status(ConfigState::Applying, Some(msg));
            }
            Err(e) => {
                let msg = I18n::new(&self.config.language).cfg_reload_error(&e.message);
                self.log_notice(msg.clone());
                self.set_config_status(ConfigState::Failed, Some(msg));
                self.config_load_error = Some(e.to_string());
                self.reevaluate_alerts();
            }
        }
    }

    /// Last resort: re-exec the binary with the same arguments.
    pub fn request_reexec(&mut self) {
        if cfg!(unix) {
            self.log_notice("process restart requested from Config".into());
            self.reexec_requested = true;
        } else {
            self.config_status_message = Some(
                I18n::new(&self.config.language)
                    .cfg_reexec_unsupported()
                    .into(),
            );
        }
    }

    /// The loop consumes the request to rebuild collectors.
    pub fn take_collectors_restart(&mut self) -> bool {
        let restart = std::mem::take(&mut self.restart_collectors);
        // The loop restarts the collectors with the new config: only now is it
        // fully in use -> APPLIED
        if restart && self.config_state == ConfigState::Applying {
            self.config_state = ConfigState::Applied(Instant::now());
            let text = I18n::new(&self.config.language)
                .cfg_toast_applied()
                .to_string();
            self.set_toast(text, false);
        }
        restart
    }

    pub fn take_reexec_request(&mut self) -> bool {
        std::mem::take(&mut self.reexec_requested)
    }

    fn clamp_active_tab(&mut self) {
        let total = self.total_tabs();
        if self.active_tab >= total {
            self.active_tab = total.saturating_sub(1);
        }
    }

    /// Tab list: Local, one remote node per server, the Nodes grid (if there are
    /// remote nodes) and the Assistant (if enabled).
    pub fn tabs(&self) -> Vec<Tab> {
        let mut tabs = vec![Tab::Local];
        tabs.extend((0..self.remote_nodes.len()).map(Tab::Remote));
        if !self.remote_nodes.is_empty() {
            tabs.push(Tab::Nodes);
        }
        if self.config.assistant.enabled {
            tabs.push(Tab::Assistant);
        }
        tabs
    }

    /// Same as `tabs().len()` without building the vector (queried several times
    /// per frame and per key).
    pub fn total_tabs(&self) -> usize {
        let n = self.remote_nodes.len();
        1 + n + usize::from(n > 0) + usize::from(self.config.assistant.enabled)
    }

    /// Same as `tabs()[active_tab]` (or Local), without building the vector.
    pub fn current_tab(&self) -> Tab {
        let n = self.remote_nodes.len();
        match self.active_tab {
            0 => Tab::Local,
            i if i <= n => Tab::Remote(i - 1),
            i if n > 0 && i == n + 1 => Tab::Nodes,
            i if self.config.assistant.enabled && i == n + 1 + usize::from(n > 0) => Tab::Assistant,
            _ => Tab::Local,
        }
    }

    /// Stores a local CPU/RAM sample for the sparklines.
    pub fn record_system_sample(&mut self) {
        self.cpu_history.push(self.system.cpu_global_usage);
        self.ram_history.push(self.system.ram_used_percent);
    }

    /// Stores the CPU of each online remote node.
    pub fn record_remote_samples(&mut self) {
        for node in &self.remote_nodes {
            if node.is_online {
                self.remote_cpu_history
                    .entry(node.id.clone())
                    .or_insert_with(|| History::new(REMOTE_HISTORY_LEN))
                    .push(node.cpu_percent());
            }
        }
    }

    /// Screensaver page to show right now.
    pub fn standby_page(&self) -> StandbyPage {
        let mut pages = vec![StandbyPage::Clock];
        if !self.remote_nodes.is_empty() {
            pages.push(StandbyPage::Nodes);
        }
        if self.config.assistant.enabled && self.assistant.feed.is_some() {
            pages.push(StandbyPage::Assistant);
            if self.next_event_soon().is_some() {
                pages.push(StandbyPage::NextEvent);
            }
        }
        // An unacknowledged critical item overrides the rotation and keeps its detail
        // on screen (at most 30 min per item; then the screensaver rotates normally)
        if self.critical_locks_standby() {
            return StandbyPage::Assistant;
        }
        let rotate = self.config.ui.standby_rotate_seconds;
        if rotate == 0 || pages.len() == 1 {
            return StandbyPage::Clock;
        }
        let slot = self.standby_since.elapsed().as_secs() / rotate;
        pages[(slot as usize) % pages.len()]
    }

    /// Next timed event within the next 24 h: (start, title).
    pub fn next_event_soon(&self) -> Option<(chrono::DateTime<chrono::Local>, String)> {
        let now = chrono::Local::now();
        let feed = self.assistant.feed.as_ref()?;
        let (when, ev) = feed.next_event(now)?;
        ((when - now).num_seconds() <= NEXT_EVENT_WINDOW_SECS).then(|| (when, ev.title.clone()))
    }

    // ---------------------------------------------------------------- assistant

    /// Selectable items (notifications and tasks) in drawing order.
    pub fn visible_items(&self) -> Vec<ActionItem> {
        match &self.assistant.feed {
            Some(feed) => actionable_items(feed, &self.assist.hidden),
            None => Vec::new(),
        }
    }

    /// Index of the highlighted item within `items` (None if nothing is selected).
    pub fn selected_index(&self, items: &[ActionItem]) -> Option<usize> {
        let key = self.assist.selected_key.as_ref()?;
        items.iter().position(|i| &i.key == key)
    }

    pub fn selected_item(&self) -> Option<ActionItem> {
        let items = self.visible_items();
        self.selected_index(&items).map(|i| items[i].clone())
    }

    pub fn move_selection(&mut self, delta: isize) {
        let items = self.visible_items();
        if items.is_empty() {
            return;
        }
        // Moving cancels a pending confirmation
        self.assist.confirm = None;
        // With no current selection, the first press selects the first item
        let next = match self.selected_index(&items) {
            Some(cur) => (cur as isize + delta).clamp(0, items.len() as isize - 1) as usize,
            None => 0,
        };
        self.assist.selected_key = Some(items[next].key.clone());
    }

    /// Stable key of a critical item: its id or, without one, the local key (title + time).
    fn critical_key(n: &crate::models::FeedNotification) -> String {
        n.id.clone().unwrap_or_else(|| local_key(n))
    }

    /// An unacknowledged critical item should still pin the screensaver: each item
    /// pins it for at most `CRITICAL_STANDBY_MAX`; then the rotation resumes.
    pub fn critical_locks_standby(&self) -> bool {
        let Some(feed) = self.assistant.feed.as_ref().filter(|_| self.has_critical()) else {
            return false;
        };
        critical_unacked(feed, &self.assist.hidden)
            .into_iter()
            .any(|n| {
                self.assist
                    .critical_seen
                    .get(&Self::critical_key(n))
                    .is_none_or(|t| t.elapsed() < CRITICAL_STANDBY_MAX)
            })
    }

    /// In the screensaver, once the critical pin has expired only a small indicator remains.
    pub fn critical_compact(&self) -> bool {
        self.view_mode == ViewMode::Standby && self.has_critical() && !self.critical_locks_standby()
    }

    /// Records since when each critical item has been shown in the screensaver.
    fn track_critical_seen(&mut self) {
        let Some(feed) = &self.assistant.feed else {
            self.assist.critical_seen.clear();
            return;
        };
        let keys: Vec<String> = critical_unacked(feed, &self.assist.hidden)
            .into_iter()
            .map(Self::critical_key)
            .collect();
        self.assist.critical_seen.retain(|k, _| keys.contains(k));
        for k in keys {
            self.assist
                .critical_seen
                .entry(k)
                .or_insert_with(Instant::now);
        }
    }

    /// There is an unacknowledged critical notification (in any view).
    pub fn has_critical(&self) -> bool {
        self.config.assistant.enabled
            && self
                .assistant
                .feed
                .as_ref()
                .is_some_and(|f| !critical_unacked(f, &self.assist.hidden).is_empty())
    }

    fn assistant_tab_index(&self) -> Option<usize> {
        self.tabs().iter().position(|t| *t == Tab::Assistant)
    }

    fn set_toast(&mut self, text: String, is_error: bool) {
        self.set_toast_for(text, is_error, Duration::from_secs(TOAST_SECS));
    }

    fn set_toast_for(&mut self, text: String, is_error: bool, dur: Duration) {
        // Every toast is also kept in the history (L / F2); the toast itself lasts seconds
        self.log_notice_once(text.clone());
        self.assist.toast = Some(Toast {
            text,
            is_error,
            until: Instant::now() + dur,
        });
    }

    /// Acknowledges the highlighted notification / marks the highlighted task done.
    /// `only` restricts the kind (`a` key: notifications only, `x`: tasks only).
    fn activate_selected(&mut self, only: Option<ItemKind>) {
        let now = Instant::now();
        // Nothing acts right after an action (avoids double acknowledges from bounce)
        if self
            .assist
            .last_action
            .is_some_and(|t| now.saturating_duration_since(t) < ACTION_COOLDOWN)
        {
            return;
        }
        // With no current selection nothing acts until the user moves with Up/Down
        let Some(item) = self.selected_item() else {
            return;
        };
        if only.is_some_and(|k| k != item.kind) {
            return;
        }
        let i18n = I18n::new(&self.config.language);
        let Some(id) = item.id.clone() else {
            // An id-less critical item cannot be acknowledged on the agent: dismiss it locally
            let local = self
                .assistant
                .feed
                .as_ref()
                .and_then(|f| f.notifications.get(item.feed_idx))
                .filter(|n| item.kind == ItemKind::Notification && is_critical(&n.severity))
                .map(local_key);
            match local {
                Some(key) => {
                    self.assist.hidden.insert(key);
                    self.assist.selected_key = None;
                    self.assist.last_action = Some(now);
                    self.set_toast(i18n.critical_dismissed_local().to_string(), false);
                }
                None => self.set_toast(i18n.action_no_id().to_string(), true),
            }
            return;
        };
        // Without a write token the kiosk is read-only: nothing is sent
        if self.assist_client.as_ref().is_some_and(|c| !c.can_write()) {
            self.set_toast(WRITE_DISABLED_MSG.to_string(), true);
            return;
        }
        let (action, kind) = match item.kind {
            ItemKind::Notification => ("ack", "notification"),
            ItemKind::Task => ("done", "task"),
        };
        // Marking a task done requires a second press within the window
        if item.kind == ItemKind::Task {
            let confirmed = self
                .assist
                .confirm
                .as_ref()
                .is_some_and(|(k, until)| *k == item.key && now < *until);
            if !confirmed {
                self.assist.confirm = Some((item.key.clone(), now + CONFIRM_WINDOW));
                self.set_toast_for(i18n.confirm_done().to_string(), false, CONFIRM_WINDOW);
                return;
            }
        }
        self.assist.confirm = None;
        // Optimistic: hide it now; it reappears if the agent call fails
        self.assist.hidden.insert(id.clone());
        self.assist.selected_key = None;
        self.assist.last_action = Some(now);

        let tx = self.assist_tx.clone();
        let fail = |tx: &UnboundedSender<AssistMsg>, id: String, msg: &str| {
            let _ = tx.send(AssistMsg::ActionDone {
                id,
                result: Err(msg.to_string()),
            });
        };
        match (&self.assist_client, tokio::runtime::Handle::try_current()) {
            (Some(client), Ok(handle)) => {
                let client = client.clone();
                handle.spawn(async move {
                    let result = client.post_action(action, kind, &id).await;
                    let _ = tx.send(AssistMsg::ActionDone { id, result });
                    events::request_redraw();
                });
            }
            (None, _) => fail(&tx, id, "Assistant has no node configured"),
            (_, Err(_)) => fail(&tx, id, "No async runtime"),
        }
    }

    /// Applies background task results and clears expired state.
    pub fn poll_assist(&mut self) {
        while let Ok(msg) = self.assist_rx.try_recv() {
            match msg {
                AssistMsg::ActionDone { id, result } => {
                    if let Err(e) = result {
                        self.assist.hidden.remove(&id);
                        let text = I18n::new(&self.config.language).action_failed(&e);
                        self.set_toast(text, true);
                    }
                }
                AssistMsg::AskDone { req, result } => {
                    let ask = &mut self.assist.ask;
                    if req == ask.req_id && ask.phase == AskPhase::Waiting {
                        ask.task = None;
                        match result {
                            Ok(answer) => {
                                let question = ask.question.clone();
                                ask.history.push((question, answer.clone()));
                                ask.answer = answer;
                                if ask.history.len() > ASK_MAX_TURNS {
                                    ask.history.remove(0);
                                }
                                ask.scroll.set(0);
                                ask.phase = AskPhase::Answer;
                            }
                            Err(e) => {
                                ask.error = e;
                                ask.phase = AskPhase::Failed;
                            }
                        }
                    }
                }
            }
        }
        // Hidden items the feed no longer carries were already processed by the agent
        if let Some(feed) = &self.assistant.feed {
            let live: HashSet<&str> = feed
                .notifications
                .iter()
                .filter_map(|n| n.id.as_deref())
                .chain(feed.tasks.iter().filter_map(|t| t.id.as_deref()))
                .collect();
            let live_local: HashSet<String> = feed
                .notifications
                .iter()
                .filter(|n| n.id.is_none())
                .map(local_key)
                .collect();
            self.assist
                .hidden
                .retain(|id| live.contains(id.as_str()) || live_local.contains(id));
        }
        if self
            .assist
            .toast
            .as_ref()
            .is_some_and(|t| t.until <= Instant::now())
        {
            self.assist.toast = None;
        }
        if self
            .assist
            .confirm
            .as_ref()
            .is_some_and(|(_, until)| *until <= Instant::now())
        {
            self.assist.confirm = None;
        }
    }

    pub fn open_ask(&mut self) {
        let ask = &mut self.assist.ask;
        ask.open = true;
        if ask.phase != AskPhase::Waiting {
            ask.phase = AskPhase::Input;
        }
    }

    fn close_ask(&mut self) {
        let ask = &mut self.assist.ask;
        if ask.phase == AskPhase::Waiting {
            // Cancel the wait: a late answer is ignored
            if let Some(task) = ask.task.take() {
                task.abort();
            }
            ask.req_id += 1;
        }
        ask.open = false;
        ask.phase = AskPhase::Input;
    }

    fn send_ask(&mut self) {
        let prompt: String = self
            .assist
            .ask
            .input
            .trim()
            .chars()
            .take(ASK_MAX_CHARS)
            .collect();
        let ask = &mut self.assist.ask;
        if prompt.is_empty() || ask.phase == AskPhase::Waiting {
            return;
        }
        ask.req_id += 1;
        let req = ask.req_id;
        ask.question = prompt.clone();
        let prompt = ask.prompt_with_context(&prompt);
        ask.phase = AskPhase::Waiting;
        ask.started = Some(Instant::now());
        ask.preset = None;

        let tx = self.assist_tx.clone();
        match (&self.assist_client, tokio::runtime::Handle::try_current()) {
            (Some(client), _) if !client.can_write() => {
                let ask = &mut self.assist.ask;
                ask.error = WRITE_DISABLED_MSG.to_string();
                ask.phase = AskPhase::Failed;
            }
            (Some(client), Ok(handle)) => {
                let client = client.clone();
                self.assist.ask.task = Some(handle.spawn(async move {
                    // While waiting, wake ~4 times per second to animate the indicator
                    let mut fut = Box::pin(async move { client.ask(&prompt).await });
                    let mut tick = tokio::time::interval(Duration::from_millis(250));
                    let result = loop {
                        tokio::select! {
                            r = &mut fut => break r,
                            _ = tick.tick() => events::request_redraw(),
                        }
                    };
                    let _ = tx.send(AssistMsg::AskDone { req, result });
                    events::request_redraw();
                }));
            }
            (None, _) => {
                let ask = &mut self.assist.ask;
                ask.error = "Assistant has no node configured".to_string();
                ask.phase = AskPhase::Failed;
            }
            (_, Err(_)) => {
                let ask = &mut self.assist.ask;
                ask.error = "No async runtime".to_string();
                ask.phase = AskPhase::Failed;
            }
        }
    }

    fn fill_preset(&mut self, idx: usize) {
        let presets = I18n::new(&self.config.language).ask_presets();
        if let Some(p) = presets.get(idx) {
            self.assist.ask.input = (*p).to_string();
            self.assist.ask.preset = Some(idx);
        }
    }

    /// Pasted text (bracketed paste). Only used while the question box is open and
    /// in input mode: inserted without sending; ignored otherwise.
    pub fn handle_paste(&mut self, text: &str) {
        let ask = &mut self.assist.ask;
        if !ask.open || ask.phase != AskPhase::Input || self.view_mode != ViewMode::Dashboard {
            return;
        }
        self.last_interaction = Instant::now();
        if paste_into(&mut ask.input, text, ASK_MAX_CHARS) {
            ask.preset = None;
        }
    }

    /// Keys while the question box is open: everything goes to the modal, nothing is global.
    fn handle_ask_key(&mut self, key: KeyEvent) {
        // F1 is help everywhere; while it is open, any key closes it
        if self.show_help {
            self.show_help = false;
            return;
        }
        if key.code == KeyCode::F(1) {
            self.show_help = true;
            return;
        }
        let n_presets = I18n::new(&self.config.language).ask_presets().len();
        match self.assist.ask.phase {
            AskPhase::Input => match key.code {
                KeyCode::Esc => self.close_ask(),
                KeyCode::Enter => self.send_ask(),
                KeyCode::Backspace => {
                    self.assist.ask.input.pop();
                    self.assist.ask.preset = None;
                }
                // Alt+1..4: send a suggestion directly
                KeyCode::Char(c @ '1'..='4')
                    if key.modifiers.contains(KeyModifiers::ALT)
                        && (c as usize - '0' as usize) <= n_presets =>
                {
                    self.fill_preset(c as usize - '1' as usize);
                    self.send_ask();
                }
                KeyCode::Up => {
                    let cur = self.assist.ask.preset;
                    self.fill_preset(
                        cur.map_or(n_presets - 1, |c| (c + n_presets - 1) % n_presets),
                    );
                }
                KeyCode::Down => {
                    let cur = self.assist.ask.preset;
                    self.fill_preset(cur.map_or(0, |c| (c + 1) % n_presets));
                }
                KeyCode::Char(c)
                    if !c.is_control()
                        && !key
                            .modifiers
                            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
                {
                    if self.assist.ask.input.chars().count() < ASK_MAX_CHARS {
                        self.assist.ask.input.push(c);
                    }
                    self.assist.ask.preset = None;
                }
                _ => {}
            },
            AskPhase::Waiting => {
                if key.code == KeyCode::Esc {
                    self.close_ask();
                }
            }
            AskPhase::Answer => {
                let scroll = &self.assist.ask.scroll;
                match key.code {
                    KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q') => self.close_ask(),
                    KeyCode::Up | KeyCode::Char('k') => scroll.set(scroll.get().saturating_sub(1)),
                    KeyCode::Down | KeyCode::Char('j') => {
                        scroll.set(scroll.get().saturating_add(1))
                    }
                    KeyCode::PageUp => scroll.set(scroll.get().saturating_sub(10)),
                    KeyCode::PageDown | KeyCode::Char(' ') => {
                        scroll.set(scroll.get().saturating_add(10))
                    }
                    KeyCode::Home => scroll.set(0),
                    KeyCode::End => scroll.set(u16::MAX),
                    // Another question
                    KeyCode::Char('p' | '/') => {
                        self.assist.ask.input.clear();
                        self.assist.ask.phase = AskPhase::Input;
                    }
                    _ => {}
                }
            }
            AskPhase::Failed => match key.code {
                KeyCode::Esc => self.close_ask(),
                KeyCode::Enter | KeyCode::Char('p' | '/') => {
                    self.assist.ask.phase = AskPhase::Input;
                }
                _ => {}
            },
        }
    }

    fn enter_standby(&mut self) {
        self.view_mode = ViewMode::Standby;
        self.show_help = false;
        self.show_notices = false;
        self.quit_pending = None;
        self.jump_pending = None;
        self.standby_since = Instant::now();
        self.assist.critical_seen.clear();
        self.brightness_mgr.set_dimmed(true);
        self.brightness = self.brightness_mgr.get_metrics();
    }

    pub fn next_tab(&mut self) {
        let total = self.total_tabs();
        if total > 0 {
            self.active_tab = (self.active_tab + 1) % total;
        }
    }

    pub fn prev_tab(&mut self) {
        let total = self.total_tabs();
        if total > 0 {
            if self.active_tab == 0 {
                self.active_tab = total - 1;
            } else {
                self.active_tab -= 1;
            }
        }
    }

    /// Lowercase initial of each tab, in order, for the `n` + letter jump.
    pub fn tab_initials(&self) -> Vec<char> {
        let i18n = I18n::new(&self.config.language);
        let first = |s: &str| s.chars().next().map_or(' ', |c| c.to_ascii_lowercase());
        self.tabs()
            .iter()
            .map(|t| match t {
                Tab::Local => first(i18n.tab_local()),
                Tab::Remote(i) => self
                    .remote_nodes
                    .get(*i)
                    .map_or(' ', |n| first(n.name.trim())),
                Tab::Nodes => first(i18n.tab_nodes()),
                Tab::Assistant => first(i18n.tab_assistant()),
            })
            .collect()
    }

    /// Jumps to the next tab (after the current one, wrapping) whose initial is `c`;
    /// with repeated initials, pressing it again moves to the next match.
    pub fn jump_to_initial(&mut self, c: char) -> bool {
        let c = c.to_ascii_lowercase();
        let initials = self.tab_initials();
        let n = initials.len();
        for step in 1..=n {
            let idx = (self.active_tab + step) % n;
            if initials[idx] == c {
                self.active_tab = idx;
                return true;
            }
        }
        false
    }

    pub fn set_tab(&mut self, idx: usize) {
        if idx < self.total_tabs() {
            self.active_tab = idx;
        }
    }

    pub fn handle_key_event(&mut self, key: KeyEvent) {
        // Synthetic key from background tasks: only processes results (it is not
        // user activity and does not wake the screensaver).
        if events::is_wake_key(&key) {
            self.poll_assist();
            return;
        }
        self.process_pending();
        // Record the interaction for the idle timer
        self.last_interaction = Instant::now();

        // While the question box is open, it owns the keyboard
        if self.assist.ask.open && self.view_mode == ViewMode::Dashboard {
            self.handle_ask_key(key);
            return;
        }

        match self.view_mode {
            ViewMode::Standby => {
                // With a pending critical item, wake straight into the Assistant
                if self.has_critical() {
                    if let Some(idx) = self.assistant_tab_index() {
                        self.active_tab = idx;
                    }
                }
                // Any key in the screensaver wakes up to the dashboard
                self.view_mode = ViewMode::Dashboard;
                self.brightness_mgr.set_dimmed(false);
                self.brightness = self.brightness_mgr.get_metrics();
            }
            // Quit awaiting confirmation: q confirms, any other key cancels
            ViewMode::Dashboard if pending(self.quit_pending) => {
                self.quit_pending = None;
                if matches!(key.code, KeyCode::Char('q' | 'Q')) {
                    self.running = false;
                }
            }
            // n prefix: the next key is the tab's initial
            ViewMode::Dashboard if pending(self.jump_pending) => {
                self.jump_pending = None;
                if let KeyCode::Char(c) = key.code {
                    self.jump_to_initial(c);
                }
            }
            // Notice history open (L / F2): arrows scroll, any other key closes
            ViewMode::Dashboard if self.show_notices => match key.code {
                KeyCode::Up | KeyCode::Char('k') => self
                    .history_scroll
                    .set(self.history_scroll.get().saturating_sub(1)),
                KeyCode::Down | KeyCode::Char('j') => self
                    .history_scroll
                    .set(self.history_scroll.get().saturating_add(1)),
                KeyCode::PageUp => self
                    .history_scroll
                    .set(self.history_scroll.get().saturating_sub(10)),
                KeyCode::PageDown => self
                    .history_scroll
                    .set(self.history_scroll.get().saturating_add(10)),
                _ => self.show_notices = false,
            },
            // While help is open, any key closes it (without quitting)
            ViewMode::Dashboard if self.show_help => {
                self.show_help = false;
            }
            ViewMode::Dashboard => match key.code {
                // Assistant tab: select, acknowledge and ask
                KeyCode::Up | KeyCode::Char('k') if self.current_tab() == Tab::Assistant => {
                    self.move_selection(-1);
                }
                KeyCode::Down | KeyCode::Char('j') if self.current_tab() == Tab::Assistant => {
                    self.move_selection(1);
                }
                KeyCode::Enter if self.current_tab() == Tab::Assistant => {
                    self.activate_selected(None);
                }
                KeyCode::Char('a') if self.current_tab() == Tab::Assistant => {
                    self.activate_selected(Some(ItemKind::Notification));
                }
                KeyCode::Char('x') if self.current_tab() == Tab::Assistant => {
                    self.activate_selected(Some(ItemKind::Task));
                }
                KeyCode::Char('p' | '/') if self.config.assistant.enabled => {
                    self.open_ask();
                }
                // With a pending confirmation (banner on screen), Esc cancels it without quitting
                KeyCode::Esc
                    if self.current_tab() == Tab::Assistant
                        && self
                            .assist
                            .confirm
                            .as_ref()
                            .is_some_and(|(_, until)| Instant::now() < *until) =>
                {
                    self.assist.confirm = None;
                    self.assist.toast = None;
                }
                KeyCode::Char('?') | KeyCode::F(1) => {
                    self.show_help = true;
                }
                // With `ui.allow_quit: false` (kiosk) q/Esc never quit; with
                // `ui.confirm_quit` (default) they ask for a second q
                KeyCode::Char('q') | KeyCode::Esc if self.config.ui.allow_quit => {
                    if self.config.ui.confirm_quit {
                        self.quit_pending = Some(Instant::now() + PREFIX_WINDOW);
                    } else {
                        self.running = false;
                    }
                }
                // Notice and action history
                KeyCode::Char('L') | KeyCode::F(2) => {
                    self.history_scroll.set(0);
                    self.show_notices = true;
                }
                // Wall view
                KeyCode::Char('w' | 'W') => self.wall = !self.wall,
                // Jump to a tab by initial: n + letter (g belongs to the gallery)
                KeyCode::Char('n' | 'N') => {
                    self.jump_pending = Some(Instant::now() + PREFIX_WINDOW);
                }
                // Ctrl+R from the dashboard: full restart with a double press
                KeyCode::Char('r' | 'R') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    self.press_reexec();
                }
                KeyCode::Char('c' | 'C') => self.enter_config(),
                KeyCode::Tab => {
                    self.next_tab();
                }
                KeyCode::BackTab => {
                    self.prev_tab();
                }
                KeyCode::Char(c @ '1'..='9') => {
                    self.set_tab(c as usize - '1' as usize);
                }
                // 0 = tenth tab
                KeyCode::Char('0') => self.set_tab(9),
                KeyCode::Right => self.next_tab(),
                KeyCode::Left => self.prev_tab(),
                KeyCode::Char('s' | ' ') => {
                    // Enter the ambient screensaver manually
                    self.enter_standby();
                }
                KeyCode::Char('+' | '=') => {
                    self.brightness_mgr.increase(5);
                    self.brightness = self.brightness_mgr.get_metrics();
                }
                KeyCode::Char('-' | '_') => {
                    self.brightness_mgr.decrease(5);
                    self.brightness = self.brightness_mgr.get_metrics();
                }
                // View addons: their key hands over the screen (core keys take precedence)
                _ => {
                    if let Some(v) = self
                        .addon_views
                        .iter()
                        .find(|v| v.key.is_some_and(|k| k.matches(&key)))
                    {
                        self.opening_name = Some(v.name.clone());
                        self.view_request = Some(v.clone());
                    }
                }
            },
            ViewMode::Config => self.handle_config_key(key),
        }
    }

    // ------------------------------------------------------------ Config editor

    /// Number of draft fields that differ from the current config.
    pub fn config_dirty_count(&self) -> usize {
        crate::ui::config_form::changed(&self.config_draft, &self.config).len()
    }

    fn enter_config(&mut self) {
        self.view_mode = ViewMode::Config;
        self.config_draft = self.config.clone();
        self.config_selected_idx = 0;
        self.config_status_message = None;
        self.config_state = ConfigState::Idle;
        self.show_notices = false;
    }

    fn set_config_status(&mut self, state: ConfigState, msg: Option<String>) {
        self.config_state = state;
        self.config_status_message = msg;
    }

    fn handle_config_key(&mut self, key: KeyEvent) {
        use crate::ui::config_form::{button_at, rows, Button};
        // No keys are accepted while saving or restarting
        if matches!(
            self.config_state,
            ConfigState::Saving | ConfigState::Reexecuting
        ) {
            return;
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        // Any other key cancels a pending confirmation
        let confirming_discard =
            matches!(self.config_state, ConfigState::ConfirmDiscard(u) if Instant::now() < u);
        let confirming_reexec =
            matches!(self.config_state, ConfigState::ConfirmReexec(u) if Instant::now() < u);
        let on_button = |b: Button| {
            matches!(key.code, KeyCode::Enter | KeyCode::Char(' '))
                && button_at(self.config_selected_idx) == Some(b)
        };
        let is_reexec_key =
            (ctrl && matches!(key.code, KeyCode::Char('r' | 'R'))) || on_button(Button::Reexec);
        let is_leave_key =
            matches!(key.code, KeyCode::Esc | KeyCode::Char('q')) || on_button(Button::Discard);
        if (confirming_discard && !is_leave_key) || (confirming_reexec && !is_reexec_key) {
            // Any other key cancels the confirmation and is then handled normally
            self.set_config_status(ConfigState::Idle, None);
        }
        match key.code {
            // Ctrl+R: restart the process (double press)
            KeyCode::Char('r' | 'R') if ctrl => self.press_reexec(),
            // R: full reload from disk
            KeyCode::Char('R') => self.hard_reload(),
            // L / F2: notice log
            KeyCode::Char('L') | KeyCode::F(2) => self.show_notices = !self.show_notices,
            KeyCode::Esc | KeyCode::Char('q') if self.show_notices => self.show_notices = false,
            KeyCode::Esc | KeyCode::Char('q') => self.leave_config(),
            KeyCode::Up | KeyCode::Char('k') => {
                let n = rows();
                self.config_selected_idx = (self.config_selected_idx + n - 1) % n;
                self.clear_transient_status();
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.config_selected_idx = (self.config_selected_idx + 1) % rows();
                self.clear_transient_status();
            }
            KeyCode::Left | KeyCode::Char('h') => self.adjust_config_item(false),
            KeyCode::Right | KeyCode::Char('l') => self.adjust_config_item(true),
            KeyCode::Enter | KeyCode::Char(' ') => match button_at(self.config_selected_idx) {
                Some(Button::Save) => self.request_save(),
                Some(Button::Discard) => self.leave_config(),
                Some(Button::Reload) => self.hard_reload(),
                Some(Button::Reexec) => self.press_reexec(),
                None => self.adjust_config_item(true),
            },
            // S, W or Ctrl+S: save and apply
            KeyCode::Char('s' | 'S' | 'w' | 'W') => self.request_save(),
            _ => {}
        }
    }

    /// Clears result messages when moving (not confirmations).
    fn clear_transient_status(&mut self) {
        if matches!(
            self.config_state,
            ConfigState::Idle
                | ConfigState::Failed
                | ConfigState::Applied(_)
                | ConfigState::Reloaded(_)
        ) {
            self.set_config_status(ConfigState::Idle, None);
        }
    }

    /// Leaves Config; with unsaved changes it asks for a second press.
    fn leave_config(&mut self) {
        let n = self.config_dirty_count();
        let now = Instant::now();
        let confirmed = matches!(self.config_state, ConfigState::ConfirmDiscard(u) if now < u);
        if n > 0 && !confirmed {
            let msg = I18n::new(&self.config.language).cfg_confirm_discard(n);
            self.set_config_status(ConfigState::ConfirmDiscard(now + CONFIRM_WINDOW), Some(msg));
            return;
        }
        self.config_draft = self.config.clone();
        self.view_mode = ViewMode::Dashboard;
        self.set_config_status(ConfigState::Idle, None);
        self.show_notices = false;
    }

    /// Ctrl+R: the first press asks for confirmation; the second shows the
    /// reloading state and on the next tick the loop re-execs the binary.
    pub fn press_reexec(&mut self) {
        let i18n = I18n::new(&self.config.language);
        if !cfg!(unix) {
            self.request_reexec();
            self.config_state = ConfigState::Failed;
            if self.view_mode != ViewMode::Config {
                self.set_toast(i18n.cfg_reexec_unsupported().into(), true);
            }
            return;
        }
        let now = Instant::now();
        if matches!(self.config_state, ConfigState::ConfirmReexec(u) if now < u) {
            self.set_config_status(
                ConfigState::Reexecuting,
                Some(i18n.cfg_reexecuting().into()),
            );
            self.pending_reexec = true;
        } else {
            let msg = i18n.cfg_confirm_reexec().to_string();
            self.set_config_status(
                ConfigState::ConfirmReexec(now + CONFIRM_WINDOW),
                Some(msg.clone()),
            );
            if self.view_mode != ViewMode::Config {
                self.set_toast_for(msg, false, CONFIRM_WINDOW);
            }
        }
    }

    /// `s`/SAVE: validates; if there are no errors it shows the saving state and
    /// the actual save happens on the next tick (so the state is visible).
    pub fn request_save(&mut self) {
        let reg = self.theme_registry();
        let i18n = I18n::new(&self.config_draft.language);
        let issues = crate::ui::config_form::validate(&self.config_draft, &reg, &i18n);
        if let Some(bad) = issues.iter().find(|i| i.blocking) {
            self.config_selected_idx = bad.field;
            let msg = i18n.cfg_invalid(&bad.msg);
            self.set_config_status(ConfigState::Failed, Some(msg));
            return;
        }
        if self.config_load_error.is_some() {
            self.save_and_apply_config();
            return;
        }
        self.set_config_status(ConfigState::Saving, Some(i18n.cfg_saving().into()));
        self.pending_save = true;
    }

    /// Performs the save or restart requested by the previous key press.
    pub fn process_pending(&mut self) {
        if std::mem::take(&mut self.pending_save) {
            self.save_and_apply_config();
        }
        if std::mem::take(&mut self.pending_reexec) {
            self.request_reexec();
        }
    }

    fn adjust_config_item(&mut self, forward: bool) {
        let Some(field) = crate::ui::config_form::FIELDS.get(self.config_selected_idx) else {
            return;
        };
        self.clear_transient_status();
        let reg = self.theme_registry();
        (field.adjust)(&mut self.config_draft, forward, &reg);
    }

    /// Saves the draft to the `--config` path (atomically) and applies all of it
    /// without restarting. If the config.yaml on disk did not parse, nothing is
    /// saved: nodes and tokens would be overwritten with defaults.
    pub fn save_and_apply_config(&mut self) {
        let i18n = I18n::new(&self.config_draft.language);
        if self.config_load_error.is_some() {
            self.set_config_status(
                ConfigState::Failed,
                Some(i18n.cfg_save_blocked().to_string()),
            );
            return;
        }
        match self.config_draft.save(&self.config_path) {
            Ok(_) => {
                let draft = self.config_draft.clone();
                self.apply_config(draft);
                let msg = i18n.cfg_applied(&self.config_path.display().to_string());
                self.log_notice(msg.clone());
                self.set_config_status(ConfigState::Applying, Some(msg));
            }
            Err(e) => {
                let msg = i18n.cfg_save_error(&e.to_string());
                self.log_notice(msg.clone());
                self.set_config_status(ConfigState::Failed, Some(msg));
            }
        }
    }

    pub fn check_idle_timeout(&mut self) {
        self.poll_assist();
        self.process_pending();
        if self.view_mode == ViewMode::Dashboard {
            // Never enter the screensaver while typing or waiting for an answer
            if self.assist.ask.open {
                return;
            }
            if self.last_interaction.elapsed() >= self.screensaver_timeout {
                self.enter_standby();
            }
        } else if self.view_mode == ViewMode::Standby {
            self.track_critical_seen();
            // Burn-in protection: shift the offset every 60 seconds
            if self.last_burnin_shift.elapsed() >= Duration::from_secs(60) {
                self.last_burnin_shift = Instant::now();
                self.burnin_offset_x = (self.burnin_offset_x + 1) % 3;
                self.burnin_offset_y = (self.burnin_offset_y + 1) % 2;
            }
        }
    }
}

/// Equality by serialized content (config sections do not implement PartialEq).
fn same<T: serde::Serialize>(a: &T, b: &T) -> bool {
    serde_yaml::to_string(a).ok() == serde_yaml::to_string(b).ok()
}

/// Appends pasted text to `input` as a single line: newlines and tabs become
/// spaces, other control characters are dropped and `max` characters is never
/// exceeded. Returns whether anything changed.
pub fn paste_into(input: &mut String, text: &str, max: usize) -> bool {
    let mut room = max.saturating_sub(input.chars().count());
    let before = input.len();
    let flat = text.replace("\r\n", " ");
    for c in flat.chars() {
        if room == 0 {
            break;
        }
        let c = match c {
            '\n' | '\r' | '\t' => ' ',
            c if c.is_control() => continue,
            c => c,
        };
        input.push(c);
        room -= 1;
    }
    input.len() != before
}

#[cfg(test)]
mod runtime_tests {
    use super::*;
    use crate::config::RemoteServerConfig;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sentinux-app-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn server(id: &str) -> RemoteServerConfig {
        RemoteServerConfig {
            id: id.into(),
            name: id.to_uppercase(),
            address: format!("{id}:9095"),
            alert_on_disconnect: true,
            token: None,
        }
    }

    #[test]
    fn invalid_config_on_disk_is_never_overwritten() {
        let d = tmp("invalid");
        let path = d.join("config.yaml");
        let broken = "remote_nodes:\n  servers: [ {id: o, token: SECRET\n";
        std::fs::write(&path, broken).unwrap();
        let err = AppConfig::load(&path).unwrap_err();

        let mut app = App::new(AppConfig::default());
        app.config_path = path.clone();
        app.set_config_load_error(err.to_string());
        assert!(app
            .alert_manager
            .active_alerts
            .iter()
            .any(|a| a.id == "runtime_config_invalid" && a.severity == AlertSeverity::Critical));

        app.save_and_apply_config();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            broken,
            "not overwritten"
        );
        assert!(app
            .config_status_message
            .as_deref()
            .unwrap()
            .starts_with('✗'));

        // Reload while the file is still broken: the error stays, nothing is applied
        app.hard_reload();
        assert!(app.config_load_error.is_some());
        assert!(!app.take_collectors_restart());

        // Fixed on disk: R applies it, lifts the block and rebuilds everything
        std::fs::write(&path, "theme: mocha\n").unwrap();
        app.hard_reload();
        assert!(app.config_load_error.is_none());
        assert_eq!(app.config.theme, "mocha");
        assert!(app.take_collectors_restart());
        assert!(!app
            .alert_manager
            .active_alerts
            .iter()
            .any(|a| a.id == "runtime_config_invalid"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn save_writes_to_the_config_path_and_applies_everything() {
        let d = tmp("save");
        let path = d.join("other.yaml");
        let mut app = App::new(AppConfig::default());
        app.config_path = path.clone();
        app.config_draft.theme = "mocha".into();
        app.config_draft.screensaver_timeout_seconds = 30;
        app.config_draft.remote_nodes.enabled = true;
        app.config_draft.remote_nodes.servers = vec![server("o"), server("d")];
        app.save_and_apply_config();
        assert_eq!(AppConfig::load(&path).unwrap().theme, "mocha");
        assert_eq!(app.config.theme, "mocha");
        assert_eq!(app.screensaver_timeout, Duration::from_secs(30));
        assert_eq!(app.remote_nodes.len(), 2, "new nodes without restarting");
        assert!(app.take_collectors_restart());
        assert!(app
            .config_status_message
            .as_deref()
            .unwrap()
            .contains("other.yaml"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn allow_quit_false_keeps_the_kiosk_running() {
        let q = KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE);
        let mut cfg = AppConfig::default();
        cfg.ui.allow_quit = false;
        let mut app = App::new(cfg);
        app.handle_key_event(q);
        app.handle_key_event(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(app.running);
        // With confirmation (default): the first q asks to confirm, another key cancels
        let mut app = App::new(AppConfig::default());
        app.handle_key_event(q);
        assert!(app.running && app.quit_pending.is_some());
        app.handle_key_event(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE));
        assert!(app.running && app.quit_pending.is_none());
        app.handle_key_event(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(app.running, "Esc does not quit directly");
        app.handle_key_event(q);
        assert!(!app.running);
        // Without confirmation it quits directly
        let mut cfg = AppConfig::default();
        cfg.ui.confirm_quit = false;
        let mut app = App::new(cfg);
        app.handle_key_event(q);
        assert!(!app.running);
    }

    #[test]
    fn current_tab_without_allocating_matches_tabs() {
        for nodes in 0..3 {
            for assistant in [false, true] {
                let mut cfg = AppConfig::default();
                cfg.assistant.enabled = assistant;
                cfg.remote_nodes.servers = (0..nodes).map(|i| server(&format!("n{i}"))).collect();
                let mut app = App::new(cfg);
                let tabs = app.tabs();
                assert_eq!(app.total_tabs(), tabs.len());
                for i in 0..tabs.len() + 2 {
                    app.active_tab = i;
                    assert_eq!(
                        app.current_tab(),
                        tabs.get(i).copied().unwrap_or(Tab::Local),
                        "nodes={nodes} assistant={assistant} i={i}"
                    );
                }
            }
        }
    }

    #[test]
    fn input_error_shows_and_clears() {
        let mut app = App::new(AppConfig::default());
        app.report_input_error("keyboard: EIO (retry 1)".into());
        assert!(app.assist.toast.as_ref().is_some_and(|t| t.is_error));
        assert!(app
            .alert_manager
            .active_alerts
            .iter()
            .any(|a| a.id == "runtime_input_failed"));
        app.clear_input_error();
        assert!(app.input_error.is_none());
        assert!(!app
            .alert_manager
            .active_alerts
            .iter()
            .any(|a| a.id == "runtime_input_failed"));
    }
}

#[cfg(test)]
mod paste_tests {
    use super::*;

    #[test]
    fn paste_flattens_lines_filters_control_and_respects_limit() {
        let mut s = String::from("hi ");
        assert!(paste_into(
            &mut s,
            "one\r\ntwo\nThree\tfour\x1b[A\x07!",
            100
        ));
        assert_eq!(s, "hi one two Three four[A!");

        let mut s = "x".repeat(498);
        assert!(paste_into(&mut s, "ñandú", 500));
        assert_eq!(s.chars().count(), 500);
        assert!(s.ends_with("ña"));
        assert!(!paste_into(&mut s, "más", 500), "full: unchanged");
        let mut empty = String::new();
        assert!(!paste_into(&mut empty, "\x01\x02", 10));
    }

    #[test]
    fn paste_only_goes_to_the_open_ask_input_and_never_sends() {
        let mut app = App::new(AppConfig::default());
        app.handle_paste("ignored");
        assert!(app.assist.ask.input.is_empty(), "modal closed: ignored");

        app.open_ask();
        app.handle_paste("line one\nline two\n");
        assert_eq!(app.assist.ask.input, "line one line two ");
        assert_eq!(app.assist.ask.phase, AskPhase::Input, "does not send");

        app.handle_paste(&"z".repeat(1000));
        assert_eq!(app.assist.ask.input.chars().count(), ASK_MAX_CHARS);

        app.assist.ask.phase = AskPhase::Waiting;
        let before = app.assist.ask.input.clone();
        app.handle_paste("late");
        assert_eq!(app.assist.ask.input, before, "waiting: ignored");
    }
}
