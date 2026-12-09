//! Registro de temas: los incluidos más los de usuario (`themes/*.yaml`), con
//! caché de resolución por (tema, atenuado, noche, modo de color). La UI pide
//! el tema en cada frame, pero solo se calcula una vez por combinación.

use super::def::{unknown_keys, ColorTable, ThemeDef};
use super::{contrast_rules, ColorMode, DimLevel, Theme};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

/// Temas incluidos (YAML embebido, parseado una vez).
fn builtin_defs() -> &'static [ThemeDef] {
    static DEFS: OnceLock<Vec<ThemeDef>> = OnceLock::new();
    DEFS.get_or_init(|| {
        serde_yaml::from_str(include_str!("builtin.yaml")).expect("builtin.yaml válido")
    })
}

/// Ids de tema con vida `'static` (los de usuario se internan: recargar no
/// vuelve a reservar memoria para un id ya visto).
fn intern(id: &str) -> &'static str {
    static IDS: OnceLock<Mutex<Vec<&'static str>>> = OnceLock::new();
    let mut ids = IDS
        .get_or_init(|| Mutex::new(Vec::new()))
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(s) = ids.iter().find(|s| **s == id) {
        return s;
    }
    let s: &'static str = Box::leak(id.to_string().into_boxed_str());
    ids.push(s);
    s
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
struct Key {
    idx: usize,
    dim: DimLevel,
    night: bool,
    mode: ColorMode,
}

pub struct ThemeRegistry {
    /// Tema base (24 bits, sin atenuar) de cada id, en orden de presentación
    themes: Vec<Theme>,
    /// Avisos de carga (YAML inválido, color mal escrito, contraste bajo...)
    pub warnings: Vec<String>,
    cache: Mutex<HashMap<Key, Theme>>,
}

impl ThemeRegistry {
    /// Solo los temas incluidos en el binario.
    pub fn builtin() -> Self {
        Self::load(None)
    }

    /// Registro compartido de los temas incluidos (para `Theme::resolve`).
    pub fn shared_builtin() -> &'static ThemeRegistry {
        static REG: OnceLock<ThemeRegistry> = OnceLock::new();
        REG.get_or_init(ThemeRegistry::builtin)
    }

    /// Incluidos + los `*.yaml`/`*.yml` de `dir` (si existe). Un archivo
    /// inválido no impide arrancar: se ignora y queda un aviso.
    pub fn load(dir: Option<&Path>) -> Self {
        let mut warnings = Vec::new();
        let mut resolved: Vec<ThemeDef> = builtin_defs().to_vec();
        if let Some(dir) = dir {
            load_user(dir, &mut resolved, &mut warnings);
        }
        let fallback: ColorTable = resolved
            .iter()
            .find(|d| d.id == "sec9")
            .map(|d| d.colors)
            .unwrap_or_default();
        let builtin_count = builtin_defs().len();
        let themes: Vec<Theme> = resolved
            .iter()
            .enumerate()
            .map(|(i, d)| {
                let t = d.build(intern(&d.id), &fallback);
                if i >= builtin_count || !builtin_defs().iter().any(|b| b.id == d.id) {
                    for f in contrast_rules::check(&t) {
                        warnings.push(format!("tema {}: contraste {f}", d.id));
                    }
                }
                t
            })
            .collect();
        Self {
            themes,
            warnings,
            cache: Mutex::new(HashMap::new()),
        }
    }

    /// Ids de todos los temas, en orden (incluidos primero).
    pub fn names(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.themes.iter().map(|t| t.id)
    }

    pub fn contains(&self, name: &str) -> bool {
        self.index(name).is_some()
    }

    fn index(&self, name: &str) -> Option<usize> {
        let name = name.trim();
        self.themes
            .iter()
            .position(|t| t.id.eq_ignore_ascii_case(name))
    }

    /// Tema resuelto (cacheado). Un nombre desconocido cae a `sec9`.
    pub fn resolve(&self, name: &str, dim: DimLevel, night: bool, mode: ColorMode) -> Theme {
        let idx = self.index(name).or_else(|| self.index("sec9")).unwrap_or(0);
        let key = Key {
            idx,
            dim,
            night,
            mode,
        };
        let mut cache = self
            .cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *cache.entry(key).or_insert_with(|| {
            let base = if mode == ColorMode::Mono {
                self.index("monochrome")
                    .map_or(self.themes[idx], |i| self.themes[i])
            } else {
                self.themes[idx]
            };
            base.derive(dim, night, mode)
        })
    }

    /// Siguiente/anterior tema en el orden del registro (selector de Config).
    pub fn cycle(&self, current: &str, forward: bool) -> &'static str {
        let n = self.themes.len().max(1);
        let i = self.index(current).unwrap_or(0);
        let next = if forward {
            (i + 1) % n
        } else {
            (i + n - 1) % n
        };
        self.themes[next].id
    }

    #[cfg(test)]
    pub(crate) fn cached_len(&self) -> usize {
        self.cache.lock().unwrap().len()
    }
}

