//! Sistema de addons v1 (ver ADDONS_GUIDE.md y docs/dev/addons.md).
//!
//! - [`discover`]: arma la lista de addons a partir de las activaciones del host
//!   (`/etc/sentinux/addons.enabled.d/<id>.yaml` → `/opt/sentinux/addons/<id>/addon.yaml`),
//!   de `custom_addons` del config y de los scripts legados de `addons.d/`.
//! - [`exec`]: ejecución acotada (entorno limpio, stdin nulo, tope de salida,
//!   timeout que mata el grupo de procesos, semáforo de concurrencia).
//! - [`view`]: "ceder la pantalla" a un addon `kind: view`.
//!
//! El núcleo no conoce ningún addon concreto: solo este contrato.

pub mod discover;
pub mod exec;
pub mod view;

#[cfg(test)]
mod ui_tests;

/// Pruebas de los addons de datos del repo (`addons/`) con fixtures.
#[cfg(all(test, unix))]
mod script_tests;

use crate::models::AddonKind;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

/// Versión del contrato que entiende este núcleo (0 = legado, sin manifiesto).
pub const API_VERSION: u32 = 1;

/// Límites que impone el núcleo (lo que pida el manifiesto se acota a esto).
pub mod limits {
    use std::time::Duration;
    pub const MIN_INTERVAL: Duration = Duration::from_secs(2);
    pub const MAX_INTERVAL: Duration = Duration::from_secs(86_400);
    pub const MIN_TIMEOUT: Duration = Duration::from_millis(100);
    pub const MAX_TIMEOUT: Duration = Duration::from_millis(30_000);
    /// El de siempre (antes fijo en el código)
    pub const DEFAULT_TIMEOUT: Duration = Duration::from_millis(2_000);
    pub const MIN_OUTPUT: usize = 1024;
    pub const MAX_OUTPUT: usize = 1024 * 1024;
    pub const DEFAULT_OUTPUT: usize = 16 * 1024;
    /// Lo que se guarda de stderr (el resto se lee y se descarta)
    pub const MAX_STDERR: usize = 4 * 1024;
    pub const MIN_CONCURRENCY: usize = 1;
    pub const MAX_CONCURRENCY: usize = 16;
    /// Tope de una sesión de vista, aunque el manifiesto pida más
    pub const MAX_SESSION: Duration = Duration::from_secs(24 * 3600);
    /// Tope de memoria virtual (RLIMIT_AS) por defecto de un addon de datos
    /// de manifiesto; `max_memory_mb: 0` lo quita.
    pub const DEFAULT_MEMORY_MB: u64 = 1024;
    pub const MIN_MEMORY_MB: u64 = 16;
    pub const MAX_MEMORY_MB: u64 = 65_536;
    /// Tope de procesos (RLIMIT_NPROC); por defecto sin tope. OJO: cuenta los
    /// procesos de TODO el uid, no solo los del addon.
    pub const MAX_PROCS: u64 = 4096;
}

/// Opciones de ejecución por addon (usuario y límites de recursos).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunOpts {
    /// Usuario con el que corre este addon (prevalece sobre `addons.run_as`)
    pub run_as: Option<String>,
    /// RLIMIT_AS en MiB (solo addons de datos); `None` = sin tope
    pub max_memory_mb: Option<u64>,
    /// RLIMIT_NPROC (solo addons de datos); `None` = sin tope
    pub max_procs: Option<u64>,
}

/// Comando: array sin shell (v1) o el string legado partido por espacios.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum CommandSpec {
    Argv(Vec<String>),
    Line(String),
}

impl CommandSpec {
    pub fn argv(&self) -> Vec<String> {
        match self {
            Self::Argv(v) => v.clone(),
            Self::Line(s) => s.split_whitespace().map(str::to_string).collect(),
        }
    }
}

impl Default for CommandSpec {
    fn default() -> Self {
        Self::Argv(Vec::new())
    }
}

/// Entorno pedido por el addon: lista de nombres que se heredan del proceso
/// (`env: [ADGUARD_ENV]`, la forma del doc) o mapa nombre → valor fijo
/// (`env: {ADGUARD_ENV: /etc/sentinux/adguard.env}`, útil en la activación).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum EnvSpec {
    Inherit(Vec<String>),
    Set(BTreeMap<String, String>),
}

