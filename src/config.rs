use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default = "default_screensaver_timeout")]
    pub screensaver_timeout_seconds: u64,

    #[serde(default = "default_false")]
    pub use_nerd_fonts: bool,

    #[serde(default = "default_theme")]
    pub theme: String,

    #[serde(default = "default_language")]
    pub language: String,

    #[serde(default)]
    pub weather: WeatherConfig,

    #[serde(default)]
    pub calendar: CalendarConfig,

    #[serde(default)]
    pub storage: StorageConfig,

    #[serde(default)]
    pub network: NetworkConfig,

    #[serde(default)]
    pub system: SystemConfig,

    #[serde(default)]
    pub brightness: BrightnessConfig,

    #[serde(default)]
    pub docker: DockerConfig,

    #[serde(default)]
    pub ui: UiConfig,

    #[serde(default)]
    pub remote_nodes: RemoteNodesConfig,

    #[serde(default)]
    pub agent: AgentConfig,

    #[serde(default)]
    pub addons: AddonsConfig,

    #[serde(default)]
    pub assistant: AssistantConfig,

    /// File where the kiosk logs runtime notices (weather offline, keyboard failures,
    /// reloads). When unset nothing is written: notices only stay in memory/on screen
    /// (they are never printed over the TUI).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log_file: Option<String>,
}

