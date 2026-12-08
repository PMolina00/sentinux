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

/// Ventana para confirmar la salida (`ui.confirm_quit`) o completar el salto `n`+inicial
const PREFIX_WINDOW: Duration = Duration::from_secs(5);
/// Cuánto dura un aviso transitorio (error al confirmar, etc.)
const TOAST_SECS: u64 = 6;
/// Tras una acción se ignoran las teclas de acción este rato (teclas repetidas / rebotes)
const ACTION_COOLDOWN: Duration = Duration::from_millis(400);
/// Ventana para confirmar con una segunda pulsación que una tarea está hecha
const CONFIRM_WINDOW: Duration = Duration::from_secs(3);
/// En el salvapantallas, una crítica fija la página como máximo este tiempo por ítem
pub const CRITICAL_STANDBY_MAX: Duration = Duration::from_secs(30 * 60);
/// Si el próximo evento está más lejos que esto no se muestra la página de cuenta regresiva
pub const NEXT_EVENT_WINDOW_SECS: i64 = 24 * 3600;

/// ¿Sigue vigente una espera (confirmación de salida, prefijo `n`)?
fn pending(at: Option<Instant>) -> bool {
    at.is_some_and(|u| Instant::now() < u)
}

/// Contenido de cada pestaña, en el orden en que aparecen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Local,
    Remote(usize),
    Nodes,
    Assistant,
}

/// Páginas que rotan en el salvapantallas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StandbyPage {
    Clock,
    Nodes,
    Assistant,
    NextEvent,
}

/// Aviso corto que se muestra en lugar de la barra de teclas.
#[derive(Debug, Clone)]
pub struct Toast {
    pub text: String,
    pub is_error: bool,
    pub until: Instant,
}

/// Fase del cuadro de pregunta a OpenClaw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AskPhase {
    /// Escribiendo la pregunta
    Input,
    /// Esperando la respuesta (solo una pregunta a la vez)
    Waiting,
    /// Mostrando la respuesta
    Answer,
    /// La pregunta falló; el motivo está en `error`
    Failed,
}

/// Turnos que se recuerdan en la ventana de preguntas
const ASK_MAX_TURNS: usize = 6;

impl AskState {
    /// Prompt con el historial como contexto; si no cabe en `ASK_MAX_CHARS` se recorta lo más antiguo.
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
        // Pregunta casi al máximo: no cabe ni el prefijo, va sola sin contexto
        if last.chars().count() > ASK_MAX_CHARS {
            return question.to_string();
        }
        let room = ASK_MAX_CHARS.saturating_sub(last.chars().count());
        let skip = context.chars().count().saturating_sub(room);
        let kept: String = context.chars().skip(skip).collect();
        format!("{kept}{last}")
    }
}

/// Estado del cuadro modal "Preguntar a OpenClaw".
pub struct AskState {
    pub open: bool,
    pub phase: AskPhase,
    pub input: String,
    /// Última pregunta enviada (se muestra sobre la respuesta)
    pub question: String,
    /// Turnos respondidos de la sesión (pregunta, respuesta), del más antiguo al más nuevo
    pub history: Vec<(String, String)>,
    pub answer: String,
    pub error: String,
    /// Desplazamiento de la respuesta; la vista lo recorta al máximo real
    pub scroll: Cell<u16>,
    /// Sugerencia resaltada (Arriba/Abajo)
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

/// Estado de la interacción con el feed del asistente (selección, ocultos, aviso, pregunta).
#[derive(Default)]
pub struct AssistUi {
    /// Identidad del ítem seleccionado; sobrevive a refrescos del feed. Sin ella (o si
    /// el ítem ya no está) ninguna tecla de acción actúa hasta que se vuelva a mover.
    pub selected_key: Option<String>,
    /// Ids confirmados localmente (ocultos de inmediato, antes de que el agente responda)
    /// y claves `local:` de críticas sin id descartadas en esta sesión
    pub hidden: HashSet<String>,
    /// Momento de la última acción (para ignorar teclas de acción un instante)
    pub last_action: Option<Instant>,
    /// Tarea pendiente de confirmar con una segunda pulsación, y hasta cuándo vale
    pub confirm: Option<(String, Instant)>,
    /// Cuándo se empezó a mostrar cada crítica en el salvapantallas actual
    pub critical_seen: HashMap<String, Instant>,
    pub toast: Option<Toast>,
    pub ask: AskState,
    /// Desplazamiento recordado de cada lista (la vista lo ajusta al dibujar)
    pub notif_scroll: Cell<usize>,
    pub task_scroll: Cell<usize>,
}

/// Resultados de las tareas en segundo plano.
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

/// Estado del editor de Config (la vista pinta la lámpara según esto).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigState {
    Idle,
    /// Guardado pedido: se escribe en el próximo tick
    Saving,
    /// Escrito y aplicado; falta que el bucle relance los colectores
    Applying,
    /// La config nueva está en uso (desde ese instante)
    Applied(Instant),
    /// Recargada desde disco (R)
    Reloaded(Instant),
    /// Error de validación, escritura o recarga (el texto va en el mensaje)
    Failed,
    /// Esc con cambios: otra vez Esc antes de este instante descarta
    ConfirmDiscard(Instant),
    /// Ctrl+R: otra vez antes de este instante reinicia el proceso
    ConfirmReexec(Instant),
    /// Reinicio pedido: se muestra RECARGANDO… hasta que el bucle sale
    Reexecuting,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    Dashboard,
    Standby,
    Config,
}

