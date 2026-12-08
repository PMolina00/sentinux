use super::system_card::wants_ruler;
use crate::app::App;
use crate::models::NetworkMetrics;
use crate::ui::widgets::{braille, HudFrame, Readout};
use crate::ui::Ctx;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::Line;
use ratatui::widgets::{Paragraph, Sparkline};
use ratatui::Frame;

/// Tarjeta `TLM` con sparklines de los últimos minutos: CPU y RAM en `signal`
/// (lo local), bajada y subida en `data`.
pub fn render_trends_card(f: &mut Frame, area: Rect, app: &App, ctx: &Ctx) {
    let t = ctx.theme;
    let inner = HudFrame::new(ctx.i18n.title_trends())
        .jp("傾向")
        .code("TLM")
        .ruler(wants_ruler(area))
        .render_frame(f, area, ctx);
    if inner.height == 0 || inner.width < 20 {
        return;
    }

    let width = inner.width.saturating_sub(LABEL_WIDTH) as usize;
    let rx: Vec<u64> = tail(&app.network.rx_history, width);
    let tx: Vec<u64> = tail(&app.network.tx_history, width);
    let rx_now = app.network.rx_history.back().copied().unwrap_or(0);
    let tx_now = app.network.tx_history.back().copied().unwrap_or(0);

    // Con 2 o más filas por serie se dibuja un área braille de toda la
    // historia (remuestreada por máximo); con 1 fila, el Sparkline de
    // siempre (8 niveles por celda frente a 4 del braille).
    let per_row = (inner.height / 4).clamp(1, 4);
    let area_mode = per_row >= 2;
    // RX y TX comparten escala para que se puedan comparar a simple vista
    let net_max = app
        .network
        .rx_history
        .iter()
        .chain(app.network.tx_history.iter())
        .copied()
        .max()
        .unwrap_or(0) as f32;
    let pct = |h: &crate::models::history::History| Series::Area(h.iter().collect(), 100.0);
    let rate = |v: &std::collections::VecDeque<u64>| {
        Series::Area(v.iter().map(|&b| b as f32).collect(), net_max)
    };

    let rows: [(Line<'static>, Series, Color); 4] = [
        (
            Readout::new(
                "CPU",
                format!("{:>5.1}", app.cpu_history.last().unwrap_or(0.0)),
            )
            .unit("%")
            .line(ctx),
            if area_mode {
                pct(&app.cpu_history)
            } else {
                Series::Spark(app.cpu_history.tail_u64(width, 10.0), Some(1000))
            },
            t.signal,
        ),
        (
            Readout::new(
                "RAM",
                format!("{:>5.1}", app.ram_history.last().unwrap_or(0.0)),
            )
            .unit("%")
            .line(ctx),
            if area_mode {
                pct(&app.ram_history)
            } else {
                Series::Spark(app.ram_history.tail_u64(width, 10.0), Some(1000))
            },
            t.signal,
        ),
        (
            Readout::new("RX", format!("{:>9}", NetworkMetrics::format_rate(rx_now))).line(ctx),
            if area_mode {
                rate(&app.network.rx_history)
            } else {
                Series::Spark(rx, None)
            },
            t.data,
        ),
        (
            Readout::new("TX", format!("{:>9}", NetworkMetrics::format_rate(tx_now))).line(ctx),
            if area_mode {
                rate(&app.network.tx_history)
            } else {
                Series::Spark(tx, None)
            },
            t.data,
        ),
    ];

    // Repartir el alto entre las 4 series (de 1 a 4 líneas cada una)
    let shown = (inner.height / per_row).min(rows.len() as u16) as usize;
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints(vec![Constraint::Length(per_row); shown])
        .split(inner);

    for (row, chunk) in rows.into_iter().take(shown).zip(chunks.iter()) {
        let (label, series, color) = row;
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Length(LABEL_WIDTH), Constraint::Min(1)])
            .split(*chunk);
        let mut label_lines = vec![label];
        // Escala compartida de RX/TX bajo la lectura
        if matches!(series, Series::Area(..)) && color == t.data && chunk.height >= 2 {
            label_lines.push(Line::styled(
                ctx.i18n
                    .scale_max(&NetworkMetrics::format_rate(net_max as u64)),
                Style::default().fg(t.ink_dim),
            ));
        }
        f.render_widget(Paragraph::new(label_lines), cols[0]);
        match series {
            Series::Spark(data, max) => {
                let mut spark = Sparkline::default()
                    .data(&data)
                    .style(Style::default().fg(color));
                if let Some(m) = max {
                    spark = spark.max(m);
                }
                f.render_widget(spark, cols[1]);
            }
            Series::Area(values, max) => {
                let (w, h) = (cols[1].width as usize, cols[1].height as usize);
                let points = braille::resample_max(values.into_iter(), w * 2);
                let lines: Vec<Line> = braille::area_rows(&points, max, w, h, ctx.ascii)
                    .into_iter()
                    .map(Line::from)
                    .collect();
                f.render_widget(
                    Paragraph::new(lines).style(Style::default().fg(color)),
                    cols[1],
                );
            }
        }
    }
}