fn default_screensaver_timeout() -> u64 {
    300
}
fn default_true() -> bool {
    true
}
fn default_false() -> bool {
    false
}
fn default_theme() -> String {
    "sec9".to_string()
}
fn default_language() -> String {
    "en".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WeatherConfig {
    /// Disabled by default: when enabled, api.open-meteo.com is queried
    /// (an Internet request carrying the configured coordinates).
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_city")]
    pub city_name: String,
    #[serde(default = "default_lat")]
    pub latitude: f64,
    #[serde(default = "default_lon")]
    pub longitude: f64,
    #[serde(default = "default_weather_interval")]
    pub update_interval_sec: u64,
    #[serde(default = "default_unit")]
    pub temperature_unit: String,
}

// No default city; neutral example coordinates (Royal Observatory Greenwich,
// meridian 0). They must be configured when weather is enabled.
fn default_city() -> String {
    String::new()
}
fn default_lat() -> f64 {
    51.4779
}
fn default_lon() -> f64 {
    0.0
}
fn default_weather_interval() -> u64 {
    1800
}
fn default_unit() -> String {
    "celsius".to_string()
}

impl Default for WeatherConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            city_name: default_city(),
            latitude: default_lat(),
            longitude: default_lon(),
            update_interval_sec: default_weather_interval(),
            temperature_unit: default_unit(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalendarConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_events_file")]
    pub events_file: String,
    #[serde(default = "default_cal_interval")]
    pub update_interval_sec: u64,
}

fn default_events_file() -> String {
    "events.yaml".to_string()
}
fn default_cal_interval() -> u64 {
    600
}

impl Default for CalendarConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            events_file: default_events_file(),
            update_interval_sec: default_cal_interval(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MountConfig {
    pub path: String,
    pub label: String,
    #[serde(default)]
    pub is_network: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StorageConfig {
    #[serde(default = "default_storage_interval")]
    pub update_interval_sec: u64,
    #[serde(default = "default_network_timeout")]
    pub network_timeout_ms: u64,
    #[serde(default = "default_disk_alert")]
    pub alert_disk_used_percent: f64,
    #[serde(default = "default_mounts")]
    pub mounts: Vec<MountConfig>,
}

fn default_storage_interval() -> u64 {
    30
}
fn default_network_timeout() -> u64 {
    600
}
fn default_disk_alert() -> f64 {
    85.0
}
fn default_mounts() -> Vec<MountConfig> {
    vec![MountConfig {
        path: "/".to_string(),
        label: "OS (Local)".to_string(),
        is_network: false,
    }]
}

impl Default for StorageConfig {
    fn default() -> Self {
        Self {
            update_interval_sec: default_storage_interval(),
            network_timeout_ms: default_network_timeout(),
            alert_disk_used_percent: default_disk_alert(),
            mounts: default_mounts(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkConfig {
    #[serde(default = "default_net_interval")]
    pub update_interval_sec: u64,
    #[serde(default)]
    pub preferred_interface: String,
    #[serde(default = "default_ping_target")]
    pub ping_target: String,
}

fn default_net_interval() -> u64 {
    1
}
fn default_ping_target() -> String {
    "1.1.1.1".to_string()
}

impl Default for NetworkConfig {
    fn default() -> Self {
        Self {
            update_interval_sec: default_net_interval(),
            preferred_interface: String::new(),
            ping_target: default_ping_target(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemConfig {
    #[serde(default = "default_sys_interval")]
    pub update_interval_sec: u64,
    #[serde(default = "default_cpu_temp_alert")]
    pub alert_cpu_temp_celsius: f32,
    #[serde(default = "default_cpu_alert")]
    pub alert_cpu_used_percent: f32,
    #[serde(default = "default_ram_alert")]
    pub alert_ram_used_percent: f32,
    #[serde(default = "default_hdd_temp_alert")]
    pub alert_hdd_temp_celsius: f32,
    /// How often (seconds) the process list (top CPU) is refreshed; global CPU/RAM
    /// follow `update_interval_sec`, which is also the effective minimum.
    #[serde(default = "default_processes_interval")]
    pub processes_interval_sec: u64,
    /// Exclude the kiosk's own process from the top process list
    #[serde(default = "default_true")]
    pub exclude_self_from_top: bool,
}

fn default_processes_interval() -> u64 {
    3
}
fn default_sys_interval() -> u64 {
    1
}
fn default_cpu_temp_alert() -> f32 {
    75.0
}
fn default_cpu_alert() -> f32 {
    90.0
}
fn default_ram_alert() -> f32 {
    90.0
}
fn default_hdd_temp_alert() -> f32 {
    50.0
}

impl Default for SystemConfig {
    fn default() -> Self {
        Self {
            update_interval_sec: default_sys_interval(),
            alert_cpu_temp_celsius: default_cpu_temp_alert(),
            alert_cpu_used_percent: default_cpu_alert(),
            alert_ram_used_percent: default_ram_alert(),
            alert_hdd_temp_celsius: default_hdd_temp_alert(),
            processes_interval_sec: default_processes_interval(),
            exclude_self_from_top: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DockerConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_docker_interval")]
    pub update_interval_sec: u64,
    #[serde(default = "default_docker_socket")]
    pub socket_path: String,
}

fn default_docker_interval() -> u64 {
    5
}
fn default_docker_socket() -> String {
    "/var/run/docker.sock".to_string()
}

impl Default for DockerConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            update_interval_sec: default_docker_interval(),
            socket_path: default_docker_socket(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrightnessConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub device_path: String,
    #[serde(default = "default_active_brightness")]
    pub active_percent: u8,
    #[serde(default = "default_standby_brightness")]
    pub standby_percent: u8,
    #[serde(default = "default_true")]
    pub auto_dim_in_standby: bool,
}

fn default_active_brightness() -> u8 {
    80
}
fn default_standby_brightness() -> u8 {
    20
}

impl Default for BrightnessConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            device_path: String::new(),
            active_percent: default_active_brightness(),
            standby_percent: default_standby_brightness(),
            auto_dim_in_standby: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiConfig {
    #[serde(default = "default_icon_style")]
    pub icon_style: String,
    #[serde(default = "default_clock_size")]
    pub clock_size: String,
    #[serde(default = "default_border_style")]
    pub border_style: String,
    #[serde(default = "default_standby_max_width")]
    pub standby_max_width: u16,
    #[serde(default = "default_true")]
    pub standby_show_weather: bool,
    #[serde(default = "default_true")]
    pub standby_show_calendar: bool,
    /// Seconds each screensaver page is shown (0 = do not rotate)
    #[serde(default = "default_standby_rotate")]
    pub standby_rotate_seconds: u64,
    /// Japanese echoes next to labels (requires a font with kanji/kana)
    #[serde(default = "default_false")]
    pub jp_echo: bool,
    /// Alternate rows one step darker (CRT effect; truecolor only)
    #[serde(default = "default_false")]
    pub scanlines: bool,
    /// Low-power profile: system and network every 2 s, processes every 5 s and a
    /// 500 ms UI tick (larger configured intervals are kept).
    /// Applied at startup; the UI tick requires a restart.
    #[serde(default = "default_false")]
    pub low_power: bool,
    /// Paint the theme background instead of using the terminal's
    #[serde(default = "default_true")]
    pub paint_background: bool,
    /// Color depth: "auto", "truecolor", "256" or "16"
    #[serde(default = "default_color_mode")]
    pub color_mode: String,
    /// `q`/`Esc` quit the program (default). For a kiosk under systemd, `false` is
    /// better: otherwise every `q` exits and systemd starts it again.
    #[serde(default = "default_true")]
    pub allow_quit: bool,
    /// User themes directory (`*.yaml`). Defaults to `themes/` next to config.yaml.
    #[serde(default)]
    pub themes_dir: Option<String>,
    /// Amber night palette: "off" (default), "on" or "auto" (scheduled)
    #[serde(default = "default_night_mode")]
    pub night_mode: String,
    /// Start and end of the night schedule ("HH:MM", local time)
    #[serde(default = "default_night_from")]
    pub night_from: String,
    #[serde(default = "default_night_to")]
    pub night_to: String,
    /// Local tab layout: "standard" (cards) or "wall"
    /// (readable from 3 m: large numbers and a node mosaic)
    #[serde(default = "default_layout")]
    pub layout: String,
    /// `q`/`Esc` ask for confirmation before quitting (default: yes)
    #[serde(default = "default_true")]
    pub confirm_quit: bool,
    /// Display profile: "panel" (default) or "vga_ruidoso" (minimal decoration and
    /// higher contrast for noisy VGA output)
    #[serde(default = "default_display")]
    pub display: String,
}

fn default_display() -> String {
    "panel".to_string()
}

fn default_layout() -> String {
    "standard".to_string()
}

fn default_night_mode() -> String {
    "off".to_string()
}
fn default_night_from() -> String {
    "22:30".to_string()
}
fn default_night_to() -> String {
    "07:00".to_string()
}

impl UiConfig {
    /// `night_from`/`night_to` have a valid format ("HH:MM").
    pub fn night_active_parses(&self) -> bool {
        let ok = |s: &str| chrono::NaiveTime::parse_from_str(s.trim(), "%H:%M").is_ok();
        ok(&self.night_from) && ok(&self.night_to)
    }

    /// `vga_ruidoso` profile: plain borders, no rules or echoes, higher contrast.
    pub fn is_vga(&self) -> bool {
        self.display.trim().eq_ignore_ascii_case("vga_ruidoso")
    }

    /// Wall layout on the Local tab.
    pub fn is_wall(&self) -> bool {
        self.layout.trim().eq_ignore_ascii_case("wall")
    }

    /// Whether the night palette applies at this time. With "auto" the schedule may
    /// cross midnight ("22:30" to "07:00"). Malformed times count as "off".
    pub fn night_active(&self, now: chrono::NaiveTime) -> bool {
        match self.night_mode.trim().to_lowercase().as_str() {
            "on" => true,
            "auto" => {
                let parse = |s: &str| chrono::NaiveTime::parse_from_str(s.trim(), "%H:%M").ok();
                match (parse(&self.night_from), parse(&self.night_to)) {
                    (Some(from), Some(to)) if from <= to => now >= from && now < to,
                    (Some(from), Some(to)) => now >= from || now < to,
                    _ => false,
                }
            }
            _ => false,
        }
    }
}

fn default_color_mode() -> String {
    "auto".to_string()
}

fn default_standby_rotate() -> u64 {
    15
}

fn default_icon_style() -> String {
    "nerd_fonts".to_string()
}
fn default_clock_size() -> String {
    "large".to_string()
}
fn default_border_style() -> String {
    "rounded".to_string()
}
fn default_standby_max_width() -> u16 {
    88
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            icon_style: default_icon_style(),
            clock_size: default_clock_size(),
            border_style: default_border_style(),
            standby_max_width: default_standby_max_width(),
            standby_show_weather: true,
            standby_show_calendar: true,
            standby_rotate_seconds: default_standby_rotate(),
            jp_echo: false,
            scanlines: false,
            low_power: false,
            paint_background: true,
            color_mode: default_color_mode(),
            allow_quit: true,
            themes_dir: None,
            night_mode: default_night_mode(),
            night_from: default_night_from(),
            night_to: default_night_to(),
            layout: default_layout(),
            confirm_quit: true,
            display: default_display(),
        }
    }
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            screensaver_timeout_seconds: default_screensaver_timeout(),
            use_nerd_fonts: default_false(),
            theme: default_theme(),
            language: default_language(),
            weather: WeatherConfig::default(),
            calendar: CalendarConfig::default(),
            storage: StorageConfig::default(),
            network: NetworkConfig::default(),
            system: SystemConfig::default(),
            brightness: BrightnessConfig::default(),
            docker: DockerConfig::default(),
            ui: UiConfig::default(),
            remote_nodes: RemoteNodesConfig::default(),
            agent: AgentConfig::default(),
            addons: AddonsConfig::default(),
            assistant: AssistantConfig::default(),
            log_file: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AddonsConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Legacy mode: standalone scripts (api 0). Kiosk only.
    #[serde(default = "default_addons_dir")]
    pub directory: String,
    /// Default interval (s) for addons that do not set their own, and how often
    /// addons are rediscovered (manifests and addons.d/)
    #[serde(default = "default_addons_interval")]
    pub update_interval_sec: u64,
    #[serde(default)]
    pub custom_addons: Vec<CustomAddonConfig>,
    /// Host activations: `<id>.yaml` (owned by the host; deploy only touches the ones
    /// marked `# gestionado-por: sentinux-deploy`)
    #[serde(default = "default_addons_enabled_dir")]
    pub enabled_dir: String,
    /// v1 addon catalog (`<id>/addon.yaml`), replaced by deploy
    #[serde(default = "default_addons_catalog_dir")]
    pub catalog_dir: String,
    /// User the addons run as (unix). Unset: the process user. The user must exist
    /// on the host.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_as: Option<String>,
    /// Maximum number of addons running at the same time
    #[serde(default = "default_addons_concurrency")]
    pub max_concurrency: usize,
}

fn default_addons_dir() -> String {
    "addons.d".to_string()
}
fn default_addons_interval() -> u64 {
    10
}
fn default_addons_enabled_dir() -> String {
    "/etc/sentinux/addons.enabled.d".to_string()
}
fn default_addons_catalog_dir() -> String {
    "/opt/sentinux/addons".to_string()
}
fn default_addons_concurrency() -> usize {
    2
}

impl Default for AddonsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            directory: default_addons_dir(),
            update_interval_sec: default_addons_interval(),
            custom_addons: Vec::new(),
            enabled_dir: default_addons_enabled_dir(),
            catalog_dir: default_addons_catalog_dir(),
            run_as: None,
            max_concurrency: default_addons_concurrency(),
        }
    }
}

/// Addon declared in config.yaml. `command` accepts a string (split on spaces, no
/// quoting) or an array, run without a shell.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomAddonConfig {
    pub id: String,
    pub name: String,
    pub command: crate::addons::CommandSpec,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "crate::addons::is_default_kind")]
    pub kind: crate::models::AddonKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interval_sec: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_output_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_session_sec: Option<u64>,
    #[serde(default, skip_serializing_if = "crate::addons::EnvSpec::is_empty")]
    pub env: crate::addons::EnvSpec,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteNodesConfig {
    #[serde(default = "default_false")]
    pub enabled: bool,
    #[serde(default = "default_remote_interval")]
    pub update_interval_sec: u64,
    #[serde(default = "default_remote_timeout")]
    pub timeout_ms: u64,
    #[serde(default)]
    pub servers: Vec<RemoteServerConfig>,
}

fn default_remote_interval() -> u64 {
    5
}
fn default_remote_timeout() -> u64 {
    1200
}

impl Default for RemoteNodesConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            update_interval_sec: default_remote_interval(),
            timeout_ms: default_remote_timeout(),
            servers: Vec::new(),
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct RemoteServerConfig {
    pub id: String,
    pub name: String,
    pub address: String,
    #[serde(default = "default_true")]
    pub alert_on_disconnect: bool,
    /// Bearer token required by the remote agent (`agent.api_token` on that server)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
}

// Manual Debug so the token never shows up in logs
impl std::fmt::Debug for RemoteServerConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RemoteServerConfig")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("address", &self.address)
            .field("alert_on_disconnect", &self.alert_on_disconnect)
            .field("token", &self.token.as_ref().map(|_| "***"))
            .finish()
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct AgentConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_agent_port")]
    pub port: u16,
    #[serde(default = "default_agent_bind")]
    pub bind_address: String,
    /// When set, /api/status and /api/feed require `Authorization: Bearer <token>`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_token: Option<String>,
    /// Token separate from the read token, required by POST /api/action and /api/ask.
    /// Without it, POST routes answer 403 (`api_token` never authorizes writes).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub write_token: Option<String>,
    /// Assistant feed JSON file served at /api/feed
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feed_file: Option<String>,
    /// JSONL file where POST /api/action appends confirmations (ack/done).
    /// Without it, the route answers 404.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actions_file: Option<String>,
    /// Question proxy to the local gateway (OpenClaw) at POST /api/ask.
    /// Without it, the route answers 404.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ask: Option<AskConfig>,
    /// Allows starting with a non-loopback `bind_address` and NO `api_token`.
    /// By default the agent refuses (anyone on the network could read the metrics).
    #[serde(default)]
    pub allow_insecure_no_token: bool,
}

/// `agent.ask` settings: where to forward assistant questions
#[derive(Clone, Serialize, Deserialize)]
pub struct AskConfig {
    /// OpenAI-compatible endpoint URL; only loopback hosts are accepted
    #[serde(default = "default_ask_url")]
    pub url: String,
    /// Gateway bearer token (never printed)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    #[serde(default = "default_ask_model")]
    pub model: String,
    #[serde(default = "default_ask_timeout")]
    pub timeout_sec: u64,
    #[serde(default = "default_ask_system_prompt")]
    pub system_prompt: String,
}

// Manual Debug so the token never shows up in logs
impl std::fmt::Debug for AskConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AskConfig")
            .field("url", &self.url)
            .field("token", &self.token.as_ref().map(|_| "***"))
            .field("model", &self.model)
            .field("timeout_sec", &self.timeout_sec)
            .finish_non_exhaustive()
    }
}

fn default_ask_url() -> String {
    "http://127.0.0.1:18789/v1/chat/completions".to_string()
}
fn default_ask_model() -> String {
    "openclaw".to_string()
}
fn default_ask_timeout() -> u64 {
    90
}
fn default_ask_system_prompt() -> String {
    "Answer in the language of the question, briefly (max 12 lines), plain text without markdown."
        .to_string()
}

// Manual Debug so tokens never show up in logs
impl std::fmt::Debug for AgentConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AgentConfig")
            .field("enabled", &self.enabled)
            .field("port", &self.port)
            .field("bind_address", &self.bind_address)
            .field("api_token", &self.api_token.as_ref().map(|_| "***"))
            .field("write_token", &self.write_token.as_ref().map(|_| "***"))
            .field("feed_file", &self.feed_file)
            .field("actions_file", &self.actions_file)
            .field("ask", &self.ask)
            .field("allow_insecure_no_token", &self.allow_insecure_no_token)
            .finish()
    }
}

fn default_agent_port() -> u16 {
    9095
}
fn default_agent_bind() -> String {
    "0.0.0.0".to_string()
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            port: default_agent_port(),
            bind_address: default_agent_bind(),
            api_token: None,
            write_token: None,
            feed_file: None,
            actions_file: None,
            ask: None,
            allow_insecure_no_token: false,
        }
    }
}

