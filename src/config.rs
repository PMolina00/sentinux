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

    /// Archivo donde el kiosk anota avisos de ejecución (clima sin red, fallos
    /// del teclado, recargas). Sin definir no se escribe nada: los avisos solo
    /// quedan en memoria/pantalla (nunca se imprimen encima de la TUI).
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
    "es".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WeatherConfig {
    /// Desactivado por defecto: al activarlo se consulta api.open-meteo.com
    /// (sale a Internet con las coordenadas configuradas).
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

// Sin ciudad por defecto; coordenadas neutras de ejemplo (Real Observatorio de
// Greenwich, meridiano 0). Hay que configurarlas al activar el clima.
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
    vec![
        MountConfig {
            path: "/".to_string(),
            label: "OS (Local)".to_string(),
            is_network: false,
        },
        MountConfig {
            path: "/mnt/storage".to_string(),
            label: "NAS Storage (Network)".to_string(),
            is_network: true,
        },
    ]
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
    /// Cada cuántos segundos se refrescan los procesos (top de CPU); CPU/RAM
    /// globales siguen el `update_interval_sec`. Mínimo efectivo: ese intervalo.
    #[serde(default = "default_processes_interval")]
    pub processes_interval_sec: u64,
    /// Excluir el propio proceso del kiosk del top de procesos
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
    /// Segundos que se muestra cada página del salvapantallas (0 = no rotar)
    #[serde(default = "default_standby_rotate")]
    pub standby_rotate_seconds: u64,
    /// Ecos japoneses junto a los rótulos (requiere fuente con kanji/kana)
    #[serde(default = "default_false")]
    pub jp_echo: bool,
    /// Filas alternas un paso más oscuras (efecto CRT; solo en truecolor)
    #[serde(default = "default_false")]
    pub scanlines: bool,
    /// Perfil de bajo consumo: sistema y red cada 2 s, procesos cada 5 s y tick
    /// de UI de 500 ms (los intervalos configurados mayores se respetan).
    /// Se aplica al arrancar; el tick de UI requiere reiniciar.
    #[serde(default = "default_false")]
    pub low_power: bool,
    /// Pintar el fondo del tema en lugar de usar el del terminal
    #[serde(default = "default_true")]
    pub paint_background: bool,
    /// Profundidad de color: "auto", "truecolor", "256" o "16"
    #[serde(default = "default_color_mode")]
    pub color_mode: String,
    /// `q`/`Esc` cierran el programa (por defecto). En un kiosk bajo systemd
    /// conviene `false`: si no, cada `q` sale y systemd lo vuelve a lanzar.
    #[serde(default = "default_true")]
    pub allow_quit: bool,
    /// Carpeta de temas de usuario (`*.yaml`). Por defecto `themes/` junto a
    /// config.yaml.
    #[serde(default)]
    pub themes_dir: Option<String>,
    /// Paleta nocturna ámbar: "off" (defecto), "on" o "auto" (por horario)
    #[serde(default = "default_night_mode")]
    pub night_mode: String,
    /// Inicio y fin del horario nocturno ("HH:MM", hora local)
    #[serde(default = "default_night_from")]
    pub night_from: String,
    #[serde(default = "default_night_to")]
    pub night_to: String,
    /// Distribución de la pestaña Local: "standard" (tarjetas) o "wall"
    /// (lectura a 3 m: números grandes y mosaico de nodos)
    #[serde(default = "default_layout")]
    pub layout: String,
    /// `q`/`Esc` piden confirmación antes de salir (por defecto sí)
    #[serde(default = "default_true")]
    pub confirm_quit: bool,
    /// Perfil de pantalla: "panel" (defecto) o "vga_ruidoso" (decoración
    /// mínima y más contraste para VGA con ruido)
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
    /// `night_from`/`night_to` tienen formato válido ("HH:MM").
    pub fn night_active_parses(&self) -> bool {
        let ok = |s: &str| chrono::NaiveTime::parse_from_str(s.trim(), "%H:%M").is_ok();
        ok(&self.night_from) && ok(&self.night_to)
    }

    /// Perfil `vga_ruidoso`: bordes simples, sin reglas ni ecos, más contraste.
    pub fn is_vga(&self) -> bool {
        self.display.trim().eq_ignore_ascii_case("vga_ruidoso")
    }

    /// Vista pared en la pestaña Local.
    pub fn is_wall(&self) -> bool {
        self.layout.trim().eq_ignore_ascii_case("wall")
    }

    /// ¿Corresponde la paleta nocturna a esta hora? Con "auto" el horario
    /// puede cruzar la medianoche ("22:30" a "07:00"). Horas mal escritas
    /// equivalen a "off".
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
    /// Modo legado: scripts sueltos (api 0). Solo en el kiosk.
    #[serde(default = "default_addons_dir")]
    pub directory: String,
    /// Intervalo por defecto (s) de los addons que no fijan el suyo, y cada
    /// cuánto se vuelven a descubrir (manifiestos y addons.d/)
    #[serde(default = "default_addons_interval")]
    pub update_interval_sec: u64,
    #[serde(default)]
    pub custom_addons: Vec<CustomAddonConfig>,
    /// Activaciones del host: `<id>.yaml` (propiedad del host; el deploy solo
    /// toca las que llevan `# gestionado-por: sentinux-deploy`)
    #[serde(default = "default_addons_enabled_dir")]
    pub enabled_dir: String,
    /// Catálogo de addons v1 (`<id>/addon.yaml`), lo reemplaza el deploy
    #[serde(default = "default_addons_catalog_dir")]
    pub catalog_dir: String,
    /// Usuario con el que se ejecutan los addons (unix). Sin valor: el del
    /// proceso, como siempre. Requiere crear el usuario en el host.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_as: Option<String>,
    /// Addons ejecutándose a la vez como máximo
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

/// Addon declarado en config.yaml. `command` acepta el string de siempre
/// (partido por espacios, sin comillas) o un array sin shell.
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
    /// Token bearer que exige el agente remoto (`agent.api_token` en ese servidor)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
}

