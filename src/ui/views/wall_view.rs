//! Vista pared (U5, tecla `w`): para leer a 3 m. Un mosaico con una tarjeta por
//! nodo (el local primero): lámpara + estado en palabra y, en dígitos grandes,
//! CPU, RAM y el peor disco. El nivel se marca con glifo + palabra, no solo con
//! color. Tolera de 1 a 8+ nodos: con poco espacio baja a líneas de texto.

use crate::app::App;
use crate::models::{DiskMetrics, SystemMetrics};
use crate::ui::components::render_header;
use crate::ui::widgets::big_clock::{BigClock, DIGIT_ROWS};
use crate::ui::widgets::hud::{cell_width, truncate_cells, FrameVariant, HudFrame};
use crate::ui::widgets::hud::{LampState, StatusLamp};
use crate::ui::Ctx;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

/// Ancho mínimo del interior de una tarjeta para tres columnas de dígitos grandes.
const BIG_MIN_WIDTH: u16 = 42;
/// Filas necesarias: estado + hueco + rótulos + dígitos.
const BIG_MIN_HEIGHT: u16 = 3 + DIGIT_ROWS;

/// Lo que se muestra de un nodo.
struct WallNode {
    name: String,
    online: bool,
    cpu: Option<f64>,
    ram: Option<f64>,
    disk: Option<f64>,
}

fn worst_disk(disks: &[DiskMetrics]) -> Option<f64> {
    disks
        .iter()
        .filter(|d| d.is_accessible)
        .map(|d| d.used_percent)
        .fold(None, |m: Option<f64>, v| Some(m.map_or(v, |x| x.max(v))))
}

fn nodes(app: &App, ctx: &Ctx) -> Vec<WallNode> {
    let from_system =
        |name: String, online: bool, s: Option<&SystemMetrics>, d: &[DiskMetrics]| WallNode {
            name,
            online,
            cpu: s.filter(|_| online).map(|s| f64::from(s.cpu_global_usage)),
            ram: s.filter(|_| online).map(|s| f64::from(s.ram_used_percent)),
            disk: if online { worst_disk(d) } else { None },
        };
    let host = app.system.hostname.trim();
    let local_name = if host.is_empty() {
        ctx.i18n.tab_local().to_string()
    } else {
        host.to_string()
    };
    let mut out = vec![from_system(local_name, true, Some(&app.system), &app.disks)];
    for n in &app.remote_nodes {
        out.push(from_system(
            n.name.clone(),
            n.is_online,
            n.system.as_ref(),
            &n.disks,
        ));
    }
    out
}

/// Columnas del mosaico según cantidad de nodos y ancho disponible.
pub fn grid_columns(count: usize, width: u16) -> usize {
    let by_count = match count {
        0 | 1 => 1,
        2 => 2,
        3..=4 => 2,
        5..=6 => 3,
        _ => 4,
    };
    // Cada tarjeta necesita al menos ~38 celdas para ser legible
    let by_width = (width / 38).max(1) as usize;
    by_count.min(by_width).max(1)
}

/// Nivel de un porcentaje: glifo, palabra y color (umbrales 75 / 90).
fn level(pct: f64, ctx: &Ctx) -> (Option<(&'static str, &'static str)>, Color) {
    let t = ctx.theme;
    let en = ctx.i18n.lang == crate::i18n::Language::En;
    if pct >= 90.0 {
        (
            Some((
                if ctx.ascii { "X" } else { "✕" },
                if en { "LIMIT" } else { "LÍMITE" },
            )),
            t.alert,
        )
    } else if pct >= 75.0 {
        (
            Some((
                if ctx.ascii { "^" } else { "▲" },
                if en { "HIGH" } else { "ALTO" },
            )),
            t.caution,
        )
    } else {
        (None, t.ink)
    }
}

fn pct_text(v: Option<f64>) -> String {
    v.map_or("--".to_string(), |v| {
        format!("{}", v.round().clamp(0.0, 100.0) as u32)
    })
}

