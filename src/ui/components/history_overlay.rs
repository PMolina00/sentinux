//! Historial de avisos y acciones (U8, tecla `L`/`F2`) y el cuadro
//! "Abriendo `<addon>`…" (U11). Los dos son paneles centrados sobre la vista.

use crate::app::App;
use crate::models::AlertSeverity;
use crate::ui::widgets::hud::{cell_width, truncate_cells, FrameVariant, HudFrame};
use crate::ui::Ctx;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph};
use ratatui::Frame;

fn centered(area: Rect, width: u16, height: u16) -> Rect {
    let width = width.min(area.width);
    let height = height.min(area.height);
    Rect {
        x: area.x + (area.width - width) / 2,
        y: area.y + (area.height - height) / 2,
        width,
        height,
    }
}

/// Panel con las alertas activas y, debajo, los avisos y acciones recientes
/// (el más nuevo primero, con hora). Se desplaza con `App::history_scroll`.
pub fn render_history_overlay(f: &mut Frame, area: Rect, app: &App, ctx: &Ctx) {
    let area = area.intersection(f.area());
    if area.width < 20 || area.height < 6 {
        return;
    }
    let t = ctx.theme;
    let i18n = ctx.i18n;
    let width = area.width.min(110);
    let height = area.height.saturating_sub(2).clamp(6, 40);
    let popup = centered(area, width, height);
    f.render_widget(Clear, popup);
    let inner = HudFrame::new(i18n.history_title())
        .code("SYS.LOG")
        .variant(FrameVariant::Plate)
        .active(true)
        .render_frame(f, popup, ctx);
    if ctx.paint_bg {
        f.buffer_mut()
            .set_style(popup, Style::default().bg(t.panel2));
    }
    if inner.width < 8 || inner.height < 2 {
        return;
    }
    let w = inner.width as usize;
    let dim = Style::default().fg(t.ink_dim);
    let bold = |c| Style::default().fg(c).add_modifier(Modifier::BOLD);

    let mut lines: Vec<Line<'static>> = Vec::new();
    let alerts = &app.alert_manager.active_alerts;
    if !alerts.is_empty() {
        lines.push(Line::from(Span::styled(
            format!(" {}", i18n.history_alerts()),
            t.label_style(),
        )));
        for a in alerts {
            let (g, c) = match (&a.severity, ctx.ascii) {
                (AlertSeverity::Critical, false) => ("✕", t.alert),
                (AlertSeverity::Critical, true) => ("X", t.alert),
                (AlertSeverity::Warning, false) => ("▲", t.caution),
                (AlertSeverity::Warning, true) => ("^", t.caution),
                (AlertSeverity::Info, false) => ("●", t.data),
                (AlertSeverity::Info, true) => ("o", t.data),
            };
            let stamp = a.timestamp.format("%H:%M:%S").to_string();
            let room = w.saturating_sub(stamp.len() + 6);
            let text = if a.message.is_empty() {
                a.title.clone()
            } else {
                format!("{}: {}", a.title, a.message)
            };
            lines.push(Line::from(vec![
                Span::styled(format!(" {stamp} "), dim),
                Span::styled(g, bold(c)),
                Span::raw(" "),
                Span::styled(truncate_cells(&text, room), t.ink_style()),
            ]));
        }
        lines.push(Line::default());
    }
    lines.push(Line::from(Span::styled(
        format!(" {}", i18n.history_recent()),
        t.label_style(),
    )));
    if app.notices.is_empty() {
        lines.push(Line::from(Span::styled(
            format!(" {}", i18n.notices_empty()),
            t.stale_style(),
        )));
    }
    for (at, msg) in app.notices.iter().rev() {
        let stamp = at.format("%H:%M:%S").to_string();
        let room = w.saturating_sub(stamp.len() + 3);
        lines.push(Line::from(vec![
            Span::styled(format!(" {stamp} "), dim),
            Span::styled(truncate_cells(msg, room), t.ink_style()),
        ]));
    }

    // Última fila: ayuda de teclas; el resto es el cuerpo desplazable
    let body_h = inner.height as usize - 1;
    let max_scroll = lines.len().saturating_sub(body_h);
    let scroll = app.history_scroll.get().min(max_scroll);
    app.history_scroll.set(scroll);
    let body: Vec<Line> = lines.into_iter().skip(scroll).take(body_h).collect();
    f.render_widget(
        Paragraph::new(body),
        Rect {
            height: body_h as u16,
            ..inner
        },
    );
    f.render_widget(
        Paragraph::new(Line::from(Span::styled(
            truncate_cells(&format!(" {}", i18n.history_keys()), w),
            Style::default().fg(t.ink_muted),
        ))),
        Rect {
            y: inner.bottom() - 1,
            height: 1,
            ..inner
        },
    );
}