impl Default for EnvSpec {
    fn default() -> Self {
        Self::Inherit(Vec::new())
    }
}

impl EnvSpec {
    pub fn is_empty(&self) -> bool {
        match self {
            Self::Inherit(v) => v.is_empty(),
            Self::Set(m) => m.is_empty(),
        }
    }

    /// (nombre, valor fijo o None = heredar)
    pub fn entries(&self) -> Vec<(String, Option<String>)> {
        match self {
            Self::Inherit(v) => v.iter().map(|n| (n.clone(), None)).collect(),
            Self::Set(m) => m
                .iter()
                .map(|(k, v)| (k.clone(), Some(v.clone())))
                .collect(),
        }
    }
}

pub fn is_default_kind(k: &AddonKind) -> bool {
    *k == AddonKind::Data
}

/// Nombre de variable válido y no reservado por el núcleo.
pub fn valid_env_name(name: &str) -> bool {
    let mut chars = name.chars();
    let first_ok = chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_');
    first_ok
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !name.starts_with("SENTINUX_")
}

/// Id de addon v1: `[a-z0-9_-]`, empieza por letra o dígito, hasta 48.
/// El id sirve como nombre de UNA carpeta: sin separadores y sin empezar por punto (`.`, `..`).
/// Más laxo que `valid_id`: los ids legados y de `custom_addons` admiten otros caracteres.
pub fn id_is_single_component(id: &str) -> bool {
    !id.is_empty() && !id.starts_with('.') && !id.contains(['/', '\\'])
}

pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 48
        && id
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

/// Tecla de un addon de vista: un carácter imprimible o F2..F12.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ViewKey {
    Char(char),
    F(u8),
}

/// Teclas del núcleo en el dashboard (app.rs::handle_key_event) y en Config.
/// Un addon no puede usarlas. El test `reserved_keys_cover_every_core_key`
/// comprueba que cualquier otra tecla no hace nada en el dashboard.
pub const RESERVED_CHARS: &str = "qQcCsSkjaxp/?+=-_ 123456789hlrR0nNwWL";

impl ViewKey {
    pub fn parse(s: &str) -> Result<Self, String> {
        let s = s.trim();
        let mut chars = s.chars();
        let key = match (chars.next(), chars.next()) {
            (Some(c), None) if c.is_ascii_graphic() => Self::Char(c),
            _ => {
                let n = s
                    .strip_prefix('F')
                    .or_else(|| s.strip_prefix('f'))
                    .and_then(|n| n.parse::<u8>().ok());
                match n {
                    Some(n @ 1..=12) => Self::F(n),
                    _ => {
                        return Err(format!(
                            "tecla '{s}' no válida (un carácter ASCII visible o F2..F12)"
                        ))
                    }
                }
            }
        };
        if key.is_reserved() {
            return Err(format!("la tecla '{}' es del núcleo", key.label()));
        }
        Ok(key)
    }

    pub fn is_reserved(&self) -> bool {
        match self {
            Self::Char(c) => RESERVED_CHARS.contains(*c),
            Self::F(n) => *n == 1 || *n == 2,
        }
    }

    pub fn label(&self) -> String {
        match self {
            Self::Char(c) => c.to_string(),
            Self::F(n) => format!("F{n}"),
        }
    }

    /// La pulsación corresponde a esta tecla (sin Ctrl ni Alt).
    pub fn matches(&self, key: &KeyEvent) -> bool {
        if key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
        {
            return false;
        }
        match (self, key.code) {
            (Self::Char(c), KeyCode::Char(k)) => *c == k,
            (Self::F(n), KeyCode::F(k)) => *n == k,
            _ => false,
        }
    }
}

/// De dónde salió un addon (también decide la precedencia ante ids repetidos).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    /// Activado en `enabled_dir`, manifiesto en `catalog_dir/<id>/addon.yaml`
    Manifest(PathBuf),
    /// `custom_addons` de config.yaml
    Custom,
    /// Script suelto de `addons.d/` (api 0)
    Legacy(PathBuf),
}

impl Origin {
    pub fn rank(&self) -> u8 {
        match self {
            Self::Manifest(_) => 0,
            Self::Custom => 1,
            Self::Legacy(_) => 2,
        }
    }