// Debug manual para que el token nunca aparezca en logs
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
    /// Si está definido, /api/status y /api/feed exigen `Authorization: Bearer <token>`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_token: Option<String>,
    /// Token distinto del de lectura: lo exigen POST /api/action y /api/ask.
    /// Sin esto, las rutas POST responden 403 (el `api_token` no autoriza escrituras).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub write_token: Option<String>,
    /// Archivo JSON del feed del asistente que se sirve en /api/feed
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feed_file: Option<String>,
    /// Archivo JSONL donde POST /api/action agrega las confirmaciones (ack/done).
    /// Sin esto, la ruta responde 404.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actions_file: Option<String>,
    /// Proxy de preguntas al gateway local (OpenClaw) en POST /api/ask.
    /// Sin esto, la ruta responde 404.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ask: Option<AskConfig>,
    /// Permite arrancar con `bind_address` no loopback y SIN `api_token`.
    /// Por defecto el agente se niega (cualquiera en la red leería las métricas).
    #[serde(default)]
    pub allow_insecure_no_token: bool,
}

/// Configuración de `agent.ask`: a dónde reenviar las preguntas del asistente
#[derive(Clone, Serialize, Deserialize)]
pub struct AskConfig {
    /// URL del endpoint OpenAI-compatible; solo se aceptan hosts loopback
    #[serde(default = "default_ask_url")]
    pub url: String,
    /// Token Bearer del gateway (nunca se imprime)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    #[serde(default = "default_ask_model")]
    pub model: String,
    #[serde(default = "default_ask_timeout")]
    pub timeout_sec: u64,
    #[serde(default = "default_ask_system_prompt")]
    pub system_prompt: String,
}

// Debug manual para que el token nunca aparezca en logs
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

// Debug manual para que los tokens nunca aparezcan en logs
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

/// Vista "Asistente": lee el feed (/api/feed) de uno de los nodos remotos
#[derive(Clone, Serialize, Deserialize)]
pub struct AssistantConfig {
    #[serde(default = "default_false")]
    pub enabled: bool,
    /// `id` del servidor en `remote_nodes.servers` cuyo agente sirve el feed
    #[serde(default)]
    pub node_id: String,
    #[serde(default = "default_assistant_interval")]
    pub update_interval_sec: u64,
    /// Token de escritura (`agent.write_token` del nodo) para ack/done y preguntas.
    /// Sin esto, el kiosk solo lee: las acciones quedan deshabilitadas.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub write_token: Option<String>,
}

// Debug manual para que el token nunca aparezca en logs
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

    /// Carga la configuración. Si el archivo no existe devuelve los valores por
    /// defecto (primer arranque); si existe pero no se puede leer o parsear
    /// devuelve el error **sin** caer a los valores por defecto, para que nadie
    /// guarde encima y pierda nodos/tokens.
    ///
    /// Como root, el archivo debe ser de root y no escribible por grupo ni otros
    /// (ver [`config_trust_error`]): config.yaml puede declarar `custom_addons`,
    /// que se ejecutan con los privilegios del proceso. Sin esta comprobación,
    /// `sudo sentinux` en una carpeta ajena ejecutaría comandos de otro usuario.
    /// Se comprueba sobre el descriptor ya abierto (sin carrera entre comprobar y leer).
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
            // SAFETY: geteuid no tiene precondiciones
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

    /// Como [`AppConfig::load`] pero con los valores por defecto ante cualquier
    /// error. Solo para herramientas y tests: el kiosk y el agente usan `load`.
    pub fn load_or_default<P: AsRef<Path>>(path: P) -> Self {
        Self::load(path).unwrap_or_default()
    }

    /// Guarda de forma atómica: escribe un temporal 0600 en el mismo directorio,
    /// hace fsync y lo renombra encima del destino (y fsync del directorio en
    /// unix). Un corte de luz deja el archivo viejo o el nuevo, nunca uno a medias.
    /// Nota: serde no conserva los comentarios del YAML original.
    pub fn save<P: AsRef<Path>>(&self, path: P) -> anyhow::Result<()> {
        let content = serde_yaml::to_string(self)?;
        write_atomic(path.as_ref(), content.as_bytes())
    }
}

