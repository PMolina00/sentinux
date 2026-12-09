//! Gallery configuration and persistent state (last folder).

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Strategy {
    /// mpv on another VT (`openvt -s -w -c N -- mpv`).
    Vt,
    /// mpv on the same TTY.
    Directo,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct Config {
    pub roots: Vec<String>,
    pub default_dir: Option<String>,
    pub strategy: Strategy,
    pub vt: u32,
    pub return_vt: u32,
    pub image_duration: u32,
    pub vo: String,
    pub drm_connector: Option<String>,
    pub mpv_bin: String,
    pub mpv_extra: Vec<String>,
    pub extensions: Vec<String>,
    pub preview: bool,
    pub poll_secs: u64,
    /// Height (px) above which a video gets a "may stutter" warning (software decoding).
    /// `None` = no warnings at all (default). Typical for an old machine without hardware
    /// decoding: 720.
    pub sw_decode_max_height: Option<u32>,
    /// Codecs that get a warning (with `sw_decode_max_height` set) even below the height limit.
    pub warn_codecs: Vec<String>,
}

pub const DEFAULT_EXTS: &[&str] = &[
    "jpg", "jpeg", "png", "gif", "webp", "bmp", "mp4", "mkv", "webm", "mov", "avi", "m4v",
];

impl Default for Config {
    fn default() -> Self {
        Self {
            roots: vec!["/srv/media".into(), "/mnt".into()],
            default_dir: Some("/srv/media".into()),
            strategy: Strategy::Vt,
            vt: 2,
            return_vt: 1,
            image_duration: 5,
            vo: "drm".into(),
            drm_connector: None,
            mpv_bin: "mpv".into(),
            mpv_extra: vec![],
            extensions: DEFAULT_EXTS
                .iter()
                .map(std::string::ToString::to_string)
                .collect(),
            preview: true,
            poll_secs: 3,
            sw_decode_max_height: None,
            warn_codecs: vec!["hevc".into(), "av1".into(), "vp9".into()],
        }
    }
}

impl Config {
    pub fn from_yaml(s: &str) -> Result<Config, String> {
        let mut c: Config = serde_yaml::from_str(s).map_err(|e| e.to_string())?;
        c.normalize();
        Ok(c)
    }

    /// Clamps ranges and normalizes extensions (lowercase, no dot).
    pub fn normalize(&mut self) {
        self.extensions = self
            .extensions
            .iter()
            .map(|e| e.trim().trim_start_matches('.').to_lowercase())
            .filter(|e| !e.is_empty())
            .collect();
        if self.extensions.is_empty() {
            self.extensions = DEFAULT_EXTS
                .iter()
                .map(std::string::ToString::to_string)
                .collect();
        }
        self.vt = self.vt.clamp(1, 63);
        self.return_vt = self.return_vt.clamp(1, 63);
        self.image_duration = self.image_duration.clamp(1, 3600);
        self.poll_secs = self.poll_secs.clamp(1, 600);
        self.warn_codecs = self
            .warn_codecs
            .iter()
            .map(|c| c.trim().to_lowercase())
            .filter(|c| !c.is_empty())
            .collect();
        self.sw_decode_max_height = self.sw_decode_max_height.filter(|h| *h > 0);
        if self.mpv_bin.trim().is_empty() {
            self.mpv_bin = "mpv".into();
        }
    }

    /// Loads the config; returns (config, warning). Never fails: defaults if missing or invalid.
    pub fn load() -> (Config, Option<String>) {
        let Some(p) = config_path() else {
            return (Config::default(), None);
        };
        match std::fs::read_to_string(&p) {
            Ok(s) => match Config::from_yaml(&s) {
                Ok(c) => (c, None),
                Err(e) => (
                    Config::default(),
                    Some(format!("invalid config ({}): {e}", p.display())),
                ),
            },
            Err(_) => (Config::default(), None),
        }
    }
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

fn home_config_dir() -> Option<PathBuf> {
    let home = env("HOME").or_else(|| env("USERPROFILE"))?;
    Some(PathBuf::from(home).join(".config").join("sentinux"))
}

const ETC_DIR: &str = "/etc/sentinux";

/// Config path. Order: `$GALERIA_CONFIG`, `$SENTINUX_CONFIG_DIR/galeria.yaml`,
/// `/etc/sentinux/galeria.yaml`, `$SENTINUX_STATE_DIR/../galeria.yaml` (legacy),
/// `~/.config/sentinux/galeria.yaml`. Except for `GALERIA_CONFIG`, only existing files are used.
pub fn config_path() -> Option<PathBuf> {
    config_path_with(Path::new(ETC_DIR), &env)
}

fn config_path_with(etc: &Path, get: &dyn Fn(&str) -> Option<String>) -> Option<PathBuf> {
    if let Some(p) = get("GALERIA_CONFIG") {
        return Some(PathBuf::from(p));
    }
    let mut cands: Vec<PathBuf> = Vec::new();
    if let Some(d) = get("SENTINUX_CONFIG_DIR") {
        cands.push(Path::new(&d).join("galeria.yaml"));
    }
    cands.push(etc.join("galeria.yaml"));
    if let Some(d) = get("SENTINUX_STATE_DIR") {
        cands.push(Path::new(&d).join("..").join("galeria.yaml"));
    }
    if let Some(h) = get("HOME").or_else(|| get("USERPROFILE")) {
        cands.push(
            PathBuf::from(h)
                .join(".config")
                .join("sentinux")
                .join("galeria.yaml"),
        );
    }
    cands.into_iter().find(|p| p.is_file())
}

#[derive(Debug, Default, Clone, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct State {
    pub last_dir: Option<String>,
}

/// `$SENTINUX_STATE_DIR/galeria.yaml`, or `~/.config/sentinux/galeria-estado.yaml`.
pub fn state_path() -> Option<PathBuf> {
    if let Some(d) = env("SENTINUX_STATE_DIR") {
        return Some(Path::new(&d).join("galeria.yaml"));
    }
    home_config_dir().map(|d| d.join("galeria-estado.yaml"))
}

impl State {
    pub fn load_from(p: &Path) -> State {
        std::fs::read_to_string(p)
            .ok()
            .and_then(|s| serde_yaml::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save_to(&self, p: &Path) -> Result<(), String> {
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let s = serde_yaml::to_string(self).map_err(|e| e.to_string())?;
        std::fs::write(p, s).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)]
mod tests {
    use super::*;

    #[test]
    fn empty_yaml_gives_defaults() {
        let c = Config::from_yaml("{}").unwrap();
        assert_eq!(c, {
            let mut d = Config::default();
            d.normalize();
            d
        });
        assert_eq!(c.strategy, Strategy::Vt);
        assert_eq!(c.roots, vec!["/srv/media", "/mnt"]);
    }

    #[test]
    fn partial_config_is_normalized() {
        let c = Config::from_yaml(
            "strategy: directo\nvt: 99\nextensions: [JPG, .Mp4]\nimage_duration: 0\n",
        )
        .unwrap();
        assert_eq!(c.strategy, Strategy::Directo);
        assert_eq!(c.vt, 63);
        assert_eq!(c.extensions, vec!["jpg", "mp4"]);
        assert_eq!(c.image_duration, 1);
        assert_eq!(c.roots.len(), 2);
    }

    #[test]
    fn vo_default_and_parsed() {
        assert_eq!(Config::from_yaml("{}").unwrap().vo, "drm");
        assert_eq!(Config::from_yaml("vo: sdl").unwrap().vo, "sdl");
    }

    #[test]
    fn config_lookup_order() {
        let base = std::env::temp_dir().join(format!("galeria-cfg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let mk = |d: &str| {
            let p = base.join(d);
            std::fs::create_dir_all(&p).unwrap();
            std::fs::write(p.join("galeria.yaml"), "{}").unwrap();
            p
        };
        let etc = mk("etc");
        let cfgdir = mk("cfgdir");
        let state = base.join("run").join("galeria");
        std::fs::create_dir_all(&state).unwrap();
        std::fs::write(base.join("run").join("galeria.yaml"), "{}").unwrap();
        let home = mk("home/.config/sentinux");
        let home_root = base.join("home");
        let e = |pairs: Vec<(&'static str, String)>| {
            move |k: &str| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| v.clone())
        };
        let s = |p: &Path| p.to_string_lossy().into_owned();
        let all = vec![
            ("GALERIA_CONFIG", "/x/y.yaml".to_string()),
            ("SENTINUX_CONFIG_DIR", s(&cfgdir)),
            ("SENTINUX_STATE_DIR", s(&state)),
            ("HOME", s(&home_root)),
        ];
        assert_eq!(
            config_path_with(&etc, &e(all.clone())),
            Some(PathBuf::from("/x/y.yaml"))
        );
        assert_eq!(
            config_path_with(&etc, &e(all[1..].to_vec())),
            Some(cfgdir.join("galeria.yaml"))
        );
        // CONFIG_DIR without a file: falls back to /etc
        let nodir = vec![("SENTINUX_CONFIG_DIR", s(&base.join("missing")))];
        assert_eq!(
            config_path_with(&etc, &e(nodir)),
            Some(etc.join("galeria.yaml"))
        );
        // no /etc: legacy path, then home
        let none = base.join("no-etc");
        assert!(config_path_with(&none, &e(all[2..3].to_vec()))
            .unwrap()
            .ends_with("run/galeria/../galeria.yaml"));
        assert_eq!(
            config_path_with(&none, &e(all[3..].to_vec())),
            Some(home.join("galeria.yaml"))
        );
        assert_eq!(config_path_with(&none, &e(vec![])), None);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn decode_warnings_off_by_default() {
        let c = Config::from_yaml("{}").unwrap();
        assert_eq!(c.sw_decode_max_height, None);
        assert_eq!(c.warn_codecs, vec!["hevc", "av1", "vp9"]);
        let c = Config::from_yaml("sw_decode_max_height: 720\nwarn_codecs: [HEVC, ' av1 ', '']")
            .unwrap();
        assert_eq!(c.sw_decode_max_height, Some(720));
        assert_eq!(c.warn_codecs, vec!["hevc", "av1"]);
        assert_eq!(
            Config::from_yaml("sw_decode_max_height: 0")
                .unwrap()
                .sw_decode_max_height,
            None
        );
    }

    #[test]
    fn invalid_yaml_is_error() {
        assert!(Config::from_yaml("strategy: [bad").is_err());
        assert!(Config::from_yaml("strategy: other").is_err());
    }

    #[test]
    fn last_folder_persists() {
        let dir = std::env::temp_dir().join(format!("galeria-st-{}", std::process::id()));
        let p = dir.join("sub").join("galeria.yaml");
        assert_eq!(State::load_from(&p), State::default());
        let s = State {
            last_dir: Some("/srv/media/photos".into()),
        };
        s.save_to(&p).unwrap();
        assert_eq!(State::load_from(&p), s);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