    pub fn label(&self) -> String {
        match self {
            Self::Manifest(p) | Self::Legacy(p) => p.display().to_string(),
            Self::Custom => "custom_addons".to_string(),
        }
    }
}

/// Addon listo para ejecutar (ya validado y con los límites aplicados).
#[derive(Debug, Clone, PartialEq)]
pub struct AddonSpec {
    pub id: String,
    pub name: String,
    pub version: String,
    pub api: u32,
    pub kind: AddonKind,
    /// Programa (ya resuelto respecto de la carpeta del addon) y argumentos
    pub argv: Vec<String>,
    /// Carpeta del addon (current_dir del hijo)
    pub cwd: Option<PathBuf>,
    pub interval: Duration,
    pub timeout: Duration,
    pub max_output: usize,
    /// (nombre, valor fijo o None = heredar del proceso)
    pub env: Vec<(String, Option<String>)>,
    pub key: Option<ViewKey>,
    pub max_session: Option<Duration>,
    pub origin: Origin,
    /// Usuario y límites de recursos de este addon
    pub run: RunOpts,
}

impl Default for AddonSpec {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            version: String::new(),
            api: 0,
            kind: AddonKind::Data,
            argv: Vec::new(),
            cwd: None,
            interval: Duration::from_secs(10),
            timeout: limits::DEFAULT_TIMEOUT,
            max_output: limits::DEFAULT_OUTPUT,
            env: Vec::new(),
            key: None,
            max_session: None,
            origin: Origin::Custom,
            run: RunOpts::default(),
        }
    }
}

/// Lo que el planificador entrega al kiosk en cada cambio.
#[derive(Debug, Clone, Default)]
pub struct AddonsSnapshot {
    /// Addons de datos (y rechazados, con el motivo), ordenados por id
    pub data: Vec<crate::models::AddonData>,
    /// Addons de vista válidos, con su tecla
    pub views: Vec<AddonSpec>,
    /// Avisos nuevos para el registro
    pub notices: Vec<String>,
}

impl AddonsSnapshot {
    /// Addons rechazados al descubrirlos, como `(id, motivo)` legible (p. ej.
    /// "falta en PATH: smartctl (instalar: apt install smartmontools)").
    /// Es la función que debe usar la UI para mostrar los rechazos.
    pub fn rejections(&self) -> Vec<(&str, &str)> {
        self.data
            .iter()
            .filter(|d| d.rejected)
            .map(|d| (d.id.as_str(), d.error_message.as_deref().unwrap_or("")))
            .collect()
    }
}

pub fn clamp_interval(secs: Option<u64>, default: Duration) -> Duration {
    secs.map(Duration::from_secs)
        .unwrap_or(default)
        .clamp(limits::MIN_INTERVAL, limits::MAX_INTERVAL)
}

pub fn clamp_timeout(ms: Option<u64>) -> Duration {
    ms.map(Duration::from_millis)
        .unwrap_or(limits::DEFAULT_TIMEOUT)
        .clamp(limits::MIN_TIMEOUT, limits::MAX_TIMEOUT)
}

pub fn clamp_output(bytes: Option<u64>) -> usize {
    bytes
        .map(|b| b.min(usize::MAX as u64) as usize)
        .unwrap_or(limits::DEFAULT_OUTPUT)
        .clamp(limits::MIN_OUTPUT, limits::MAX_OUTPUT)
}

/// `None` = valor por defecto (1024 MiB), `0` = sin tope, resto acotado.
pub fn resolve_memory_mb(raw: Option<u64>) -> Option<u64> {
    match raw {
        None => Some(limits::DEFAULT_MEMORY_MB),
        Some(0) => None,
        Some(n) => Some(n.clamp(limits::MIN_MEMORY_MB, limits::MAX_MEMORY_MB)),
    }
}

/// `None`/`0` = sin tope; resto acotado a `1..=MAX_PROCS`.
pub fn resolve_procs(raw: Option<u64>) -> Option<u64> {
    raw.filter(|n| *n > 0).map(|n| n.min(limits::MAX_PROCS))
}

pub fn clamp_session(secs: Option<u64>) -> Option<Duration> {
    secs.filter(|s| *s > 0)
        .map(|s| Duration::from_secs(s).min(limits::MAX_SESSION))
}

#[cfg(test)]
pub(crate) mod test_support {
    use super::*;