/// "Assistant" view: reads the feed (/api/feed) from one of the remote nodes
#[derive(Clone, Serialize, Deserialize)]
pub struct AssistantConfig {
    #[serde(default = "default_false")]
    pub enabled: bool,
    /// `id` of the server in `remote_nodes.servers` whose agent serves the feed
    #[serde(default)]
    pub node_id: String,
    #[serde(default = "default_assistant_interval")]
    pub update_interval_sec: u64,
    /// Write token (the node's `agent.write_token`) for ack/done and questions.
    /// Without it the kiosk is read-only: actions are disabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub write_token: Option<String>,
}

// Manual Debug so the token never shows up in logs
impl std::fmt::Debug for AssistantConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AssistantConfig")
            .field("enabled", &self.enabled)
            .field("node_id", &self.node_id)
            .field("update_interval_sec", &self.update_interval_sec)
            .field("write_token", &self.write_token.as_ref().map(|_| "***"))
            .finish()
    }
}

fn default_assistant_interval() -> u64 {
    60
}

impl Default for AssistantConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            node_id: String::new(),
            update_interval_sec: default_assistant_interval(),
            write_token: None,
        }
    }
}

impl AppConfig {
    pub fn is_nerd_fonts(&self) -> bool {
        self.use_nerd_fonts || self.ui.icon_style.to_lowercase() == "nerd_fonts"
    }