fn load_user(dir: &Path, resolved: &mut Vec<ThemeDef>, warnings: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<_> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("yaml") || e.eq_ignore_ascii_case("yml"))
        })
        .collect();
    files.sort();

    let mut pending: Vec<(String, ThemeDef)> = Vec::new();
    for path in files {
        let fname = path
            .file_name()
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_default();
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) => {
                warnings.push(format!("{fname}: no se pudo leer ({e})"));
                continue;
            }
        };
        let value: serde_yaml::Value = match serde_yaml::from_str(&text) {
            Ok(v) => v,
            Err(e) => {
                warnings.push(format!("{fname}: YAML inválido ({e})"));
                continue;
            }
        };
        for k in unknown_keys(&value) {
            warnings.push(format!("{fname}: clave desconocida `{k}` (se ignora)"));
        }
        let def: ThemeDef = match serde_yaml::from_value(value) {
            Ok(d) => d,
            Err(e) => {
                warnings.push(format!("{fname}: {e}"));
                continue;
            }
        };
        let id = def.id.trim().to_lowercase();
        if id.is_empty() {
            warnings.push(format!("{fname}: falta `id`"));
            continue;
        }
        pending.push((fname, ThemeDef { id, ..def }));
    }

    // Se resuelven en varias pasadas para que un tema pueda extender a otro
    // de usuario sin importar el orden de los archivos.
    loop {
        let before = pending.len();
        pending.retain(|(fname, def)| {
            let parent = def
                .extends
                .as_deref()
                .unwrap_or("sec9")
                .trim()
                .to_lowercase();
            if parent == def.id {
                return true;
            }
            let Some(base) = resolved.iter().find(|d| d.id == parent).cloned() else {
                return true;
            };
            let merged = def.over(&base);
            if let Some(pos) = resolved.iter().position(|d| d.id == merged.id) {
                warnings.push(format!("{fname}: reemplaza al tema `{}`", merged.id));
                resolved[pos] = merged;
            } else {
                resolved.push(merged);
            }
            false
        });
        if pending.is_empty() || pending.len() == before {
            break;
        }
    }
    // Lo que quedó: `extends` inexistente o circular -> se hereda de sec9
    let sec9 = resolved.iter().find(|d| d.id == "sec9").cloned();
    for (fname, def) in pending {
        warnings.push(format!(
            "{fname}: `extends: {}` no existe o es circular; se usa sec9",
            def.extends.as_deref().unwrap_or("")
        ));
        if let Some(base) = &sec9 {
            resolved.push(def.over(base));
        }
    }
}

/// Registro perezoso que guarda `App`: se carga en el primer uso (con la
/// carpeta de temas de la config vigente) y se descarta al aplicar una config
/// nueva. Es `Send + Sync` para que `App` pueda vivir en tareas tokio.
#[derive(Default)]
pub struct ThemeStore {
    reg: Mutex<Option<std::sync::Arc<ThemeRegistry>>>,
}

