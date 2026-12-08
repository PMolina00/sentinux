//! Formulario del editor de Config como datos: la tabla [`FIELDS`] genera
//! las filas, la navegación, el cambio de valor, la marca `*` de los campos
//! cambiados y la validación. Añadir un campo es añadir una entrada.

use crate::config::AppConfig;
use crate::i18n::I18n;
use crate::ui::theme::ThemeRegistry;
use crate::ui::widgets::hud::pad_num;

/// Cómo se aplica un campo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Apply {
    /// Se ve al instante en la propia pantalla de Config (vista previa) y se
    /// aplica a toda la app al guardar
    Live,
    /// Se aplica al guardar (recarga de config sin reiniciar: colectores,
    /// nodos, brillo...)
    OnSave,
    /// Necesita reejecutar el proceso (Ctrl+R). Ningún campo actual lo
    /// requiere: la recarga en caliente cubre todo lo editable aquí.
    Reexec,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Lista que gira con ←/→: `‹ valor ›`
    List,
    /// `[ OFF │ ON ]`
    Switch,
    /// Lista de temas con muestra de colores
    Theme,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Text(String),
    Bool(bool),
}

pub struct Field {
    /// Ruta en config.yaml (para mensajes y documentación)
    pub key: &'static str,
    pub label: fn(&I18n) -> &'static str,
    pub kind: Kind,
    pub apply: Apply,
    pub value: fn(&AppConfig) -> Value,
    pub adjust: fn(&mut AppConfig, bool, &ThemeRegistry),
}

/// Botones al final del formulario.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Save,
    Discard,
    /// Releer config.yaml de disco y aplicarlo (R)
    Reload,
    /// Reejecutar el proceso (Ctrl+R, doble pulsación)
    Reexec,
}

pub const BUTTONS: [Button; 4] = [
    Button::Save,
    Button::Discard,
    Button::Reload,
    Button::Reexec,
];

/// Filas totales (campos + botones).
pub fn rows() -> usize {
    FIELDS.len() + BUTTONS.len()
}

/// Botón de la fila `idx`, si es un botón.
pub fn button_at(idx: usize) -> Option<Button> {
    idx.checked_sub(FIELDS.len())
        .and_then(|i| BUTTONS.get(i).copied())
}

pub fn row_of(button: Button) -> usize {
    FIELDS.len() + BUTTONS.iter().position(|b| *b == button).unwrap_or(0)
}

/// Elemento siguiente/anterior de `opts` (circular); si `cur` no está, `default`.
fn cycle<T: PartialEq + Copy>(opts: &[T], cur: &T, fwd: bool, default: usize) -> T {
    let n = opts.len();
    let i = opts.iter().position(|o| o == cur).unwrap_or(default);
    opts[if fwd { (i + 1) % n } else { (i + n - 1) % n }]
}

fn cycle_str(opts: &[&str], cur: &mut String, fwd: bool) {
    *cur = cycle(opts, &cur.as_str(), fwd, 0).to_string();
}

fn pct(v: u8) -> Value {
    Value::Text(format!("{} %", pad_num(v as u64, 3)))
}

