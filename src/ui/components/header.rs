use crate::app::{App, Tab};
use crate::i18n::I18n;
use crate::ui::theme::Theme;
use crate::ui::widgets::hud::{cell_width, pad_num, truncate_cells, Readout};
use crate::ui::widgets::Icons;
use crate::ui::Ctx;
use chrono::Local;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{BorderType, Paragraph};
use ratatui::Frame;

/// Ancho a partir del cual se muestran el uptime y el host.
const UPTIME_MIN_WIDTH: u16 = 100;
/// Ancho a partir del cual se muestran la fecha, el brillo y los nombres completos.
const WIDE_MIN_WIDTH: u16 = 150;

/// Cabecera: `SENTINUX` + pestañas numeradas a la izquierda, reloj y fecha a
/// la derecha. Usa la primera fila del área; la segunda (si hay) es la línea
/// que la separa del contenido.
pub fn render_header(
    f: &mut Frame,
    area: Rect,
    app: &App,
    theme: &Theme,
    icons: &Icons,
    i18n: &I18n,
) {
    let ctx = Ctx::from_app(theme, icons, i18n, BorderType::Plain, app);
    render_header_ctx(f, area, app, &ctx);
}

fn render_header_ctx(f: &mut Frame, area: Rect, app: &App, ctx: &Ctx) {
    let area = area.intersection(f.area());
    if area.width == 0 || area.height == 0 {
        return;
    }
    let t = ctx.theme;
    if ctx.paint_bg {
        f.buffer_mut().set_style(area, Style::default().bg(t.panel));
    }
    let row = Rect { height: 1, ..area };
    let width = area.width;

    // --- derecha: [fecha] [brillo] reloj
    let now = Local::now();
    let mut right: Vec<Span<'static>> = Vec::new();
    if width >= WIDE_MIN_WIDTH {
        right.push(Span::styled(
            ctx.i18n.format_date(&now).to_uppercase(),
            Style::default().fg(t.ink_dim),
        ));
        right.push(Span::raw("  "));
        let bright = ctx.i18n.label_brightness().to_uppercase();
        right.extend(
            Readout::new(
                &bright,
                pad_num(u64::from(app.brightness.current_percent), 3),
            )
            .unit("%")
            .spans(ctx),
        );
        right.push(Span::raw("  "));
    }
    right.push(Span::styled(
        now.format("%H:%M:%S").to_string(),
        Style::default().fg(t.ink).add_modifier(Modifier::BOLD),
    ));
    right.push(Span::raw(" "));
    let right_w = spans_width(&right);

    // --- izquierda: marca [host uptime] pestañas
    let mut left: Vec<Span<'static>> = vec![Span::styled(" SENTINUX", t.signal_style())];
    if ctx.jp {
        left.push(Span::styled(" 監視", Style::default().fg(t.signal)));
    }
    if width >= UPTIME_MIN_WIDTH {
        left.push(Span::raw("  "));
        left.push(Span::styled(
            truncate_cells(&app.system.hostname, 20),
            Style::default().fg(t.ink),
        ));
        left.push(Span::raw(" "));
        left.extend(
            Readout::new(ctx.i18n.hud_uptime_label(), app.system.format_uptime()).spans(ctx),
        );
    }

    let budget = (width as usize).saturating_sub(right_w);
    let head_w = spans_width(&left) + 1;
    // Nombres de nodo cada vez más cortos hasta que entren las pestañas
    let name_max: &[usize] = if width >= WIDE_MIN_WIDTH {
        &[usize::MAX, 8, 6, 4]
    } else {
        &[8, 6, 4]
    };
    let mut tabs = Vec::new();
    for &max in name_max {
        tabs = tab_spans(app, ctx, max);
        if head_w + spans_width(&tabs) <= budget {
            break;
        }
    }
    // Con muchas pestañas que no entran ni con nombres cortos: solo la activa y `3/12`
    if head_w + spans_width(&tabs) > budget && app.tabs().len() > 1 {
        tabs = active_tab_only(app, ctx);
    }
    if app.tabs().len() > 1 {
        left.push(Span::raw(" "));
        left.extend(tabs);
    }

    let left_w = (width as usize).saturating_sub(right_w) as u16;
    if left_w > 0 {
        f.render_widget(
            Paragraph::new(Line::from(left)),
            Rect {
                width: left_w,
                ..row
            },
        );
    }
    let rw = (right_w as u16).min(width);
    f.render_widget(
        Paragraph::new(Line::from(right)),
        Rect {
            x: row.x + width - rw,
            width: rw,
            ..row
        },
    );

    // Segunda fila: línea de estado global sobre la regla que separa el contenido
    if area.height >= 2 {
        let status_row = Rect {
            y: area.y + 1,
            height: 1,
            ..area
        };
        super::status_line::render(f.buffer_mut(), status_row, app, ctx);
    }
}