impl ThemeStore {
    pub fn get(
        &self,
        dir: impl FnOnce() -> Option<std::path::PathBuf>,
    ) -> std::sync::Arc<ThemeRegistry> {
        let mut slot = self
            .reg
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        slot.get_or_insert_with(|| std::sync::Arc::new(ThemeRegistry::load(dir().as_deref())))
            .clone()
    }

    pub fn invalidate(&self) {
        *self
            .reg
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("sentinux-themes-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn user_themes_extend_validate_and_fall_back() {
        let d = tmp("user");
        // Parcial: hereda de sec9 y cambia el acento (la suave se re-deriva)
        std::fs::write(
            d.join("a.yaml"),
            "id: Ambar\ncolors:\n  signal: '#ffb347'\n  foo: '#000000'\nraro: 1\n",
        )
        .unwrap();
        // Extiende a otro de usuario que se carga antes por nombre de archivo
        std::fs::write(
            d.join("0-hijo.yml"),
            "id: hijo\nextends: ambar\ncolors:\n  ink: [250, 250, 250]\n",
        )
        .unwrap();
        // Color mal escrito: el archivo entero se ignora con aviso
        std::fs::write(d.join("malo.yaml"), "id: malo\ncolors:\n  ink: 'verdoso'\n").unwrap();
        std::fs::write(d.join("roto.yaml"), "id: [\n").unwrap();
        // Extends inexistente: se hereda de sec9 con aviso
        std::fs::write(d.join("huerfano.yaml"), "id: huerfano\nextends: nada\n").unwrap();
        // Bajo contraste: se carga, pero avisa
        std::fs::write(d.join("gris.yaml"), "id: gris\ncolors:\n  ink: '#202020'\n").unwrap();
        std::fs::write(d.join("nota.txt"), "no es tema").unwrap();

        let reg = ThemeRegistry::load(Some(&d));
        let names: Vec<_> = reg.names().collect();
        for n in ["ambar", "hijo", "huerfano", "gris"] {
            assert!(names.contains(&n), "{n} en {names:?}");
        }
        assert!(!names.contains(&"malo"));
        let w = reg.warnings.join("\n");
        assert!(w.contains("malo.yaml") && w.contains("roto.yaml"), "{w}");
        assert!(w.contains("`raro`") && w.contains("colors.foo"), "{w}");
        assert!(w.contains("huerfano.yaml") && w.contains("sec9"), "{w}");
        assert!(w.contains("tema gris: contraste ink/"), "{w}");

        let sec9 = reg.resolve("sec9", DimLevel::None, false, ColorMode::TrueColor);
        let ambar = reg.resolve("ambar", DimLevel::None, false, ColorMode::TrueColor);
        assert_eq!(ambar.signal, ratatui::style::Color::Rgb(0xff, 0xb3, 0x47));
        assert_eq!(ambar.ink, sec9.ink, "lo no declarado se hereda");
        assert_ne!(
            ambar.signal_soft, sec9.signal_soft,
            "suave derivada del acento nuevo"
        );
        let hijo = reg.resolve("hijo", DimLevel::None, false, ColorMode::TrueColor);
        assert_eq!(hijo.signal, ambar.signal);
        assert_eq!(hijo.ink, ratatui::style::Color::Rgb(250, 250, 250));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn missing_dir_is_only_builtins_and_store_reloads() {
        let reg = ThemeRegistry::load(Some(Path::new("/no/existe/sentinux")));
        assert_eq!(reg.names().count(), super::super::THEME_NAMES.len());
        assert!(reg.warnings.is_empty());

        let d = tmp("store");
        let store = ThemeStore::default();
        let a = store.get(|| Some(d.clone()));
        assert!(!a.contains("nuevo"));
        std::fs::write(d.join("n.yaml"), "id: nuevo\n").unwrap();
        assert!(!store.get(|| Some(d.clone())).contains("nuevo"), "cacheado");
        store.invalidate();
        assert!(store.get(|| Some(d.clone())).contains("nuevo"));
        let _ = std::fs::remove_dir_all(&d);
    }
}