/// Serie de la tarjeta: Sparkline clásico (`datos`, `máx`) o área braille
/// (`valores` de la más vieja a la más nueva, `máx` de la escala).
enum Series {
    Spark(Vec<u64>, Option<u64>),
    Area(Vec<f32>, f32),
}

const LABEL_WIDTH: u16 = 15;

fn tail(values: &std::collections::VecDeque<u64>, width: usize) -> Vec<u64> {
    let skip = values.len().saturating_sub(width);
    values.iter().skip(skip).copied().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;
    use crate::ui::components::system_card::tests::{render_buf, screen, Fx, TINY};

    fn app() -> App {
        let mut app = App::new(AppConfig::default());
        app.system.cpu_global_usage = 42.0;
        app.system.ram_used_percent = 61.0;
        for i in 0..40 {
            app.network.rx_history.push_back(i * 100);
            app.network.tx_history.push_back(i * 10);
            app.record_system_sample();
        }
        app
    }

    #[test]
    fn labels_and_series_colors() {
        let fx = Fx::new();
        let ctx = fx.ctx(false);
        let app = app();
        let buf = render_buf(80, 12, |f| render_trends_card(f, f.area(), &app, &ctx));
        let s = screen(&buf);
        assert!(s.contains("TENDENCIAS") && s.contains("TLM") && s.contains("傾向"));
        assert!(s.contains("CPU  42.0 %") && s.contains("RAM  61.0 %"));
        assert!(s.contains("RX") && s.contains("TX"));
        // Con 12 filas hay regla
        assert!(s.contains('┊'));
        // Sparkline de CPU en signal y de RX en data
        let find = |label: &str| {
            (0..12)
                .find(|&y| {
                    crate::ui::components::system_card::tests::row_text(&buf, y).contains(label)
                })
                .unwrap()
        };
        let cpu_y = find("CPU ");
        let rx_y = find("RX ");
        let colored = |y: u16, c: Color| {
            (y..y + 2).any(|y| (16..79).any(|x| buf[(x, y)].fg == c && buf[(x, y)].symbol() != " "))
        };
        assert!(colored(cpu_y, fx.theme.signal));
        assert!(colored(rx_y, fx.theme.data));
    }

    #[test]
    fn tiny_and_empty() {
        let fx = Fx::new();
        let ctx = fx.ctx(true);
        let app = App::new(AppConfig::default());
        for (w, h) in TINY {
            render_buf(w.max(1), h.max(1), |f| {
                render_trends_card(f, Rect::new(0, 0, w, h), &app, &ctx)
            });
        }
    }

    #[test]
    fn braille_areas_with_shared_net_scale() {
        let fx = Fx::new();
        let ctx = fx.ctx(false);
        let app = app();
        let is_braille = |c: char| ('\u{2801}'..='\u{28FF}').contains(&c);
        // 12 filas: 2 por serie, área braille; RX/TX con escala común
        let buf = render_buf(80, 12, |f| render_trends_card(f, f.area(), &app, &ctx));
        let s = screen(&buf);
        assert!(s.chars().any(is_braille), "{s}");
        assert_eq!(s.matches("máx 3.8 KB/s").count(), 2, "{s}");
        // 6 filas: 1 por serie, vuelve el Sparkline de bloques
        let buf = render_buf(80, 6, |f| render_trends_card(f, f.area(), &app, &ctx));
        let s = screen(&buf);
        assert!(!s.chars().any(is_braille), "{s}");
        assert!(!s.contains("máx"));
    }
}