pub fn render_wall_view(f: &mut Frame, area: Rect, app: &App, ctx: &Ctx) {
    let area = area.intersection(f.area());
    if area.width == 0 || area.height == 0 {
        return;
    }
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(2), Constraint::Min(1)])
        .split(area);
    render_header(f, rows[0], app, ctx.theme, ctx.icons, ctx.i18n);
    let body = rows[1];
    if body.width < 8 || body.height < 3 {
        return;
    }

    let list = nodes(app, ctx);
    let cols = grid_columns(list.len(), body.width);
    let nrows = list.len().div_ceil(cols);
    let row_rects = Layout::default()
        .direction(Direction::Vertical)
        .constraints(vec![Constraint::Ratio(1, nrows as u32); nrows])
        .split(body);
    for (r, chunk) in list.chunks(cols).enumerate() {
        let col_rects = Layout::default()
            .direction(Direction::Horizontal)
            .constraints(vec![Constraint::Ratio(1, cols as u32); cols])
            .split(row_rects[r]);
        for (c, node) in chunk.iter().enumerate() {
            render_node(f, col_rects[c], node, ctx);
        }
    }
}

fn render_node(f: &mut Frame, area: Rect, node: &WallNode, ctx: &Ctx) {
    let t = ctx.theme;
    let worst = [node.cpu, node.ram, node.disk]
        .into_iter()
        .flatten()
        .fold(0.0_f64, f64::max);
    let (lamp, border_active) = if !node.online {
        (LampState::Alert, false)
    } else if worst >= 90.0 {
        (LampState::Alert, true)
    } else if worst >= 75.0 {
        (LampState::Caution, true)
    } else {
        (LampState::Nominal, false)
    };
    let inner = HudFrame::new(&node.name)
        .variant(FrameVariant::Bracket)
        .active(border_active)
        .render_frame(f, area, ctx);
    if inner.width < 6 || inner.height == 0 {
        return;
    }

    // Estado en palabra: la lámpara siempre lleva su texto
    let state_word = if node.online {
        lamp.word(ctx.i18n.lang).to_string()
    } else {
        ctx.i18n.wall_offline().to_string()
    };
    let lamp_spans = StatusLamp::new(lamp).word(state_word).spans(ctx);
    let state_line = Line::from(
        std::iter::once(Span::raw(" "))
            .chain(lamp_spans)
            .collect::<Vec<_>>(),
    );
    f.render_widget(Paragraph::new(state_line), Rect { height: 1, ..inner });
    if inner.height < 2 {
        return;
    }
    let body = Rect {
        y: inner.y + 1,
        height: inner.height - 1,
        ..inner
    };

    let metrics = [
        ("CPU", node.cpu),
        ("RAM", node.ram),
        (ctx.i18n.wall_worst_disk(), node.disk),
    ];

    if inner.width >= BIG_MIN_WIDTH && body.height >= BIG_MIN_HEIGHT - 1 {
        render_big(f, body, &metrics, node.online, ctx);
    } else {
        // Compacto: una línea por métrica, en negrita
        for (i, (label, v)) in metrics.iter().enumerate() {
            if i as u16 >= body.height {
                break;
            }
            let (lv, color) = v.map_or((None, t.ink_dim), |p| level(p, ctx));
            let mut spans = vec![
                Span::styled(format!(" {label:<5}"), t.label_style()),
                Span::styled(
                    format!("{:>3}%", pct_text(*v)),
                    Style::default().fg(color).add_modifier(Modifier::BOLD),
                ),
            ];
            if let Some((g, w)) = lv {
                spans.push(Span::styled(
                    format!(" {g} {w}"),
                    Style::default().fg(color).add_modifier(Modifier::BOLD),
                ));
            }
            f.render_widget(
                Paragraph::new(Line::from(spans)),
                Rect {
                    y: body.y + i as u16,
                    height: 1,
                    ..body
                },
            );
        }
    }
}