/// Pestañas como selector numerado: ` 01 LOCAL │ 02 NODO3 │ … `.
/// La activa va invertida en `signal`; un nodo caído lleva marca de `alert`.
fn tab_spans(app: &App, ctx: &Ctx, name_max: usize) -> Vec<Span<'static>> {
    let t = ctx.theme;
    let tabs = app.tabs();
    let sep = if ctx.ascii { "|" } else { "│" };
    let mark = if ctx.ascii { "!" } else { "●" };
    let mut out = Vec::new();
    for (idx, tab) in tabs.iter().enumerate() {
        let (label, down) = match tab {
            Tab::Local => (ctx.i18n.tab_local().to_uppercase(), false),
            Tab::Remote(i) => match app.remote_nodes.get(*i) {
                Some(node) => (short(&node.name, name_max).to_uppercase(), !node.is_online),
                None => ("?".to_string(), true),
            },
            Tab::Nodes => (ctx.i18n.tab_nodes().to_uppercase(), false),
            Tab::Assistant => (ctx.i18n.tab_assistant().to_uppercase(), false),
        };
        if idx > 0 {
            out.push(Span::styled(sep, t.line_style()));
        }
        let num = pad_num(idx as u64 + 1, 2);
        if idx == app.active_tab {
            let on = Style::default()
                .fg(t.on_signal)
                .bg(t.signal)
                .add_modifier(Modifier::BOLD);
            let mut text = format!(" {num} {label}");
            if down {
                text.push(' ');
                text.push_str(mark);
            }
            text.push(' ');
            out.push(Span::styled(text, on));
        } else {
            out.push(Span::styled(
                format!(" {num} "),
                Style::default().fg(t.ink_dim),
            ));
            let label_style = if down {
                Style::default().fg(t.alert)
            } else {
                Style::default().fg(t.ink_muted)
            };
            out.push(Span::styled(label, label_style));
            if down {
                out.push(Span::styled(
                    format!(" {mark}"),
                    Style::default().fg(t.alert).add_modifier(Modifier::BOLD),
                ));
            }
            out.push(Span::raw(" "));
        }
    }
    out
}

/// Alternativa compacta cuando no entran todas las pestañas: `‹ 03 NODO3 › 3/12`.
fn active_tab_only(app: &App, ctx: &Ctx) -> Vec<Span<'static>> {
    let t = ctx.theme;
    let all = tab_spans(app, ctx, 6);
    // La activa es el tramo invertido (único con fondo `signal`)
    let active: Vec<Span<'static>> = all
        .into_iter()
        .filter(|s| s.style.bg == Some(t.signal))
        .collect();
    let (l, r) = if ctx.ascii {
        ("<", ">")
    } else {
        ("‹", "›")
    };
    let mut out = vec![Span::styled(
        format!("{l} "),
        Style::default().fg(t.ink_dim),
    )];
    out.extend(active);
    out.push(Span::styled(
        format!(" {r} {}/{}", app.active_tab + 1, app.tabs().len()),
        Style::default().fg(t.ink_muted),
    ));
    out
}

fn spans_width(spans: &[Span]) -> usize {
    spans.iter().map(|s| cell_width(&s.content)).sum()
}