    pub fn is_ascii_only(&self) -> bool {
        !self.use_nerd_fonts && self.ui.icon_style.to_lowercase() == "ascii"
    }

    /// Loads the config. If the file does not exist, returns the defaults (first run);
    /// if it exists but cannot be read or parsed, returns the error **without** falling
    /// back to defaults, so nobody saves over it and loses nodes/tokens.
    ///
    /// As root, the file must be owned by root and not writable by group or others
    /// (see [`config_trust_error`]): config.yaml can declare `custom_addons`, which run
    /// with the process privileges. Without this check, `sudo sentinux` in someone
    /// else's directory would run another user's commands. The check is done on the
    /// already opened descriptor (no race between check and read).
    pub fn load<P: AsRef<Path>>(path: P) -> Result<Self, ConfigLoadError> {
        use std::io::Read;
        let path = path.as_ref();
        let err = |message: String| ConfigLoadError {
            path: path.display().to_string(),
            message,
        };
        let mut file = match fs::File::open(path) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(err(e.to_string())),
        };
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let md = file.metadata().map_err(|e| err(e.to_string()))?;
            // SAFETY: geteuid has no preconditions
            let euid = unsafe { libc::geteuid() };
            if let Some(msg) = config_trust_error(md.uid(), md.mode(), euid) {
                return Err(err(msg));
            }
        }
        let mut content = String::new();
        file.read_to_string(&mut content)
            .map_err(|e| err(e.to_string()))?;
        serde_yaml::from_str(&content).map_err(|e| err(e.to_string()))
    }

    /// Like [`AppConfig::load`] but falls back to defaults on any error. Only for tools
    /// and tests: the kiosk and the agent use `load`.
    pub fn load_or_default<P: AsRef<Path>>(path: P) -> Self {
        Self::load(path).unwrap_or_default()
    }

    /// Saves atomically: writes a 0600 temp file in the same directory, fsyncs it and
    /// renames it over the target (plus a directory fsync on unix). A power cut leaves
    /// either the old or the new file, never a half-written one.
    /// Note: serde does not preserve comments from the original YAML.
    pub fn save<P: AsRef<Path>>(&self, path: P) -> anyhow::Result<()> {
        let content = serde_yaml::to_string(self)?;
        write_atomic(path.as_ref(), content.as_bytes())
    }
}

