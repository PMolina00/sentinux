//! Configuracion propia de la galeria y estado persistente (ultima carpeta).

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Strategy {
    /// mpv en otra VT (`openvt -s -w -c N -- mpv`).
    Vt,
    /// mpv en la misma TTY.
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
    /// Altura (px) a partir de la cual un video se avisa como "a tirones" (decodificacion
    /// por software). `None` = sin aviso de ningun tipo (por defecto). En nodo2: 720.
    pub sw_decode_max_height: Option<u32>,
    /// Codecs que se avisan (con `sw_decode_max_height` activo) aunque la altura no se pase.
    pub warn_codecs: Vec<String>,
}

pub const DEFAULT_EXTS: &[&str] = &[
    "jpg", "jpeg", "png", "gif", "webp", "bmp", "mp4", "mkv", "webm", "mov", "avi", "m4v",
];

impl Default for Config {
    fn default() -> Self {
        Self {
            roots: vec!["/srv/pantalla".into(), "/mnt".into()],
            default_dir: Some("/srv/pantalla".into()),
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

    /// Valida rangos y normaliza extensiones (minusculas, sin punto).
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

    /// Carga la config; devuelve (config, aviso). Nunca falla: defaults si no existe o es invalida.
    pub fn load() -> (Config, Option<String>) {
        let Some(p) = config_path() else {
            return (Config::default(), None);
        };
        match std::fs::read_to_string(&p) {
            Ok(s) => match Config::from_yaml(&s) {
                Ok(c) => (c, None),
                Err(e) => (
                    Config::default(),
                    Some(format!("config invalida ({}): {e}", p.display())),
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

/// Directorio de config del sistema.
const ETC_DIR: &str = "/etc/sentinux";

/// Ruta de la config. Orden: `$GALERIA_CONFIG`, `$SENTINUX_CONFIG_DIR/galeria.yaml`,
/// `/etc/sentinux/galeria.yaml`, `$SENTINUX_STATE_DIR/../galeria.yaml` (legado),
/// `~/.config/sentinux/galeria.yaml`. Salvo `GALERIA_CONFIG`, solo se usan archivos existentes.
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

/// `$SENTINUX_STATE_DIR/galeria.yaml`, o `~/.config/sentinux/galeria-estado.yaml`.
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
    fn defaults_cuando_yaml_vacio() {
        let c = Config::from_yaml("{}").unwrap();
        assert_eq!(c, {
            let mut d = Config::default();
            d.normalize();
            d
        });
        assert_eq!(c.strategy, Strategy::Vt);
        assert_eq!(c.roots, vec!["/srv/pantalla", "/mnt"]);
    }

    #[test]
    fn config_parcial_y_normalizada() {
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
    fn vo_por_defecto_y_parseado() {
        assert_eq!(Config::from_yaml("{}").unwrap().vo, "drm");
        assert_eq!(Config::from_yaml("vo: sdl").unwrap().vo, "sdl");
    }

    #[test]
    fn orden_de_busqueda_de_config() {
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
        // CONFIG_DIR sin archivo: cae a /etc
        let nodir = vec![("SENTINUX_CONFIG_DIR", s(&base.join("nada")))];
        assert_eq!(
            config_path_with(&etc, &e(nodir)),
            Some(etc.join("galeria.yaml"))
        );
        // sin /etc: legado y luego home
        let none = base.join("sin-etc");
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
    fn avisos_de_decodificacion_por_defecto_apagados() {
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
    fn yaml_invalido_da_error() {
        assert!(Config::from_yaml("strategy: [raro").is_err());
        assert!(Config::from_yaml("strategy: otra").is_err());
    }

    #[test]
    fn persistencia_ultima_carpeta() {
        let dir = std::env::temp_dir().join(format!("galeria-st-{}", std::process::id()));
        let p = dir.join("sub").join("galeria.yaml");
        assert_eq!(State::load_from(&p), State::default());
        let s = State {
            last_dir: Some("/srv/pantalla/fotos".into()),
        };
        s.save_to(&p).unwrap();
        assert_eq!(State::load_from(&p), s);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
