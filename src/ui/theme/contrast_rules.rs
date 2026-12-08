//! Reglas de contraste mínimo (WCAG) por par de slots, ver
//! `docs/dev/ui-temas-propuesta.md` §2.2. Se usan en los tests de los temas
//! incluidos y como avisos al cargar un tema de usuario.

use super::{contrast_ratio, Theme};
use ratatui::style::Color;

/// (primer plano, fondo, mínimo)
type Rule = (&'static str, &'static str, f64);

pub const RULES: &[Rule] = &[
    ("ink", "bg", 7.0),
    ("ink", "panel", 7.0),
    ("ink_muted", "bg", 4.5),
    ("ink_muted", "panel", 4.5),
    ("ink_muted", "panel2", 4.5),
    ("ink_dim", "bg", 4.5),
    ("ink_dim", "panel", 4.5),
    ("ink_dim", "panel2", 4.5),
    ("signal", "panel", 4.5),
    ("signal", "selection", 4.5),
    ("ink", "selection", 4.5),
    ("data", "panel", 4.5),
    ("nominal", "panel", 4.5),
    ("caution", "panel", 4.5),
    ("alert", "panel", 4.5),
    ("on_signal", "signal", 4.5),
    ("on_caution", "caution", 4.5),
    ("on_alert", "alert", 4.5),
    ("line_strong", "bg", 3.0),
    ("tick", "panel", 1.4),
    ("stale", "panel", 3.0),
];

fn slot(t: &Theme, name: &str) -> Color {
    match name {
        "bg" => t.bg,
        "panel" => t.panel,
        "panel2" => t.panel2,
        "line_strong" => t.line_strong,
        "tick" => t.tick,
        "ink" => t.ink,
        "ink_muted" => t.ink_muted,
        "ink_dim" => t.ink_dim,
        "signal" => t.signal,
        "on_signal" => t.on_signal,
        "data" => t.data,
        "caution" => t.caution,
        "on_caution" => t.on_caution,
        "alert" => t.alert,
        "on_alert" => t.on_alert,
        "nominal" => t.nominal,
        "selection" => t.selection,
        "stale" => t.stale,
        _ => Color::Reset,
    }
}

/// Pares que no cumplen, como `"fg/bg = 3.66 < 4.5"`. Los pares con un color
/// que no es `Rgb` (fondo del terminal) no se pueden medir y se omiten.
pub fn check(t: &Theme) -> Vec<String> {
    RULES
        .iter()
        .filter_map(|&(fg, bg, min)| {
            let r = contrast_ratio(slot(t, fg), slot(t, bg))?;
            (r < min).then(|| format!("{fg}/{bg} = {r:.2} < {min}"))
        })
        .collect()
}