/// Trust rule for config.yaml (pure function). It only applies when the process runs
/// as root (`euid == 0`): the file must be owned by root and not writable by group or
/// others. For any other user nothing is required (`custom_addons` run with that
/// user's own privileges).
#[cfg_attr(not(unix), allow(dead_code))]
pub fn config_trust_error(owner_uid: u32, mode: u32, euid: u32) -> Option<String> {
    if euid != 0 {
        return None;
    }
    if owner_uid != 0 {
        return Some(format!(
            "running as root and the file is owned by uid {owner_uid}; it must be owned by root \
             (not loaded: it could declare custom_addons)"
        ));
    }
    if mode & 0o022 != 0 {
        return Some(format!(
            "running as root and the file is writable by group or others (mode {:o}); \
             use chmod 600 (not loaded: it could declare custom_addons)",
            mode & 0o7777
        ));
    }
    None
}

/// Error loading config.yaml (the file exists but is not valid).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigLoadError {
    pub path: String,
    pub message: String,
}

impl std::fmt::Display for ConfigLoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.path, self.message)
    }
}

impl std::error::Error for ConfigLoadError {}

/// Writes `data` to `path` via temp file + fsync + rename. The temp file is created
/// with 0600 (it holds tokens) and `create_new` (follows no links, overwrites nothing).
pub fn write_atomic(path: &Path, data: &[u8]) -> anyhow::Result<()> {
    use std::io::Write;
    let dir = match path.parent() {
        Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
        _ => std::path::PathBuf::from("."),
    };
    let file_name = path.file_name().map_or_else(
        || "config.yaml".to_string(),
        |n| n.to_string_lossy().to_string(),
    );
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    let tmp = dir.join(format!(".{file_name}.tmp-{}-{nonce}", std::process::id()));

    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let result = (|| -> anyhow::Result<()> {
        let mut file = opts.open(&tmp)?;
        #[cfg(unix)]
        {
            // In case the umask left other bits
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(fs::Permissions::from_mode(0o600))?;
        }
        file.write_all(data)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)?;
        #[cfg(unix)]
        if let Ok(d) = fs::File::open(&dir) {
            let _ = d.sync_all();
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn example_config_yaml_parses() {
        let cfg: AppConfig = serde_yaml::from_str(include_str!("../config.yaml")).unwrap();
        assert_eq!(cfg.agent.port, 9095);
        assert!(cfg.agent.api_token.is_none());
        assert_eq!(cfg.ui.standby_rotate_seconds, 15);
        assert!(!cfg.assistant.enabled);
    }

    #[test]
    fn new_keys_parse_from_yaml() {
        let yaml = "agent:\n  api_token: abc\n  feed_file: /var/lib/sentinux/feed.json\nremote_nodes:\n  servers:\n    - id: o\n      name: O\n      address: 10.0.0.4:9095\n      token: abc\nassistant:\n  enabled: true\n  node_id: o\n";
        let cfg: AppConfig = serde_yaml::from_str(yaml).unwrap();
        assert_eq!(cfg.agent.api_token.as_deref(), Some("abc"));
        assert_eq!(cfg.remote_nodes.servers[0].token.as_deref(), Some("abc"));
        assert_eq!(cfg.assistant.update_interval_sec, 60);
        assert!(cfg.agent.write_token.is_none());
        assert!(cfg.assistant.write_token.is_none());
    }

    #[test]
    fn debug_masks_all_tokens() {
        let yaml = "agent:
  api_token: READ1
  write_token: WRITE2
remote_nodes:
  servers:
    - id: o
      name: O
      address: a:1
      token: READ3
assistant:
  write_token: WRITE4
";
        let cfg: AppConfig = serde_yaml::from_str(yaml).unwrap();
        assert_eq!(cfg.agent.write_token.as_deref(), Some("WRITE2"));
        assert_eq!(cfg.assistant.write_token.as_deref(), Some("WRITE4"));
        let dbg = format!("{cfg:?}");
        for t in ["READ1", "WRITE2", "READ3", "WRITE4"] {
            assert!(!dbg.contains(t), "{t} leaked in Debug");
        }
    }

    #[cfg(unix)]
    #[test]
    fn save_writes_0600() {
        use std::os::unix::fs::PermissionsExt;
        let p = std::env::temp_dir().join(format!("sentinux-cfg-{}.yaml", std::process::id()));
        let _ = fs::remove_file(&p);
        AppConfig::default().save(&p).unwrap();
        let mode = fs::metadata(&p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let _ = fs::remove_file(&p);
    }

    fn tmp_dir(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("sentinux-cfg-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn atomic_save_replaces_content_and_leaves_no_temp() {
        let d = tmp_dir("atomic");
        let p = d.join("config.yaml");
        fs::write(&p, "theme: old\n").unwrap();
        let cfg = AppConfig {
            theme: "mocha".into(),
            ..AppConfig::default()
        };
        cfg.save(&p).unwrap();
        assert_eq!(AppConfig::load(&p).unwrap().theme, "mocha");
        let leftovers = fs::read_dir(&d)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp-"))
            .count();
        assert_eq!(leftovers, 0, "leftover temp files");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn defaults_are_english_and_have_no_site_specific_mounts() {
        let c = AppConfig::default();
        assert_eq!(c.language, "en");
        assert_eq!(c.storage.mounts.len(), 1);
        assert_eq!(c.storage.mounts[0].path, "/");
        assert!(!c.storage.mounts[0].is_network);
    }

    #[test]
    fn load_missing_file_is_default_but_invalid_yaml_is_an_error() {
        let d = tmp_dir("invalid");
        assert_eq!(
            AppConfig::load(d.join("missing.yaml")).unwrap().theme,
            "sec9"
        );

        let p = d.join("config.yaml");
        let broken = "remote_nodes:\n  servers: [ {id: o, name: O\n";
        fs::write(&p, broken).unwrap();
        let err = AppConfig::load(&p).unwrap_err();
        assert!(err.to_string().contains("config.yaml"), "{err}");
        // Loading does not touch the file
        assert_eq!(fs::read_to_string(&p).unwrap(), broken);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn config_trust_only_applies_to_root() {
        // Regular user: nothing required (their addons run with their privileges)
        assert_eq!(config_trust_error(1000, 0o100666, 1000), None);
        assert_eq!(config_trust_error(0, 0o100666, 1000), None);
        // Root: root-owned file without group/other write
        assert_eq!(config_trust_error(0, 0o100600, 0), None);
        assert_eq!(config_trust_error(0, 0o100644, 0), None);
        // Root: file owned by another user (e.g. `sudo sentinux` in someone else's directory)
        let e = config_trust_error(1000, 0o100600, 0).unwrap();
        assert!(e.contains("uid 1000"), "{e}");
        // Root: root-owned but writable by group or others
        assert!(config_trust_error(0, 0o100664, 0).unwrap().contains("664"));
        assert!(config_trust_error(0, 0o100646, 0).is_some());
    }

    #[cfg(unix)]
    #[test]
    fn load_checks_trust_on_the_open_file() {
        use std::os::unix::fs::PermissionsExt;
        // SAFETY: geteuid has no preconditions
        let root = unsafe { libc::geteuid() } == 0;
        let d = tmp_dir("trust");
        let p = d.join("config.yaml");
        fs::write(&p, "theme: mocha\n").unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o666)).unwrap();
        let r = AppConfig::load(&p);
        if root {
            // As root, a config.yaml writable by others is not loaded
            let e = r.unwrap_err();
            assert!(e.to_string().contains("666"), "{e}");
        } else {
            assert_eq!(r.unwrap().theme, "mocha");
        }
        fs::set_permissions(&p, fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(AppConfig::load(&p).unwrap().theme, "mocha");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn new_runtime_fields_default_for_old_configs() {
        let cfg: AppConfig = serde_yaml::from_str("ui:\n  clock_size: large\n").unwrap();
        assert!(cfg.ui.allow_quit);
        assert!(cfg.log_file.is_none());
        let cfg: AppConfig = serde_yaml::from_str("ui:\n  allow_quit: false\n").unwrap();
        assert!(!cfg.ui.allow_quit);
        assert_eq!(cfg.ui.night_mode, "off");
        assert!(cfg.ui.themes_dir.is_none());
    }

    #[test]
    fn night_schedule_crosses_midnight() {
        let t = |s: &str| chrono::NaiveTime::parse_from_str(s, "%H:%M").unwrap();
        let mut ui = UiConfig::default();
        assert!(!ui.night_active(t("23:00")), "off by default");
        ui.night_mode = "on".into();
        assert!(ui.night_active(t("12:00")));
        ui.night_mode = "auto".into();
        assert!(ui.night_active(t("23:00")) && ui.night_active(t("06:59")));
        assert!(!ui.night_active(t("07:00")) && !ui.night_active(t("12:00")));
        ui.night_from = "01:00".into();
        ui.night_to = "05:00".into();
        assert!(ui.night_active(t("03:00")) && !ui.night_active(t("23:00")));
        ui.night_from = "25:99".into();
        assert!(!ui.night_active(t("03:00")), "invalid time = off");
    }
}
