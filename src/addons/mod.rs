//! Addon system v1 (see ADDONS_GUIDE.md and docs/dev/addons.md).
//!
//! - [`discover`]: builds the addon list from the host activations
//!   (`/etc/sentinux/addons.enabled.d/<id>.yaml` → `/opt/sentinux/addons/<id>/addon.yaml`),
//!   from `custom_addons` in the config and from the legacy scripts in `addons.d/`.
//! - [`exec`]: bounded execution (clean environment, null stdin, output cap,
//!   timeout that kills the process group, concurrency semaphore).
//! - [`view`]: "hand over the screen" to a `kind: view` addon.
//!
//! The core knows no specific addon: only this contract.

pub mod discover;
pub mod exec;
pub mod view;

#[cfg(test)]
mod ui_tests;

/// Tests of the repo's data addons (`addons/`) against fixtures.
#[cfg(all(test, unix))]
mod script_tests;

use crate::models::AddonKind;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

/// Contract version understood by this core (0 = legacy, no manifest).
pub const API_VERSION: u32 = 1;

/// Limits enforced by the core (whatever the manifest asks for is clamped to these).
pub mod limits {
    use std::time::Duration;
    pub const MIN_INTERVAL: Duration = Duration::from_secs(2);
    pub const MAX_INTERVAL: Duration = Duration::from_secs(86_400);
    pub const MIN_TIMEOUT: Duration = Duration::from_millis(100);
    pub const MAX_TIMEOUT: Duration = Duration::from_millis(30_000);
    pub const DEFAULT_TIMEOUT: Duration = Duration::from_millis(2_000);
    pub const MIN_OUTPUT: usize = 1024;
    pub const MAX_OUTPUT: usize = 1024 * 1024;
    pub const DEFAULT_OUTPUT: usize = 16 * 1024;
    /// How much stderr is kept (the rest is read and discarded)
    pub const MAX_STDERR: usize = 4 * 1024;
    pub const MIN_CONCURRENCY: usize = 1;
    pub const MAX_CONCURRENCY: usize = 16;
    /// Cap on a view session, even if the manifest asks for more
    pub const MAX_SESSION: Duration = Duration::from_secs(24 * 3600);
    /// Default virtual memory cap (RLIMIT_AS) for a manifest data addon;
    /// `max_memory_mb: 0` removes it.
    pub const DEFAULT_MEMORY_MB: u64 = 1024;
    pub const MIN_MEMORY_MB: u64 = 16;
    pub const MAX_MEMORY_MB: u64 = 65_536;
    /// Process cap (RLIMIT_NPROC); no cap by default. NOTE: it counts the
    /// processes of the WHOLE uid, not just the addon's.
    pub const MAX_PROCS: u64 = 4096;
}

/// Per-addon execution options (user and resource limits).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunOpts {
    /// User this addon runs as (overrides `addons.run_as`)
    pub run_as: Option<String>,
    /// RLIMIT_AS in MiB (data addons only); `None` = no cap
    pub max_memory_mb: Option<u64>,
    /// RLIMIT_NPROC (data addons only); `None` = no cap
    pub max_procs: Option<u64>,
}

/// Command: argv array without a shell (v1) or the legacy string split on whitespace.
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

/// Environment requested by the addon: a list of names inherited from the process
/// (`env: [ADGUARD_ENV]`, the documented form) or a name → fixed value map
/// (`env: {ADGUARD_ENV: /etc/sentinux/adguard.env}`, handy in the activation).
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

    /// (name, fixed value or None = inherit)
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

/// Valid variable name not reserved by the core.
pub fn valid_env_name(name: &str) -> bool {
    let mut chars = name.chars();
    let first_ok = chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_');
    first_ok
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !name.starts_with("SENTINUX_")
}

/// The id is used as the name of ONE directory: no separators and no leading dot (`.`, `..`).
/// Looser than `valid_id`: legacy and `custom_addons` ids allow other characters.
pub fn id_is_single_component(id: &str) -> bool {
    !id.is_empty() && !id.starts_with('.') && !id.contains(['/', '\\'])
}