/// Separación mínima entre evaluaciones de alertas disparadas por datos.
const ALERTS_MIN_INTERVAL: Duration = Duration::from_secs(2);

pub struct App {
    pub config: AppConfig,
    pub config_draft: AppConfig,
    pub config_selected_idx: usize,
    pub config_status_message: Option<String>,
    pub config_state: ConfigState,
    /// Panel de registro de avisos abierto (L en Config)
    pub show_notices: bool,
    /// `q`/`Esc` pulsado con `ui.confirm_quit`: otra `q` antes de este instante sale
    pub quit_pending: Option<Instant>,
    /// `n` pulsado: la próxima tecla es la inicial de la pestaña a la que saltar
    pub jump_pending: Option<Instant>,
    /// Vista pared (tecla `w`): números grandes por nodo en lugar de las tarjetas
    pub wall: bool,
    /// Desplazamiento del historial de avisos (la vista lo recorta)
    pub history_scroll: Cell<usize>,
    /// Nombre de la vista de addon que se está abriendo: desde su tecla hasta que
    /// vuelve (`finish_view`). Quien cede la terminal puede dibujar un cuadro
    /// "Abriendo…" con este nombre justo antes (ver `ui::render`).
    opening_name: Option<String>,
    pending_save: bool,
    pending_reexec: bool,
    pub view_mode: ViewMode,
    pub running: bool,
    pub last_interaction: Instant,
    pub screensaver_timeout: Duration,
    pub active_tab: usize,

    // Datos recopilados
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
    /// Addons de vista registrados (tecla → ceder la pantalla)
    pub addon_views: Vec<crate::addons::AddonSpec>,
    /// Vista pedida con su tecla: el bucle la lanza (ver runtime)
    view_request: Option<crate::addons::AddonSpec>,
    pub assistant: AssistantState,
    pub assist: AssistUi,
    assist_client: Option<AssistantClient>,
    assist_tx: UnboundedSender<AssistMsg>,
    assist_rx: UnboundedReceiver<AssistMsg>,

    // Historial corto para sparklines (solo en memoria)
    pub cpu_history: History,
    pub ram_history: History,
    pub remote_cpu_history: HashMap<String, History>,

    // Overlay de ayuda (tecla ?) y momento en que se entró al salvapantallas
    pub show_help: bool,
    pub standby_since: Instant,

    // Anti-burnin shift offset (para pantallas fijas)
    pub burnin_offset_x: u16,
    pub burnin_offset_y: u16,
    pub last_burnin_shift: Instant,