/// Nombre de nodo para la pestaña: completo si `max` es ilimitado; si no, la
/// primera palabra cortada a `max` celdas.
fn short(name: &str, max: usize) -> String {
    if max == usize::MAX {
        return name.to_string();
    }
    let word = name.split_whitespace().next().unwrap_or(name);
    truncate_cells(word, max)
}

/// Utilidades de prueba compartidas por los componentes de cabecera, pie,
/// ayuda y banners.
#[cfg(test)]
pub(crate) mod test_support {
    use crate::app::App;
    use crate::config::{AppConfig, RemoteServerConfig};
    use crate::i18n::I18n;
    use crate::models::{RemoteNodeMetrics, SystemMetrics};
    use crate::ui::theme::{ColorMode, Theme};
    use crate::ui::widgets::Icons;
    use crate::ui::Ctx;
    use ratatui::backend::TestBackend;
    use ratatui::buffer::Buffer;
    use ratatui::widgets::BorderType;
    use ratatui::{Frame, Terminal};

    pub const SIZES: [(u16, u16); 3] = [(80, 24), (120, 40), (40, 10)];
    /// Tamaños degenerados que no deben hacer panic.
    pub const TINY: [(u16, u16); 4] = [(1, 1), (20, 1), (20, 3), (20, 10)];

    /// App con dos nodos remotos: nodo3 en línea, nodo4 caído.
    pub fn app() -> App {
        let mut config = AppConfig {
            language: "es".into(),
            ..Default::default()
        };
        config.ui.icon_style = "unicode".into();
        config.remote_nodes.enabled = true;
        config.remote_nodes.servers = vec![
            RemoteServerConfig {
                id: "nodo3-server".into(),
                name: "Nodo3 Server".into(),
                address: "http://192.168.10.20:9095".into(),
                alert_on_disconnect: true,
                token: None,
            },
            RemoteServerConfig {
                id: "nodo4-server".into(),
                name: "Nodo4 Cloud".into(),
                address: "http://10.0.0.4:9095".into(),
                alert_on_disconnect: true,
                token: None,
            },
        ];
        config.assistant.enabled = true;
        let mut app = App::new(config);
        app.system = SystemMetrics {
            hostname: "nodo1-server".into(),
            uptime_seconds: 90_000,
            ..Default::default()
        };
        let mut nodo3 = RemoteNodeMetrics::new_offline(
            "nodo3-server".into(),
            "Nodo3 Server".into(),
            "http://192.168.10.20:9095".into(),
            true,
        );
        nodo3.is_online = true;
        let nodo4 = RemoteNodeMetrics::new_offline(
            "nodo4-server".into(),
            "Nodo4 Cloud".into(),
            "http://10.0.0.4:9095".into(),
            true,
        );
        app.remote_nodes = vec![nodo3, nodo4];
        app
    }

    pub struct Fixture {
        pub theme: Theme,
        pub icons: Icons,
        pub i18n: I18n,
        pub ascii: bool,
    }