/// Tres columnas con rótulo y dígitos de bloque, centradas en vertical.
fn render_big(
    f: &mut Frame,
    body: Rect,
    metrics: &[(&str, Option<f64>); 3],
    online: bool,
    ctx: &Ctx,
) {
    let t = ctx.theme;
    let block_h = 1 + DIGIT_ROWS;
    let top = body.y + body.height.saturating_sub(block_h + 1) / 2 + 1;
    let top = top.min(body.bottom().saturating_sub(block_h));
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Ratio(1, 3); 3])
        .split(body);
    for (col, (label, v)) in cols.iter().zip(metrics) {
        let (lv, color) = v.map_or((None, t.ink_dim), |p| level(p, ctx));
        let digits = pct_text(*v);
        let style = Style::default().fg(color).add_modifier(Modifier::BOLD);
        // Bloque centrado en su columna: ancho de los dígitos o del rótulo, el mayor
        let word_w = lv
            .filter(|_| online)
            .map_or(0, |(g, w)| cell_width(&format!(" {g} {w}")));
        let block_w = (BigClock::width(&digits) as usize + 1).max(label.len() + word_w);
        let pad = " ".repeat((col.width as usize).saturating_sub(block_w + 1) / 2 + 1);
        let mut head = vec![
            Span::raw(pad.clone()),
            Span::styled(label.to_string(), t.label_style()),
        ];
        if let (Some((g, w)), true) = (lv, online) {
            head.push(Span::styled(format!(" {g} {w}"), style));
        }
        let head_line = Line::from(head);
        let mut lines = vec![head_line];
        for (i, l) in BigClock::lines(&digits, style, true, ctx.ascii)
            .into_iter()
            .enumerate()
        {
            let mut spans = vec![Span::raw(pad.clone())];
            spans.extend(l.spans);
            if i == DIGIT_ROWS as usize - 1 {
                spans.push(Span::styled("%", style));
            }
            lines.push(Line::from(spans));
        }
        let w = col.width.saturating_sub(1);
        let lines: Vec<Line> = lines
            .into_iter()
            .map(|l| {
                if l.width() > w as usize {
                    let s: String = l.spans.iter().map(|s| s.content.as_ref()).collect();
                    Line::from(truncate_cells(&s, w as usize))
                } else {
                    l
                }
            })
            .collect();
        f.render_widget(
            Paragraph::new(lines),
            Rect {
                y: top,
                height: block_h.min(body.bottom().saturating_sub(top)),
                width: w,
                ..*col
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::components::header::test_support::*;

    fn wall(app: &App, w: u16, h: u16) -> String {
        let fx = Fixture::new(false);
        text(&render(w, h, |f| {
            render_wall_view(f, f.area(), app, &fx.ctx())
        }))
    }

    fn loaded() -> App {
        let mut a = app();
        a.system.cpu_global_usage = 42.0;
        a.system.ram_used_percent = 61.0;
        a.remote_nodes[0].system = Some(SystemMetrics {
            cpu_global_usage: 93.0,
            ram_used_percent: 80.0,
            ..Default::default()
        });
        a
    }

    #[test]
    fn grid_columns_follow_count_and_width() {
        assert_eq!(grid_columns(1, 200), 1);
        assert_eq!(grid_columns(3, 170), 2);
        assert_eq!(grid_columns(6, 227), 3);
        assert_eq!(grid_columns(8, 227), 4);
        assert_eq!(grid_columns(8, 60), 1);
    }

    #[test]
    fn shows_state_words_levels_and_big_digits() {
        let a = loaded();
        for (w, h) in [(80, 24), (170, 48), (227, 54)] {
            let s = wall(&a, w, h);
            assert!(s.contains("EN LÍNEA"), "{w}x{h}");
            assert!(s.contains("SIN CONEXIÓN"), "{w}x{h}");
            assert!(s.contains("✕ LÍMITE"), "{w}x{h}\n{s}");
            assert!(s.contains("▲ ALTO"), "{w}x{h}");
            assert!(s.contains("CPU") && s.contains("RAM") && s.contains("DISCO"));
        }
        // En grande hay bloques de dígitos (80x24 baja a texto)
        assert!(wall(&a, 170, 48).contains('█'));
        assert!(wall(&a, 80, 24).contains("42%"));
    }

    #[test]
    fn tolerates_many_nodes_and_tiny_areas() {
        let mut a = loaded();
        for i in 0..6 {
            let mut n = a.remote_nodes[0].clone();
            n.id = format!("n{i}");
            n.name = format!("Nodo {i}");
            a.remote_nodes.push(n);
        }
        for (w, h) in [(80, 24), (170, 48), (227, 54), (40, 10)] {
            let s = wall(&a, w, h);
            assert!(!s.is_empty());
        }
        let s = wall(&a, 227, 54);
        assert!(s.contains("NODO 5"));
        for (w, h) in TINY {
            wall(&a, w, h);
        }
    }
}