/// Regla de confianza de config.yaml (función pura, probada abajo). Solo se
/// aplica cuando el proceso corre como root (`euid == 0`): el archivo debe ser
/// de root y sin escritura de grupo u otros. Con otro usuario no se exige nada
/// (los `custom_addons` corren con sus propios privilegios).
#[cfg_attr(not(unix), allow(dead_code))]
pub fn config_trust_error(owner_uid: u32, mode: u32, euid: u32) -> Option<String> {
    if euid != 0 {
        return None;
    }
    if owner_uid != 0 {
        return Some(format!(
            "se ejecuta como root y el archivo pertenece al uid {owner_uid}; debe ser de root \
             (no se carga: podría declarar custom_addons)"
        ));
    }
    if mode & 0o022 != 0 {
        return Some(format!(
            "se ejecuta como root y el archivo es escribible por grupo u otros (modo {:o}); \
             usa chmod 600 (no se carga: podría declarar custom_addons)",
            mode & 0o7777
        ));
    }
    None
}

/// Error al cargar config.yaml (el archivo existe pero no es válido).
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

/// Escribe `data` en `path` vía temporal + fsync + rename. El temporal se crea
/// con 0600 (guarda tokens) y con `create_new` (no sigue enlaces ni pisa nada).
pub fn write_atomic(path: &Path, data: &[u8]) -> anyhow::Result<()> {
    use std::io::Write;
    let dir = match path.parent() {
        Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
        _ => std::path::PathBuf::from("."),
    };
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "config.yaml".to_string());
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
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
            // Por si la umask dejó otros bits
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
  api_token: LEER1
  write_token: ESCR2
remote_nodes:
  servers:
    - id: o
      name: O
      address: a:1
      token: LEER3
assistant:
  write_token: ESCR4
";
        let cfg: AppConfig = serde_yaml::from_str(yaml).unwrap();
        assert_eq!(cfg.agent.write_token.as_deref(), Some("ESCR2"));
        assert_eq!(cfg.assistant.write_token.as_deref(), Some("ESCR4"));
        let dbg = format!("{cfg:?}");
        for t in ["LEER1", "ESCR2", "LEER3", "ESCR4"] {
            assert!(!dbg.contains(t), "{t} filtrado en Debug");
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
        fs::write(&p, "theme: viejo\n").unwrap();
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
        assert_eq!(leftovers, 0, "temporales sin borrar");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn load_missing_file_is_default_but_invalid_yaml_is_an_error() {
        let d = tmp_dir("invalid");
        assert_eq!(
            AppConfig::load(d.join("no-existe.yaml")).unwrap().theme,
            "sec9"
        );

        let p = d.join("config.yaml");
        let broken = "remote_nodes:\n  servers: [ {id: o, name: O\n";
        fs::write(&p, broken).unwrap();
        let err = AppConfig::load(&p).unwrap_err();
        assert!(err.to_string().contains("config.yaml"), "{err}");
        // Cargar no toca el archivo
        assert_eq!(fs::read_to_string(&p).unwrap(), broken);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn config_trust_only_applies_to_root() {
        // Usuario normal: no se exige nada (sus addons corren con sus privilegios)
        assert_eq!(config_trust_error(1000, 0o100666, 1000), None);
        assert_eq!(config_trust_error(0, 0o100666, 1000), None);
        // Root: archivo de root sin escritura de grupo/otros
        assert_eq!(config_trust_error(0, 0o100600, 0), None);
        assert_eq!(config_trust_error(0, 0o100644, 0), None);
        // Root: archivo de otro usuario (p. ej. `sudo sentinux` en una carpeta ajena)
        let e = config_trust_error(1000, 0o100600, 0).unwrap();
        assert!(e.contains("uid 1000"), "{e}");
        // Root: archivo de root pero escribible por grupo u otros
        assert!(config_trust_error(0, 0o100664, 0).unwrap().contains("664"));
        assert!(config_trust_error(0, 0o100646, 0).is_some());
    }

    #[cfg(unix)]
    #[test]
    fn load_checks_trust_on_the_open_file() {
        use std::os::unix::fs::PermissionsExt;
        // SAFETY: geteuid no tiene precondiciones
        let root = unsafe { libc::geteuid() } == 0;
        let d = tmp_dir("trust");
        let p = d.join("config.yaml");
        fs::write(&p, "theme: mocha\n").unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o666)).unwrap();
        let r = AppConfig::load(&p);
        if root {
            // Como root, un config.yaml escribible por otros no se carga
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
        assert!(!ui.night_active(t("23:00")), "off por defecto");
        ui.night_mode = "on".into();
        assert!(ui.night_active(t("12:00")));
        ui.night_mode = "auto".into();
        assert!(ui.night_active(t("23:00")) && ui.night_active(t("06:59")));
        assert!(!ui.night_active(t("07:00")) && !ui.night_active(t("12:00")));
        ui.night_from = "01:00".into();
        ui.night_to = "05:00".into();
        assert!(ui.night_active(t("03:00")) && !ui.night_active(t("23:00")));
        ui.night_from = "25:99".into();
        assert!(!ui.night_active(t("03:00")), "hora inválida = off");
    }
}