    // ------------------------------------------------ runtime (recarga, avisos)
    /// Ruta de config.yaml (la de `--config`): se guarda y se relee aquí
    pub config_path: PathBuf,
    /// config.yaml no parseó al arrancar o al recargar: se muestra como alerta
    /// persistente y se bloquea el guardado para no pisar el archivo
    pub config_load_error: Option<String>,
    /// Último fallo del lector de teclado (mientras se reintenta)
    pub input_error: Option<String>,
    /// Avisos recientes de ejecución (clima sin red, recargas, señales...)
    pub notices: VecDeque<(chrono::DateTime<chrono::Local>, String)>,
    /// El bucle debe reconstruir los colectores con `config` (tras aplicar una config)
    restart_collectors: bool,
    /// El bucle debe terminar para reejecutar el binario (Ctrl+R en Config)
    reexec_requested: bool,
    /// Temas (incluidos + de usuario) con caché de resolución; se recargan al
    /// aplicar una config
    pub themes: crate::ui::theme::ThemeStore,
    /// Cuándo se aplicó el último resultado de cada colector (índice
    /// `CollectorKind::index`); `None` = todavía sin datos. La UI lo usa
    /// para la frescura de cada tarjeta (fresco/retrasado/obsoleto).
    pub data_at: [Option<Instant>; events::CollectorKind::COUNT],
    /// Última evaluación de alertas (apply_update las espacia >= 2 s)
    alerts_eval_at: Option<Instant>,
}