    /// Vista mínima con la tecla `g`.
    pub fn view_spec() -> AddonSpec {
        AddonSpec {
            id: "demo".into(),
            name: "Demo".into(),
            version: String::new(),
            api: API_VERSION,
            kind: AddonKind::View,
            argv: vec!["x".into()],
            cwd: None,
            interval: Duration::from_secs(10),
            timeout: limits::DEFAULT_TIMEOUT,
            max_output: limits::DEFAULT_OUTPUT,
            env: Vec::new(),
            key: Some(ViewKey::Char('g')),
            max_session: None,
            origin: Origin::Custom,
            run: RunOpts::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_is_never_a_path() {
        for ok in ["adguard", "respaldo-nube", "Mi Addon", "ups_1"] {
            assert!(id_is_single_component(ok), "{ok}");
        }
        for bad in ["", ".", "..", ".oculto", "../../etc", "/etc", "a/b", "a\\b"] {
            assert!(!id_is_single_component(bad), "{bad}");
        }
    }

    #[test]
    fn command_accepts_string_and_array() {
        let a: CommandSpec = serde_yaml::from_str("\"/usr/bin/foo --x 1\"").unwrap();
        assert_eq!(a.argv(), vec!["/usr/bin/foo", "--x", "1"]);
        let b: CommandSpec = serde_yaml::from_str("[\"./run\", \"a b\"]").unwrap();
        assert_eq!(b.argv(), vec!["./run", "a b"]);
    }

    #[test]
    fn env_accepts_list_and_map() {
        let a: EnvSpec = serde_yaml::from_str("[ADGUARD_ENV]").unwrap();
        assert_eq!(a.entries(), vec![("ADGUARD_ENV".into(), None)]);
        let b: EnvSpec = serde_yaml::from_str("{X: \"1\"}").unwrap();
        assert_eq!(b.entries(), vec![("X".into(), Some("1".into()))]);
        assert!(valid_env_name("ADGUARD_ENV") && !valid_env_name("SENTINUX_API"));
        assert!(!valid_env_name("1X") && !valid_env_name("A-B"));
    }

    #[test]
    fn ids_and_keys() {
        assert!(valid_id("adguard") && valid_id("demo-vista") && valid_id("a_1"));
        assert!(!valid_id("Ad") && !valid_id("-x") && !valid_id("a/b") && !valid_id(""));
        assert_eq!(ViewKey::parse("g"), Ok(ViewKey::Char('g')));
        assert_eq!(ViewKey::parse("F5"), Ok(ViewKey::F(5)));
        for k in [
            "q", "c", "s", "1", "9", "?", "+", "-", "a", "x", "p", "/", "j", "k", "R", "F1",
        ] {
            assert!(ViewKey::parse(k).is_err(), "{k} debería ser del núcleo");
        }
        assert!(ViewKey::parse("gg").is_err() && ViewKey::parse("").is_err());
        let g = ViewKey::Char('g');
        assert!(g.matches(&KeyEvent::new(KeyCode::Char('g'), KeyModifiers::NONE)));
        assert!(!g.matches(&KeyEvent::new(KeyCode::Char('g'), KeyModifiers::CONTROL)));
    }

    #[test]
    fn limits_are_clamped() {
        let d = Duration::from_secs(10);
        assert_eq!(clamp_interval(Some(0), d), limits::MIN_INTERVAL);
        assert_eq!(clamp_interval(None, d), d);
        assert_eq!(clamp_timeout(Some(10)), limits::MIN_TIMEOUT);
        assert_eq!(clamp_timeout(Some(999_999)), limits::MAX_TIMEOUT);
        assert_eq!(clamp_output(None), 16 * 1024);
        assert_eq!(clamp_output(Some(u64::MAX)), limits::MAX_OUTPUT);
        assert_eq!(clamp_session(Some(0)), None);
        assert_eq!(resolve_memory_mb(None), Some(1024));
        assert_eq!(resolve_memory_mb(Some(0)), None);
        assert_eq!(resolve_memory_mb(Some(1)), Some(limits::MIN_MEMORY_MB));
        assert_eq!(resolve_procs(Some(0)), None);
        assert_eq!(resolve_procs(Some(u64::MAX)), Some(limits::MAX_PROCS));
    }
}
