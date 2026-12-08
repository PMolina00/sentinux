//! Línea de estado global (U1/U10): una fila bajo la cabecera que responde a
//! "¿está todo bien?" sin leer tarjetas: nivel (glifo + palabra), nodos en
//! línea y antigüedad del dato más viejo. Nunca depende solo del color.

use crate::app::App;
use crate::events::CollectorKind;
use crate::models::AlertSeverity;
use crate::ui::components::freshness::{classify, Freshness};
use crate::ui::widgets::hud::{cell_width, truncate_cells};
use crate::ui::Ctx;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::Span;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Nominal,
    Attention,
    Critical,
}

/// Resumen del estado de la instalación (sin dibujar).
#[derive(Clone, Debug)]
pub struct Summary {
    pub level: Level,
    /// Cantidad de alertas del nivel mostrado
    pub count: usize,
    /// Título de la alerta más grave
    pub worst: Option<String>,
    pub nodes_ok: usize,
    pub nodes_total: usize,
    /// Edad en segundos del dato más viejo relevante (`None` = nada recibido aún)
    pub age_secs: Option<u64>,
    /// Algún dato relevante llegó tarde u obsoleto
    pub age_late: bool,
}

/// Colectores cuyo atraso importa para fiarse de la pantalla.
fn relevant(app: &App) -> Vec<CollectorKind> {
    let mut v = vec![
        CollectorKind::System,
        CollectorKind::Network,
        CollectorKind::Disks,
    ];
    if !app.remote_nodes.is_empty() {
        v.push(CollectorKind::RemoteNodes);
    }
    if app.config.assistant.enabled {
        v.push(CollectorKind::Assistant);
    }
    v
}

pub fn summarize(app: &App) -> Summary {
    let alerts = &app.alert_manager.active_alerts;
    let crit: Vec<_> = alerts
        .iter()
        .filter(|a| a.severity == AlertSeverity::Critical)
        .collect();
    let warn: Vec<_> = alerts
        .iter()
        .filter(|a| a.severity == AlertSeverity::Warning)
        .collect();
    let (level, count, worst) = if !crit.is_empty() {
        (Level::Critical, crit.len(), Some(crit[0].title.clone()))
    } else if !warn.is_empty() {
        (Level::Attention, warn.len(), Some(warn[0].title.clone()))
    } else {
        (Level::Nominal, 0, None)
    };

    let mut age_secs: Option<u64> = None;
    let mut age_late = false;
    for kind in relevant(app) {
        let (age, interval) = app.data_age(kind);
        if let Some(a) = age {
            age_secs = Some(age_secs.map_or(a.as_secs(), |m| m.max(a.as_secs())));
        }
        if !matches!(classify(age, interval), Freshness::Fresh) && age.is_some() {
            age_late = true;
        }
    }
    Summary {
        level,
        count,
        worst,
        nodes_ok: app.remote_nodes.iter().filter(|n| n.is_online).count(),
        nodes_total: app.remote_nodes.len(),
        age_secs,
        age_late,
    }
}

/// `3s`, `2m05s`, `1h02m`.
pub fn short_age(secs: u64) -> String {
    match secs {
        0..=59 => format!("{secs}s"),
        60..=3599 => format!("{}m{:02}s", secs / 60, secs % 60),
        _ => format!("{}h{:02}m", secs / 3600, (secs % 3600) / 60),
    }
}

fn glyph(level: Level, ascii: bool) -> &'static str {
    match (level, ascii) {
        (Level::Nominal, false) => "●",
        (Level::Attention, false) => "▲",
        (Level::Critical, false) => "✕",
        (Level::Nominal, true) => "o",
        (Level::Attention, true) => "^",
        (Level::Critical, true) => "X",
    }
}

fn span_w(spans: &[Span]) -> usize {
    spans.iter().map(|s| cell_width(&s.content)).sum()
}