/// Cuadro corto "Abriendo `<nombre>`…" que se ve un instante antes de ceder
/// la terminal a una vista de addon.
pub fn render_opening(f: &mut Frame, area: Rect, name: &str, ctx: &Ctx) {
    let area = area.intersection(f.area());
    if area.width < 12 || area.height < 3 {
        return;
    }
    let t = ctx.theme;
    let text = ctx.i18n.opening_view(name);
    let width = (cell_width(&text) as u16 + 6).min(area.width);
    let popup = centered(area, width, 3);
    f.render_widget(Clear, popup);
    let inner = HudFrame::new("")
        .variant(FrameVariant::Plate)
        .active(true)
        .render_frame(f, popup, ctx);
    if ctx.paint_bg {
        f.buffer_mut()
            .set_style(popup, Style::default().bg(t.panel2));
    }
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    f.render_widget(
        Paragraph::new(Line::from(Span::styled(
            truncate_cells(&text, inner.width as usize),
            Style::default().fg(t.signal).add_modifier(Modifier::BOLD),
        )))
        .alignment(ratatui::layout::Alignment::Center),
        inner,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::Alert;
    use crate::ui::components::header::test_support::*;

    fn draw(app: &App, w: u16, h: u16) -> String {
        let fx = Fixture::new(false);
        text(&render(w, h, |f| {
            render_history_overlay(f, f.area(), app, &fx.ctx())
        }))
    }

    #[test]
    fn lists_alerts_and_recent_notices_newest_first() {
        let mut app = app();
        app.log_notice("clima sin red".into());
        app.log_notice("addon de vista Galería: salió con error".into());
        app.alert_manager.set_alerts(vec![Alert {
            id: "a".into(),
            title: "Disco /almacen 93%".into(),
            message: String::new(),
            severity: AlertSeverity::Warning,
            timestamp: chrono::Local::now(),
        }]);
        for (w, h) in [(80, 24), (170, 48), (227, 54)] {
            let s = draw(&app, w, h);
            assert!(s.contains("HISTORIAL DE AVISOS"), "{w}x{h}");
            assert!(s.contains("▲ Disco /almacen 93%"), "{w}x{h}");
            let new = s.find("Galería").expect("aviso nuevo");
            let old = s.find("clima sin red").expect("aviso viejo");
            assert!(new < old, "el más nuevo va primero");
        }
    }

    #[test]
    fn empty_history_and_small_areas_are_safe() {
        let app = app();
        assert!(draw(&app, 80, 24).contains("sin avisos"));
        for (w, h) in TINY {
            draw(&app, w, h);
        }
    }

    #[test]
    fn opening_frame_names_the_addon() {
        let fx = Fixture::new(false);
        for (w, h) in [(80, 24), (227, 54)] {
            let s = text(&render(w, h, |f| {
                render_opening(f, f.area(), "Galería", &fx.ctx())
            }));
            assert!(s.contains("Abriendo Galería…"), "{w}x{h}");
        }
    }
}