    impl Fixture {
        pub fn new(ascii: bool) -> Self {
            Self {
                theme: Theme::get("sec9", false),
                icons: Icons::from_style(if ascii { "ascii" } else { "unicode" }),
                i18n: I18n::new("es"),
                ascii,
            }
        }
        pub fn ctx(&self) -> Ctx<'_> {
            Ctx {
                theme: &self.theme,
                icons: &self.icons,
                i18n: &self.i18n,
                border: BorderType::Plain,
                jp: false,
                frame: 0,
                ascii: self.ascii,
                paint_bg: true,
                color_mode: ColorMode::TrueColor,
                vga: false,
            }
        }
    }

    /// Dibuja con `draw` en una terminal de prueba y devuelve el buffer.
    pub fn render(w: u16, h: u16, draw: impl FnOnce(&mut Frame)) -> Buffer {
        let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
        terminal.draw(draw).unwrap();
        terminal.backend().buffer().clone()
    }

    pub fn row(buf: &Buffer, y: u16) -> String {
        (0..buf.area.width)
            .map(|x| buf[(x, y)].symbol().to_string())
            .collect()
    }

    pub fn text(buf: &Buffer) -> String {
        (0..buf.area.height).map(|y| row(buf, y) + "\n").collect()
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::*;
    use super::*;

    fn header(app: &App, w: u16, h: u16, ascii: bool) -> ratatui::buffer::Buffer {
        let fx = Fixture::new(ascii);
        render(w, h, |f| {
            let area = Rect {
                height: 2.min(f.area().height),
                ..f.area()
            };
            render_header_ctx(f, area, app, &fx.ctx());
        })
    }

    #[test]
    fn shows_brand_numbered_tabs_and_clock() {
        let app = app();
        for (w, h) in [(80, 24), (120, 40)] {
            let buf = header(&app, w, h, false);
            let top = row(&buf, 0);
            assert!(top.starts_with(" SENTINUX"), "{top}");
            assert!(top.contains("01 LOCAL"), "{w}: {top}");
            assert!(top.contains("05 ASISTENTE"), "{w}: {top}");
            assert!(top.contains("NODO4 ●"), "nodo caído marcado: {top}");
            assert!(!top.contains("NODO3 ●"), "{top}");
            // Reloj HH:MM:SS al final
            let clock = top.trim_end();
            let tail: String = clock.chars().rev().take(8).collect();
            assert_eq!(tail.chars().filter(|c| *c == ':').count(), 2, "{top}");
            let status = row(&buf, 1);
            assert!(
                status.contains("● TODO NOMINAL") && status.contains("───"),
                "{status}"
            );
        }
        let wide = row(&header(&app, 120, 40, false), 0);
        assert!(wide.contains("nodo1-server") && wide.contains("UPTIME 1d 1h 0m"));
        let narrow = row(&header(&app, 80, 24, false), 0);
        assert!(!narrow.contains("UPTIME"));
    }

    #[test]
    fn active_tab_is_inverted_in_signal() {
        let mut app = app();
        app.active_tab = 2;
        let fx = Fixture::new(false);
        let buf = header(&app, 120, 40, false);
        let top = row(&buf, 0);
        let x = top.find("03 NODO4").unwrap();
        let x = top[..x].chars().count() as u16;
        assert_eq!(buf[(x, 0)].bg, fx.theme.signal);
        assert_eq!(buf[(x, 0)].fg, fx.theme.on_signal);
        assert!(top.contains("03 NODO4 ● "), "marca también en la activa");
    }

    #[test]
    fn wide_shows_date_brightness_and_full_names() {
        let app = app();
        let top = row(&header(&app, 200, 40, false), 0);
        assert!(top.contains("BRILLO"), "{top}");
        assert!(top.contains("NODO3 SERVER"), "{top}");
    }

    #[test]
    fn ascii_mode_uses_ascii_marks() {
        let app = app();
        let buf = header(&app, 120, 40, true);
        let top = row(&buf, 0);
        assert!(top.contains("NODO4 !"), "{top}");
        assert!(top.contains('|') && !top.contains('│'));
        let status = row(&buf, 1);
        assert!(
            status.contains("o TODO NOMINAL") && status.contains("---"),
            "{status}"
        );
    }

    #[test]
    fn small_areas_do_not_panic() {
        let app = app();
        for (w, h) in SIZES.iter().chain(TINY.iter()) {
            header(&app, *w, *h, false);
            header(&app, *w, *h, true);
        }
        render(10, 2, |f| {
            render_header_ctx(f, Rect::default(), &app, &Fixture::new(false).ctx())
        });
    }
}

/// Volcado de la pantalla completa para revisar a ojo:
/// `cargo test dump_full_screen -- --ignored --nocapture`
#[cfg(test)]
#[test]
#[ignore]
fn dump_full_screen() {
    use test_support::*;
    let app = app();
    for (w, h) in [(120, 40), (80, 24)] {
        let buf = render(w, h, |f| crate::ui::render(f, &app));
        println!("===== {w}x{h} =====\n{}", text(&buf));
    }
}