pub static FIELDS: &[Field] = &[
    Field {
        key: "language",
        label: I18n::label_cfg_language,
        kind: Kind::List,
        apply: Apply::Live,
        value: |c| Value::Text(c.language.clone()),
        adjust: |c, f, _| cycle_str(&["es", "en"], &mut c.language, f),
    },
    Field {
        key: "theme",
        label: I18n::label_cfg_theme,
        kind: Kind::Theme,
        apply: Apply::Live,
        value: |c| Value::Text(c.theme.clone()),
        adjust: |c, f, reg| c.theme = reg.cycle(&c.theme, f).to_string(),
    },
    Field {
        key: "ui.icon_style",
        label: I18n::label_cfg_icon_style,
        kind: Kind::List,
        apply: Apply::Live,
        value: |c| Value::Text(c.ui.icon_style.clone()),
        adjust: |c, f, _| {
            cycle_str(&["unicode", "ascii", "nerd_fonts"], &mut c.ui.icon_style, f);
            c.use_nerd_fonts = c.ui.icon_style == "nerd_fonts";
        },
    },
    Field {
        key: "ui.border_style",
        label: I18n::label_cfg_border_style,
        kind: Kind::List,
        apply: Apply::Live,
        value: |c| Value::Text(c.ui.border_style.clone()),
        adjust: |c, f, _| {
            cycle_str(
                &["rounded", "double", "plain", "thick"],
                &mut c.ui.border_style,
                f,
            )
        },
    },
    Field {
        key: "ui.color_mode",
        label: I18n::label_cfg_color_mode,
        kind: Kind::List,
        apply: Apply::Live,
        value: |c| Value::Text(c.ui.color_mode.clone()),
        adjust: |c, f, _| cycle_str(&["auto", "truecolor", "256", "16"], &mut c.ui.color_mode, f),
    },
    Field {
        key: "ui.night_mode",
        label: I18n::label_cfg_night_mode,
        kind: Kind::List,
        apply: Apply::Live,
        value: |c| Value::Text(c.ui.night_mode.clone()),
        adjust: |c, f, _| cycle_str(&["off", "auto", "on"], &mut c.ui.night_mode, f),
    },
    Field {
        key: "ui.layout",
        label: I18n::label_cfg_layout,
        kind: Kind::List,
        apply: Apply::OnSave,
        value: |c| Value::Text(c.ui.layout.clone()),
        adjust: |c, f, _| cycle_str(&["standard", "wall"], &mut c.ui.layout, f),
    },
    Field {
        key: "ui.clock_size",
        label: I18n::label_cfg_clock_size,
        kind: Kind::List,
        apply: Apply::OnSave,
        value: |c| Value::Text(c.ui.clock_size.clone()),
        adjust: |c, f, _| cycle_str(&["normal", "large"], &mut c.ui.clock_size, f),
    },
    Field {
        key: "screensaver_timeout_seconds",
        label: I18n::label_cfg_standby_timeout,
        kind: Kind::List,
        apply: Apply::OnSave,
        value: |c| Value::Text(format!("{} s", pad_num(c.screensaver_timeout_seconds, 3))),
        adjust: |c, f, _| {
            c.screensaver_timeout_seconds = cycle(
                &[30, 60, 120, 300, 600, 900],
                &c.screensaver_timeout_seconds,
                f,
                3,
            )
        },
    },
    Field {
        key: "brightness.enabled",
        label: I18n::label_cfg_brightness_enabled,
        kind: Kind::Switch,
        apply: Apply::OnSave,
        value: |c| Value::Bool(c.brightness.enabled),
        adjust: |c, _, _| c.brightness.enabled = !c.brightness.enabled,
    },
    Field {
        key: "brightness.active_percent",
        label: I18n::label_cfg_brightness_active,
        kind: Kind::List,
        apply: Apply::OnSave,
        value: |c| pct(c.brightness.active_percent),
        adjust: |c, f, _| {
            let v = c.brightness.active_percent;
            c.brightness.active_percent = if f {
                (v + 10).min(100)
            } else {
                v.saturating_sub(10).max(10)
            };
        },
    },
    Field {
        key: "brightness.standby_percent",
        label: I18n::label_cfg_brightness_standby,
        kind: Kind::List,
        apply: Apply::OnSave,
        value: |c| pct(c.brightness.standby_percent),
        adjust: |c, f, _| {
            let v = c.brightness.standby_percent;
            c.brightness.standby_percent = if f {
                (v + 5).min(50)
            } else {
                v.saturating_sub(5)
            };
        },
    },
    Field {
        key: "brightness.auto_dim_in_standby",
        label: I18n::label_cfg_auto_dim,
        kind: Kind::Switch,
        apply: Apply::OnSave,
        value: |c| Value::Bool(c.brightness.auto_dim_in_standby),
        adjust: |c, _, _| c.brightness.auto_dim_in_standby = !c.brightness.auto_dim_in_standby,
    },
    Field {
        key: "remote_nodes.enabled",
        label: I18n::label_cfg_remote_enabled,
        kind: Kind::Switch,
        apply: Apply::OnSave,
        value: |c| Value::Bool(c.remote_nodes.enabled),
        adjust: |c, _, _| c.remote_nodes.enabled = !c.remote_nodes.enabled,
    },
    Field {
        key: "addons.enabled",
        label: I18n::label_cfg_addons_enabled,
        kind: Kind::Switch,
        apply: Apply::OnSave,
        value: |c| Value::Bool(c.addons.enabled),
        adjust: |c, _, _| c.addons.enabled = !c.addons.enabled,
    },
];