/// Avisos que se recuerdan en memoria.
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

    /// Aplica el resultado de un colector y reevalúa las alertas si corresponde.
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
                // Si se deshabilitaron mientras corría la consulta, se ignora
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
        // Evaluar alertas en cada resultado (hasta varios por segundo) es caro en
        // CPUs modestas: se espacian a >= 2 s. Los cambios de estado propios del
        // kiosk llaman a `reevaluate_alerts` directamente, sin espera.
        if alerts
            && self
                .alerts_eval_at
                .is_none_or(|t| t.elapsed() >= ALERTS_MIN_INTERVAL)
        {
            self.reevaluate_alerts();
        }
    }

    /// Única evaluación de alertas (antes estaba copiada en 5 lugares): las de
    /// métricas más las del propio kiosk (config inválida, teclado caído).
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
            return out; // caso normal: sin construir I18n ni leer el reloj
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

    /// Vista de addon pedida con su tecla (la consume el bucle).
    pub fn take_view_request(&mut self) -> Option<crate::addons::AddonSpec> {
        self.view_request.take()
    }

    /// Nombre del addon de vista que se está abriendo (para el cuadro "Abriendo…").
    pub fn opening_view(&self) -> Option<&str> {
        self.opening_name.as_deref()
    }

    /// Volvió una vista de addon: si falló, toast de error y aviso.
    pub fn finish_view(&mut self, spec: &crate::addons::AddonSpec, result: Result<(), String>) {
        // El tiempo en la vista cuenta como actividad: no saltar al salvapantallas
        self.last_interaction = Instant::now();
        self.opening_name = None;
        if let Err(e) = result {
            let msg = format!("{}: {e}", spec.name);
            self.log_notice(format!("addon de vista {msg}"));
            self.set_toast(msg, true);
        }
    }

    /// Anota un aviso de ejecución en memoria y, si `log_file` está configurado,
    /// en ese archivo (en segundo plano). Nunca escribe en la terminal.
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

    /// Como `log_notice` pero no repite el mismo aviso seguido (clima offline cada 30 min).
    fn log_notice_once(&mut self, msg: String) {
        if self.notices.back().is_some_and(|(_, m)| *m == msg) {
            return;
        }
        self.log_notice(msg);
    }

    /// El lector de teclado falló (se está reintentando): aviso visible.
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
            self.log_notice("teclado: lector recuperado".into());
            self.reevaluate_alerts();
        }
    }

    /// config.yaml no parseó al arrancar: alerta persistente + guardado bloqueado.
    pub fn set_config_load_error(&mut self, err: String) {
        self.log_notice(format!("config inválida: {err}"));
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

    /// Aplica una configuración completa sin reiniciar el proceso: todo lo que
    /// depende de ella se reconstruye aquí y el bucle relanza los colectores
    /// (intervalos, nodos, clima, addons, feed...). Tema, idioma, iconos y demás
    /// opciones de UI se leen de `config` en cada frame.
    pub fn apply_config(&mut self, new: AppConfig) {
        let old = std::mem::replace(&mut self.config, new);
        let cfg = self.config.clone();
        self.config_draft = cfg.clone();
        self.screensaver_timeout = Duration::from_secs(cfg.screensaver_timeout_seconds);

        // Brillo: se recrea el gestor solo si cambió su sección
        if !same(&old.brightness, &cfg.brightness) {
            self.brightness_mgr = BrightnessManager::new(cfg.brightness.clone());
            if self.view_mode == ViewMode::Standby {
                self.brightness_mgr.set_dimmed(true);
            }
            self.brightness = self.brightness_mgr.get_metrics();
        }

        // Asistente: cliente nuevo; si cambió el nodo, el feed viejo no vale
        self.assist_client = AssistantClient::new(&cfg.assistant, &cfg.remote_nodes);
        if !cfg.assistant.enabled
            || old.assistant.node_id != cfg.assistant.node_id
            || old.assistant.enabled != cfg.assistant.enabled
        {
            self.assistant = AssistantState::default();
            self.assist.hidden.clear();
            self.assist.selected_key = None;
        }

        // Nodos: se conservan los datos de los que siguen, se agregan los nuevos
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
            // Los montajes viejos no deben quedar en pantalla hasta la próxima lectura
            let paths: HashSet<&str> = cfg.storage.mounts.iter().map(|m| m.path.as_str()).collect();
            self.disks
                .retain(|d| paths.contains(d.mount_point.as_str()));
        }
        self.clamp_active_tab();
        self.reevaluate_alerts();
        self.reload_themes();
        self.restart_collectors = true;
    }

    /// Edad del último dato de un colector y su intervalo configurado.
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

    /// Carpeta de temas de usuario: `ui.themes_dir` o `themes/` junto a config.yaml.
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
                .map(|p| p.join("themes"))
                .unwrap_or_else(|| PathBuf::from("themes")),
        }
    }

    /// Registro de temas vigente (se carga en el primer uso).
    pub fn theme_registry(&self) -> std::sync::Arc<crate::ui::theme::ThemeRegistry> {
        self.themes.get(|| Some(self.themes_dir()))
    }

    /// Vuelve a leer los temas de usuario y deja sus avisos (y el de un tema
    /// inexistente) en el registro de avisos.
    pub fn reload_themes(&mut self) {
        self.themes.invalidate();
        let reg = self.theme_registry();
        for w in &reg.warnings {
            self.log_notice_once(format!("temas: {w}"));
        }
        if !reg.contains(&self.config.theme) {
            let msg = I18n::new(&self.config.language).theme_missing(&self.config.theme);
            self.log_notice_once(msg);
        }
    }

    /// Recarga completa: relee config.yaml de disco y aplica todo. Si el archivo
    /// no es válido se mantiene la configuración actual y se muestra el error.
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

    /// Último recurso: reejecutar el binario con los mismos argumentos.
    pub fn request_reexec(&mut self) {
        if cfg!(unix) {
            self.log_notice("reinicio del proceso pedido desde Config".into());
            self.reexec_requested = true;
        } else {
            self.config_status_message = Some(
                I18n::new(&self.config.language)
                    .cfg_reexec_unsupported()
                    .into(),
            );
        }
    }

    /// El bucle consume el pedido de reconstruir colectores.
    pub fn take_collectors_restart(&mut self) -> bool {
        let restart = std::mem::take(&mut self.restart_collectors);
        // El bucle relanza los colectores con la config nueva: recién ahora
        // está en uso entera -> APLICADO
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

    /// Lista de pestañas: Local, un nodo remoto por servidor, la grilla de
    /// Nodos (si hay remotos) y el Asistente (si está habilitado).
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

    /// Igual que `tabs().len()` pero sin armar el vector (se consulta varias
    /// veces por frame y por tecla).
    pub fn total_tabs(&self) -> usize {
        let n = self.remote_nodes.len();
        1 + n + usize::from(n > 0) + usize::from(self.config.assistant.enabled)
    }

    /// Igual que `tabs()[active_tab]` (o Local), sin armar el vector.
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

    /// Guarda una muestra de CPU/RAM local para las sparklines.
    pub fn record_system_sample(&mut self) {
        self.cpu_history.push(self.system.cpu_global_usage);
        self.ram_history.push(self.system.ram_used_percent);
    }

    /// Guarda la CPU de cada nodo remoto en línea.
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

    /// Página del salvapantallas que corresponde mostrar ahora.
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
        // Una crítica sin confirmar pisa la rotación: se queda el detalle en pantalla
        // (como mucho 30 min por ítem: después el salvapantallas rota con normalidad)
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

    /// Próximo evento con hora dentro de las próximas 24 h: (inicio, título).
    pub fn next_event_soon(&self) -> Option<(chrono::DateTime<chrono::Local>, String)> {
        let now = chrono::Local::now();
        let feed = self.assistant.feed.as_ref()?;
        let (when, ev) = feed.next_event(now)?;
        ((when - now).num_seconds() <= NEXT_EVENT_WINDOW_SECS).then(|| (when, ev.title.clone()))
    }

    // ---------------------------------------------------------------- asistente

    /// Ítems seleccionables (notificaciones y tareas) en el orden en que se dibujan.
    pub fn visible_items(&self) -> Vec<ActionItem> {
        match &self.assistant.feed {
            Some(feed) => actionable_items(feed, &self.assist.hidden),
            None => Vec::new(),
        }
    }

    /// Índice del ítem resaltado dentro de `items` (None si no hay selección vigente).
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
        // Moverse cancela una confirmación pendiente
        self.assist.confirm = None;
        // Sin selección vigente, la primera pulsación elige el primer ítem
        let next = match self.selected_index(&items) {
            Some(cur) => (cur as isize + delta).clamp(0, items.len() as isize - 1) as usize,
            None => 0,
        };
        self.assist.selected_key = Some(items[next].key.clone());
    }

    /// Clave estable de una crítica: su id o, sin id, la clave local (título + hora).
    fn critical_key(n: &crate::models::FeedNotification) -> String {
        n.id.clone().unwrap_or_else(|| local_key(n))
    }

    /// Una crítica sin confirmar que todavía debe fijar el salvapantallas: cada ítem
    /// lo fija como máximo `CRITICAL_STANDBY_MAX`; después la rotación sigue normal.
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

    /// En el salvapantallas con la crítica ya vencida solo queda un indicador chico.
    pub fn critical_compact(&self) -> bool {
        self.view_mode == ViewMode::Standby && self.has_critical() && !self.critical_locks_standby()
    }

    /// Anota desde cuándo se muestra cada crítica en el salvapantallas.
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

    /// Hay una notificación crítica sin confirmar (en cualquier vista).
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
        // Todo aviso queda en el historial (L / F2): el toast dura segundos
        self.log_notice_once(text.clone());
        self.assist.toast = Some(Toast {
            text,
            is_error,
            until: Instant::now() + dur,
        });
    }

    /// Confirma la notificación / marca hecha la tarea resaltada. `only` limita
    /// el tipo (tecla `a` solo notificaciones, `x` solo tareas).
    fn activate_selected(&mut self, only: Option<ItemKind>) {
        let now = Instant::now();
        // Justo después de una acción no actúa nada (evita confirmar de más por rebote)
        if self
            .assist
            .last_action
            .is_some_and(|t| now.saturating_duration_since(t) < ACTION_COOLDOWN)
        {
            return;
        }
        // Sin selección vigente no actúa nada hasta que el usuario se mueva con ↑/↓
        let Some(item) = self.selected_item() else {
            return;
        };
        if only.is_some_and(|k| k != item.kind) {
            return;
        }
        let i18n = I18n::new(&self.config.language);
        let Some(id) = item.id.clone() else {
            // Una crítica sin id no se puede confirmar en el agente: se descarta solo aquí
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
        // Sin token de escritura el kiosk solo lee: no se manda nada
        if self.assist_client.as_ref().is_some_and(|c| !c.can_write()) {
            self.set_toast(WRITE_DISABLED_MSG.to_string(), true);
            return;
        }
        let (action, kind) = match item.kind {
            ItemKind::Notification => ("ack", "notification"),
            ItemKind::Task => ("done", "task"),
        };
        // Marcar una tarea como hecha pide una segunda pulsación dentro de la ventana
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
        // Optimista: se oculta ya; si el agente falla vuelve a aparecer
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
            (None, _) => fail(&tx, id, "Asistente sin nodo configurado"),
            (_, Err(_)) => fail(&tx, id, "Sin entorno asíncrono"),
        }
    }

    /// Aplica los resultados de las tareas en segundo plano y limpia lo vencido.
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
        // Ocultos que el feed ya no trae: el agente ya los procesó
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
            // Cancelar la espera: la respuesta tardía se ignora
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
                    // Mientras espera, avisa ~4 veces por segundo para animar el indicador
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
                ask.error = "Asistente sin nodo configurado".to_string();
                ask.phase = AskPhase::Failed;
            }
            (_, Err(_)) => {
                let ask = &mut self.assist.ask;
                ask.error = "Sin entorno asíncrono".to_string();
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

    /// Texto pegado (bracketed paste). Solo cuenta con el cuadro de pregunta abierto
    /// y escribiendo: se inserta sin enviar; en cualquier otro caso se ignora.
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

    /// Teclado con el cuadro de pregunta abierto: todo va al modal, nada es global.
    fn handle_ask_key(&mut self, key: KeyEvent) {
        // F1 es la ayuda en todas partes; con ella abierta, cualquier tecla la cierra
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
                // Alt+1..4: sugerencia directa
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
                    // Otra pregunta
                    KeyCode::Char('p') | KeyCode::Char('/') => {
                        self.assist.ask.input.clear();
                        self.assist.ask.phase = AskPhase::Input;
                    }
                    _ => {}
                }
            }
            AskPhase::Failed => match key.code {
                KeyCode::Esc => self.close_ask(),
                KeyCode::Enter | KeyCode::Char('p') | KeyCode::Char('/') => {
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

    /// Iniciales (minúscula) de cada pestaña, en orden, para el salto `n` + letra.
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

    /// Salta a la siguiente pestaña (después de la actual, circular) cuya inicial
    /// es `c`; con iniciales repetidas, pulsarla otra vez avanza a la siguiente.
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
        // Tecla sintética de las tareas en segundo plano: solo procesa resultados
        // (no cuenta como actividad del usuario ni despierta el salvapantallas).
        if events::is_wake_key(&key) {
            self.poll_assist();
            return;
        }
        self.process_pending();
        // Registrar interacción para el temporizador de inactividad
        self.last_interaction = Instant::now();

        // Con el cuadro de pregunta abierto, el teclado es solo suyo
        if self.assist.ask.open && self.view_mode == ViewMode::Dashboard {
            self.handle_ask_key(key);
            return;
        }

        match self.view_mode {
            ViewMode::Standby => {
                // Con una crítica pendiente se despierta directo en el Asistente
                if self.has_critical() {
                    if let Some(idx) = self.assistant_tab_index() {
                        self.active_tab = idx;
                    }
                }
                // Al presionar CUALQUIER tecla en modo Salvapantalla, despertamos al Dashboard
                self.view_mode = ViewMode::Dashboard;
                self.brightness_mgr.set_dimmed(false);
                self.brightness = self.brightness_mgr.get_metrics();
            }
            // Salida pendiente de confirmar: q confirma, cualquier otra tecla cancela
            ViewMode::Dashboard if pending(self.quit_pending) => {
                self.quit_pending = None;
                if matches!(key.code, KeyCode::Char('q') | KeyCode::Char('Q')) {
                    self.running = false;
                }
            }
            // Prefijo n: la tecla siguiente es la inicial de la pestaña
            ViewMode::Dashboard if pending(self.jump_pending) => {
                self.jump_pending = None;
                if let KeyCode::Char(c) = key.code {
                    self.jump_to_initial(c);
                }
            }
            // Historial de avisos abierto (L / F2): flechas desplazan, otra tecla cierra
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
            // Con la ayuda abierta, cualquier tecla la cierra (sin salir del programa)
            ViewMode::Dashboard if self.show_help => {
                self.show_help = false;
            }
            ViewMode::Dashboard => match key.code {
                // Pestaña Asistente: selección, confirmar y preguntar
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
                KeyCode::Char('p') | KeyCode::Char('/') if self.config.assistant.enabled => {
                    self.open_ask();
                }
                // Con una confirmación pendiente (franja en pantalla), Esc la cancela sin salir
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
                // Con `ui.allow_quit: false` (kiosk) q/Esc no cierran el programa; con
                // `ui.confirm_quit` (defecto) piden una segunda q
                KeyCode::Char('q') | KeyCode::Esc if self.config.ui.allow_quit => {
                    if self.config.ui.confirm_quit {
                        self.quit_pending = Some(Instant::now() + PREFIX_WINDOW);
                    } else {
                        self.running = false;
                    }
                }
                // Historial de avisos y acciones
                KeyCode::Char('L') | KeyCode::F(2) => {
                    self.history_scroll.set(0);
                    self.show_notices = true;
                }
                // Vista pared
                KeyCode::Char('w') | KeyCode::Char('W') => self.wall = !self.wall,
                // Saltar a una pestaña por inicial: n + letra (la g es de la galería)
                KeyCode::Char('n') | KeyCode::Char('N') => {
                    self.jump_pending = Some(Instant::now() + PREFIX_WINDOW);
                }
                // Ctrl+R desde el dashboard: reinicio completo con doble pulsación
                KeyCode::Char('r') | KeyCode::Char('R')
                    if key.modifiers.contains(KeyModifiers::CONTROL) =>
                {
                    self.press_reexec();
                }
                KeyCode::Char('c') | KeyCode::Char('C') => self.enter_config(),
                KeyCode::Tab => {
                    self.next_tab();
                }
                KeyCode::BackTab => {
                    self.prev_tab();
                }
                KeyCode::Char(c @ '1'..='9') => {
                    self.set_tab(c as usize - '1' as usize);
                }
                // 0 = décima pestaña
                KeyCode::Char('0') => self.set_tab(9),
                KeyCode::Right => self.next_tab(),
                KeyCode::Left => self.prev_tab(),
                KeyCode::Char('s') | KeyCode::Char(' ') => {
                    // Entrar manualmente al modo salvapantalla ambiental
                    self.enter_standby();
                }
                KeyCode::Char('+') | KeyCode::Char('=') => {
                    self.brightness_mgr.increase(5);
                    self.brightness = self.brightness_mgr.get_metrics();
                }
                KeyCode::Char('-') | KeyCode::Char('_') => {
                    self.brightness_mgr.decrease(5);
                    self.brightness = self.brightness_mgr.get_metrics();
                }
                // Addons de vista: su tecla cede la pantalla (las del núcleo van antes)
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

    // ------------------------------------------------------------ editor Config

    /// Cantidad de campos del borrador distintos de la config vigente.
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
        // Mientras se guarda o se reinicia no se aceptan teclas
        if matches!(
            self.config_state,
            ConfigState::Saving | ConfigState::Reexecuting
        ) {
            return;
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        // Una confirmación pendiente se cancela con cualquier otra tecla
        let confirming_discard =
            matches!(self.config_state, ConfigState::ConfirmDiscard(u) if Instant::now() < u);
        let confirming_reexec =
            matches!(self.config_state, ConfigState::ConfirmReexec(u) if Instant::now() < u);
        let on_button = |b: Button| {
            matches!(key.code, KeyCode::Enter | KeyCode::Char(' '))
                && button_at(self.config_selected_idx) == Some(b)
        };
        let is_reexec_key = (ctrl && matches!(key.code, KeyCode::Char('r') | KeyCode::Char('R')))
            || on_button(Button::Reexec);
        let is_leave_key =
            matches!(key.code, KeyCode::Esc | KeyCode::Char('q')) || on_button(Button::Discard);
        if (confirming_discard && !is_leave_key) || (confirming_reexec && !is_reexec_key) {
            // Cualquier otra tecla cancela la confirmación y sigue su curso
            self.set_config_status(ConfigState::Idle, None);
        }
        match key.code {
            // Ctrl+R: reiniciar el proceso (doble pulsación)
            KeyCode::Char('r') | KeyCode::Char('R') if ctrl => self.press_reexec(),
            // R: recarga completa desde disco
            KeyCode::Char('R') => self.hard_reload(),
            // L / F2: registro de avisos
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
            // S, W o Ctrl+S: guardar y aplicar
            KeyCode::Char('s') | KeyCode::Char('S') | KeyCode::Char('w') | KeyCode::Char('W') => {
                self.request_save()
            }
            _ => {}
        }
    }

    /// Mensajes de resultado que se borran al moverse (no las confirmaciones).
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

    /// Salir de Config: con cambios sin guardar pide una segunda pulsación.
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

    /// Ctrl+R: la primera pulsación pide confirmar; la segunda muestra
    /// RECARGANDO… y en el próximo tick el bucle reejecuta el binario.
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

    /// `s`/GUARDAR: valida; si no hay errores muestra GUARDANDO y el guardado
    /// real ocurre en el próximo tick (así el estado se llega a ver).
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

    /// Procesa el guardado o el reinicio pedidos en la pulsación anterior.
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

    /// Guarda el borrador en la ruta de `--config` (atómico) y lo aplica entero
    /// sin reiniciar. Si el config.yaml de disco no parseaba, no se guarda: se
    /// pisarían nodos y tokens con los valores por defecto.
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
            // Mientras se escribe o se espera una respuesta no se entra al salvapantallas
            if self.assist.ask.open {
                return;
            }
            if self.last_interaction.elapsed() >= self.screensaver_timeout {
                self.enter_standby();
            }
        } else if self.view_mode == ViewMode::Standby {
            self.track_critical_seen();
            // Protección contra quemado de pantalla: cambiar desplazamiento cada 60 segundos
            if self.last_burnin_shift.elapsed() >= Duration::from_secs(60) {
                self.last_burnin_shift = Instant::now();
                self.burnin_offset_x = (self.burnin_offset_x + 1) % 3;
                self.burnin_offset_y = (self.burnin_offset_y + 1) % 2;
            }
        }
    }
}

/// Igualdad por contenido serializado (las secciones de config no implementan PartialEq).
fn same<T: serde::Serialize>(a: &T, b: &T) -> bool {
    serde_yaml::to_string(a).ok() == serde_yaml::to_string(b).ok()
}

/// Agrega a `input` el texto pegado como una sola línea: saltos de línea y
/// tabuladores pasan a espacio, los demás caracteres de control se descartan y
/// nunca se supera `max` caracteres. Devuelve si cambió algo.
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
        let broken = "remote_nodes:\n  servers: [ {id: o, token: SECRETO\n";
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
            "no se pisó"
        );
        assert!(app
            .config_status_message
            .as_deref()
            .unwrap()
            .starts_with('✗'));

        // Recarga con el archivo todavía roto: sigue el error, no se aplica nada
        app.hard_reload();
        assert!(app.config_load_error.is_some());
        assert!(!app.take_collectors_restart());

        // Corregido en disco: R lo aplica, se levanta el bloqueo y se reconstruye todo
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
        let path = d.join("otra.yaml");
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
        assert_eq!(app.remote_nodes.len(), 2, "nodos nuevos sin reiniciar");
        assert!(app.take_collectors_restart());
        assert!(app
            .config_status_message
            .as_deref()
            .unwrap()
            .contains("otra.yaml"));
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
        // Con confirmación (defecto): la primera q pide confirmar, otra tecla cancela
        let mut app = App::new(AppConfig::default());
        app.handle_key_event(q);
        assert!(app.running && app.quit_pending.is_some());
        app.handle_key_event(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE));
        assert!(app.running && app.quit_pending.is_none());
        app.handle_key_event(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(app.running, "Esc no sale directo");
        app.handle_key_event(q);
        assert!(!app.running);
        // Sin confirmación sale directo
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
                        "nodos={nodes} asistente={assistant} i={i}"
                    );
                }
            }
        }
    }

    #[test]
    fn input_error_shows_and_clears() {
        let mut app = App::new(AppConfig::default());
        app.report_input_error("teclado: EIO (reintento 1)".into());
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
        let mut s = String::from("hola ");
        assert!(paste_into(
            &mut s,
            "uno\r\ndos\nTres\tcuatro\x1b[A\x07!",
            100
        ));
        assert_eq!(s, "hola uno dos Tres cuatro[A!");

        let mut s = "x".repeat(498);
        assert!(paste_into(&mut s, "ñandú", 500));
        assert_eq!(s.chars().count(), 500);
        assert!(s.ends_with("ña"));
        assert!(!paste_into(&mut s, "más", 500), "lleno: no cambia");
        let mut empty = String::new();
        assert!(!paste_into(&mut empty, "\x01\x02", 10));
    }

    #[test]
    fn paste_only_goes_to_the_open_ask_input_and_never_sends() {
        let mut app = App::new(AppConfig::default());
        app.handle_paste("ignorado");
        assert!(app.assist.ask.input.is_empty(), "modal cerrado: se ignora");

        app.open_ask();
        app.handle_paste("línea uno\nlínea dos\n");
        assert_eq!(app.assist.ask.input, "línea uno línea dos ");
        assert_eq!(app.assist.ask.phase, AskPhase::Input, "no envía");

        app.handle_paste(&"z".repeat(1000));
        assert_eq!(app.assist.ask.input.chars().count(), ASK_MAX_CHARS);

        app.assist.ask.phase = AskPhase::Waiting;
        let before = app.assist.ask.input.clone();
        app.handle_paste("tarde");
        assert_eq!(app.assist.ask.input, before, "esperando: se ignora");
    }
}