/// Dibuja la línea en `row` (1 fila) y rellena el resto con la regla.
pub fn render(buf: &mut Buffer, row: Rect, app: &App, ctx: &Ctx) {
    let row = row.intersection(buf.area);
    if row.width == 0 || row.height == 0 {
        return;
    }
    let t = ctx.theme;
    let i18n = ctx.i18n;
    let s = summarize(app);
    let width = row.width as usize;

    let (lvl_color, lvl_word) = match s.level {
        Level::Nominal => (t.nominal, i18n.status_nominal().to_string()),
        Level::Attention => (t.caution, i18n.status_attention(s.count)),
        Level::Critical => (t.alert, i18n.status_critical(s.count)),
    };
    let bold = |c| Style::default().fg(c).add_modifier(Modifier::BOLD);

    // Nodos
    let mut nodes: Vec<Span<'static>> = Vec::new();
    if s.nodes_total > 0 {
        let lvl = if s.nodes_ok == s.nodes_total {
            Level::Nominal
        } else if s.nodes_ok == 0 {
            Level::Critical
        } else {
            Level::Attention
        };
        let c = match lvl {
            Level::Nominal => t.nominal,
            Level::Attention => t.caution,
            Level::Critical => t.alert,
        };
        nodes.push(Span::styled(glyph(lvl, ctx.ascii), bold(c)));
        nodes.push(Span::styled(
            format!(" {}/{} {}", s.nodes_ok, s.nodes_total, i18n.status_nodes()),
            bold(c),
        ));
    }

    // Antigüedad del dato
    let (age_text, age_style) = match s.age_secs {
        Some(a) => (
            i18n.status_data_age(&short_age(a)),
            if s.age_late {
                bold(t.caution)
            } else {
                Style::default().fg(t.ink_muted)
            },
        ),
        None => (i18n.status_data_none().to_string(), bold(t.caution)),
    };
    let mut data: Vec<Span<'static>> = Vec::new();
    if s.age_late || s.age_secs.is_none() {
        data.push(Span::styled(glyph(Level::Attention, ctx.ascii), age_style));
        data.push(Span::raw(" "));
    }
    data.push(Span::styled(age_text, age_style));

    // Reparto del ancho: el estado manda; primero se descartan los nodos y luego el dato
    let sep = "  ";
    let state_min = cell_width(&lvl_word) + 2;
    let base = 2 + state_min;
    let data_w = sep.len() + span_w(&data);
    let nodes_w = sep.len() + span_w(&nodes);
    let show_data = base + data_w <= width;
    let used_data = if show_data { data_w } else { 0 };
    let show_nodes = !nodes.is_empty() && base + used_data + nodes_w <= width;
    let used_nodes = if show_nodes { nodes_w } else { 0 };
    let state_room = width.saturating_sub(2 + used_data + used_nodes);

    let mut spans: Vec<Span<'static>> = vec![Span::raw(" ")];
    let mut state: Vec<Span<'static>> = vec![
        Span::styled(glyph(s.level, ctx.ascii), bold(lvl_color)),
        Span::styled(format!(" {lvl_word}"), bold(lvl_color)),
    ];
    if let Some(w) = &s.worst {
        let used = span_w(&state) + 2;
        let room = state_room.saturating_sub(used);
        if room >= 6 {
            state.push(Span::styled(": ", bold(lvl_color)));
            state.push(Span::styled(truncate_cells(w, room), t.ink_style()));
        }
    }
    spans.extend(state);
    if show_nodes {
        spans.push(Span::raw(sep));
        spans.extend(nodes);
    }
    if show_data {
        spans.push(Span::raw(sep));
        spans.extend(data);
    }
    spans.push(Span::raw(" "));

    // Regla de fondo y encima la línea
    let rule = if ctx.ascii { "-" } else { "─" };
    for x in row.left()..row.right() {
        if let Some(cell) = buf.cell_mut((x, row.y)) {
            cell.set_symbol(rule);
            cell.set_style(t.line_style());
        }
    }
    let mut x = row.x;
    for sp in spans {
        let w = cell_width(&sp.content) as u16;
        if x + w > row.right() {
            break;
        }
        buf.set_stringn(x, row.y, &sp.content, w as usize, sp.style);
        x += w;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::Alert;
    use crate::ui::components::header::test_support as ts;
    use crate::ui::components::header::test_support::{app, row, Fixture};
    use ratatui::layout::Rect;

    fn alert(sev: AlertSeverity, title: &str) -> Alert {
        Alert {
            id: title.into(),
            title: title.into(),
            message: String::new(),
            severity: sev,
            timestamp: chrono::Local::now(),
        }
    }

    fn line(app: &App, w: u16, ascii: bool) -> String {
        let fx = Fixture::new(ascii);
        let buf = ts::render(w, 3, |f| {
            let area = Rect::new(0, 1, f.area().width, 1);
            render(f.buffer_mut(), area, app, &fx.ctx());
        });
        row(&buf, 1)
    }

    #[test]
    fn nominal_shows_word_glyph_nodes_and_data_age() {
        let app = app();
        for w in [80, 170, 227] {
            let l = line(&app, w, false);
            assert!(l.contains("● TODO NOMINAL"), "{w}: {l}");
            assert!(l.contains("▲ 1/2 NODOS"), "{w}: {l}");
            assert!(l.contains("DATOS"), "{w}: {l}");
        }
        assert!(line(&app, 80, true).contains("o TODO NOMINAL"));
    }

    #[test]
    fn attention_and_critical_summarize_the_worst_alert() {
        let mut app = app();
        app.alert_manager
            .set_alerts(vec![alert(AlertSeverity::Warning, "Disco /almacen 93%")]);
        for w in [80, 170, 227] {
            let l = line(&app, w, false);
            assert!(l.contains("▲ 1 ATENCIÓN: Disco /almacen 93%"), "{w}: {l}");
        }
        app.alert_manager.set_alerts(vec![
            alert(AlertSeverity::Warning, "CPU alta"),
            alert(AlertSeverity::Critical, "nodo4 sin datos"),
            alert(AlertSeverity::Critical, "otro"),
        ]);
        let l = line(&app, 170, false);
        assert!(l.contains("✕ 2 CRÍTICO: nodo4 sin datos"), "{l}");
        assert!(line(&app, 80, true).contains("X 2 CRÍTICO"));
    }

    #[test]
    fn narrow_widths_keep_the_state_and_never_overflow() {
        let mut app = app();
        app.alert_manager.set_alerts(vec![alert(
            AlertSeverity::Critical,
            "una alerta con un título muy largo que no cabe",
        )]);
        for w in [10, 20, 40, 80] {
            let l = line(&app, w, false);
            assert_eq!(l.chars().count(), w as usize, "{w}: {l}");
            if w >= 20 {
                assert!(l.contains("✕ 1 CRÍTICO"), "{w}: {l}");
            }
        }
    }

    #[test]
    fn short_age_formats() {
        assert_eq!(short_age(3), "3s");
        assert_eq!(short_age(125), "2m05s");
        assert_eq!(short_age(3720), "1h02m");
    }
}