/// Índice del campo con esa clave (tests y validación).
pub fn field_index(key: &str) -> Option<usize> {
    FIELDS.iter().position(|f| f.key == key)
}

/// Campos cuyo valor en el borrador difiere del de la config vigente.
pub fn changed(draft: &AppConfig, current: &AppConfig) -> Vec<usize> {
    FIELDS
        .iter()
        .enumerate()
        .filter(|(_, f)| (f.value)(draft) != (f.value)(current))
        .map(|(i, _)| i)
        .collect()
}

/// Problema de un campo. `blocking` impide guardar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Issue {
    pub field: usize,
    pub msg: String,
    pub blocking: bool,
}

/// Validación por campo (no en la vista): rangos y coherencia.
pub fn validate(c: &AppConfig, reg: &ThemeRegistry, i18n: &I18n) -> Vec<Issue> {
    let mut out = Vec::new();
    let at = |k| field_index(k).unwrap_or(0);
    if c.brightness.enabled && c.brightness.standby_percent > c.brightness.active_percent {
        out.push(Issue {
            field: at("brightness.standby_percent"),
            msg: i18n.cfg_err_standby_above_active().into(),
            blocking: true,
        });
    }
    if !reg.contains(&c.theme) {
        out.push(Issue {
            field: at("theme"),
            msg: i18n.theme_missing(&c.theme),
            blocking: false,
        });
    }
    if c.remote_nodes.enabled && c.remote_nodes.servers.is_empty() {
        out.push(Issue {
            field: at("remote_nodes.enabled"),
            msg: i18n.cfg_warn_no_servers().into(),
            blocking: false,
        });
    }
    if c.ui.night_mode == "auto" && !c.ui.night_active_parses() {
        out.push(Issue {
            field: at("ui.night_mode"),
            msg: i18n.cfg_warn_night_hours().into(),
            blocking: false,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_field_cycles_and_comes_back() {
        let reg = ThemeRegistry::builtin();
        for (i, f) in FIELDS.iter().enumerate() {
            let mut c = AppConfig::default();
            let before = (f.value)(&c);
            (f.adjust)(&mut c, true, &reg);
            assert_ne!((f.value)(&c), before, "{} cambia", f.key);
            assert_eq!(changed(&c, &AppConfig::default()), vec![i], "{}", f.key);
            if f.kind == Kind::Switch {
                (f.adjust)(&mut c, true, &reg);
            } else {
                (f.adjust)(&mut c, false, &reg);
            }
            // Las listas con valor por defecto fuera de la lista no vuelven exacto
            if !matches!(
                f.key,
                "screensaver_timeout_seconds" | "brightness.active_percent"
            ) {
                assert_eq!((f.value)(&c), before, "{} vuelve", f.key);
            }
        }
    }

    #[test]
    fn rows_and_buttons() {
        assert_eq!(rows(), FIELDS.len() + 4);
        assert_eq!(button_at(0), None);
        assert_eq!(button_at(row_of(Button::Reexec)), Some(Button::Reexec));
        assert_eq!(button_at(rows()), None);
        let keys: std::collections::HashSet<_> = FIELDS.iter().map(|f| f.key).collect();
        assert_eq!(keys.len(), FIELDS.len(), "claves únicas");
    }

    #[test]
    fn validation_blocks_only_real_errors() {
        let reg = ThemeRegistry::builtin();
        let i18n = I18n::new("es");
        let mut c = AppConfig::default();
        assert!(validate(&c, &reg, &i18n).is_empty());
        c.brightness.enabled = true;
        c.brightness.active_percent = 20;
        c.brightness.standby_percent = 40;
        c.theme = "no-existe".into();
        let issues = validate(&c, &reg, &i18n);
        let b: Vec<_> = issues.iter().filter(|i| i.blocking).collect();
        assert_eq!(b.len(), 1);
        assert_eq!(
            b[0].field,
            field_index("brightness.standby_percent").unwrap()
        );
        assert!(issues
            .iter()
            .any(|i| !i.blocking && i.field == field_index("theme").unwrap()));
    }
}