/// v1 addon id: `[a-z0-9_-]`, starts with a letter or digit, up to 48 chars.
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

/// Key of a view addon: a printable character or F2..F12.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ViewKey {
    Char(char),
    F(u8),
}

/// Core keys on the dashboard (app.rs::handle_key_event) and in Config.
/// An addon cannot use them. The `reserved_keys_cover_every_core_key` test
/// checks that any other key does nothing on the dashboard.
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
                            "invalid key '{s}' (one visible ASCII character or F2..F12)"
                        ))
                    }
                }
            }
        };
        if key.is_reserved() {
            return Err(format!("key '{}' is reserved by the core", key.label()));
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

    /// The key press matches this key (without Ctrl or Alt).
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

/// Where an addon came from (also decides precedence for repeated ids).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    /// Enabled in `enabled_dir`, manifest in `catalog_dir/<id>/addon.yaml`
    Manifest(PathBuf),
    /// `custom_addons` in config.yaml
    Custom,
    /// Standalone script in `addons.d/` (api 0)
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

/// Addon ready to run (validated, limits applied).
#[derive(Debug, Clone, PartialEq)]
pub struct AddonSpec {
    pub id: String,
    pub name: String,
    pub version: String,
    pub api: u32,
    pub kind: AddonKind,
    /// Program (resolved against the addon directory) and arguments
    pub argv: Vec<String>,
    /// Addon directory (the child's current_dir)
    pub cwd: Option<PathBuf>,
    pub interval: Duration,
    pub timeout: Duration,
    pub max_output: usize,
    /// (name, fixed value or None = inherit from the process)
    pub env: Vec<(String, Option<String>)>,
    pub key: Option<ViewKey>,
    pub max_session: Option<Duration>,
    pub origin: Origin,
    /// User and resource limits of this addon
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

/// What the scheduler hands to the kiosk on every change.
#[derive(Debug, Clone, Default)]
pub struct AddonsSnapshot {
    /// Data addons (and rejected ones, with the reason), sorted by id
    pub data: Vec<crate::models::AddonData>,
    /// Valid view addons, with their key
    pub views: Vec<AddonSpec>,
    /// New notices for the log
    pub notices: Vec<String>,
}

impl AddonsSnapshot {
    /// Addons rejected at discovery, as a readable `(id, reason)` (e.g.
    /// "missing from PATH: smartctl (install: apt install smartmontools)").
    /// The UI must use this function to show rejections.
    pub fn rejections(&self) -> Vec<(&str, &str)> {
        self.data
            .iter()
            .filter(|d| d.rejected)
            .map(|d| (d.id.as_str(), d.error_message.as_deref().unwrap_or("")))
            .collect()
    }
}

pub fn clamp_interval(secs: Option<u64>, default: Duration) -> Duration {
    secs.map_or(default, Duration::from_secs)
        .clamp(limits::MIN_INTERVAL, limits::MAX_INTERVAL)
}

pub fn clamp_timeout(ms: Option<u64>) -> Duration {
    ms.map_or(limits::DEFAULT_TIMEOUT, Duration::from_millis)
        .clamp(limits::MIN_TIMEOUT, limits::MAX_TIMEOUT)
}

pub fn clamp_output(bytes: Option<u64>) -> usize {
    bytes
        .map_or(limits::DEFAULT_OUTPUT, |b| {
            b.min(usize::MAX as u64) as usize
        })
        .clamp(limits::MIN_OUTPUT, limits::MAX_OUTPUT)
}

/// `None` = default (1024 MiB), `0` = no cap, anything else is clamped.
pub fn resolve_memory_mb(raw: Option<u64>) -> Option<u64> {
    match raw {
        None => Some(limits::DEFAULT_MEMORY_MB),
        Some(0) => None,
        Some(n) => Some(n.clamp(limits::MIN_MEMORY_MB, limits::MAX_MEMORY_MB)),
    }
}

/// `None`/`0` = no cap; anything else is clamped to `1..=MAX_PROCS`.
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

    /// Minimal view bound to the `g` key.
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
            assert!(
                ViewKey::parse(k).is_err(),
                "{k} should be reserved by the core"
            );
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
