use crate::app::{App, Tab};
use crate::models::critical_unacked;
use crate::ui::widgets::hud::{cell_width, truncate_cells, HazardBanner, HazardTone};
use crate::ui::Ctx;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::Frame;

/// Notificaciones críticas sin confirmar: (título, cuerpo).
fn pending(app: &App) -> Vec<(String, String)> {
    if !app.config.assistant.enabled {
        return Vec::new();
    }
    app.assistant
        .feed
        .as_ref()
        .map(|feed| {
            critical_unacked(feed, &app.assist.hidden)
                .into_iter()
                .map(|n| (n.title.clone(), n.body.clone()))
                .collect()
        })
        .unwrap_or_default()
}

/// Alto que ocupa el banner (0 si no hay críticas). En pantallas bajas muestra una sola.
///
/// Con `n` críticas visibles ocupa `n + 2` filas: franja, chapa con la primera,
/// una fila por cada una de las demás y franja con la indicación de cómo confirmar.
pub fn critical_banner_height(app: &App, screen_height: u16) -> u16 {
    let n = pending(app).len();
    if n == 0 {
        return 0;
    }
    // Salvapantallas con la crítica vencida: solo una línea indicadora
    if app.critical_compact() {
        return 1;
    }
    let shown = if screen_height >= 30 { n.min(2) } else { 1 };
    shown as u16 + 2
}

fn item_text(title: &str, body: &str) -> String {
    if body.is_empty() {
        title.to_string()
    } else {
        format!("{title} - {body}")
    }
}

/// Franja de peligro (WARNING) fija arriba de cualquier vista (también del
/// salvapantallas) mientras haya una notificación crítica sin confirmar.
pub fn render_critical_banner(f: &mut Frame, area: Rect, app: &App, ctx: &Ctx) {
    let area = area.intersection(f.area());
    let items = pending(app);
    if items.is_empty() || area.width == 0 || area.height == 0 || area.height == 2 {
        return;
    }
    let t = ctx.theme;
    let head = format!("{} ({})", ctx.i18n.critical_title(), items.len());

    // Una fila: solo la chapa y el contador
    if area.height == 1 {
        HazardBanner::new(HazardTone::Alert, head).render_frame(f, area, ctx);
        return;
    }

    let shown = (area.height as usize).saturating_sub(2).min(items.len());
    let (first_title, first_body) = &items[0];
    let title = format!("{head} · {}", item_text(first_title, first_body));
    let mark = if ctx.ascii { "!" } else { "●" };
    let body: Vec<Line> = items
        .iter()
        .take(shown)
        .skip(1)
        .map(|(title, body)| {
            let mut spans = vec![
                Span::styled(
                    format!("{mark} "),
                    Style::default().fg(t.alert).add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    title.clone(),
                    Style::default().fg(t.ink).add_modifier(Modifier::BOLD),
                ),
            ];
            if !body.is_empty() {
                spans.push(Span::styled(
                    format!(" - {body}"),
                    Style::default().fg(t.ink_muted),
                ));
            }
            Line::from(spans)
        })
        .collect();

    // Sin la franja inferior propia: la dibuja HazardBanner y encima va la indicación
    HazardBanner::new(HazardTone::Alert, title)
        .body(body)
        .render_frame(f, area, ctx);

    let on_tab =
        app.current_tab() == Tab::Assistant && app.view_mode == crate::app::ViewMode::Dashboard;
    let hint = if on_tab {
        ctx.i18n.critical_hint_here()
    } else {
        ctx.i18n.critical_hint_elsewhere()
    };
    let hint = format!(" {} ", hint.to_uppercase());
    let w = area.width as usize;
    if w >= 8 {
        let hint = truncate_cells(&hint, w - 4);
        let hw = cell_width(&hint) as u16;
        f.buffer_mut().set_stringn(
            area.right() - 2 - hw,
            area.bottom() - 1,
            &hint,
            hw as usize,
            Style::default()
                .fg(t.alert)
                .bg(t.alert_soft)
                .add_modifier(Modifier::BOLD),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::ViewMode;
    use crate::models::{AssistantFeed, FeedNotification};
    use crate::ui::components::header::test_support::*;
    use chrono::Local;

    fn with_criticals(n: usize) -> App {
        let mut app = app();
        app.assistant.feed = Some(AssistantFeed {
            version: 2,
            generated_at: Local::now().to_rfc3339(),
            notifications: (0..n)
                .map(|i| FeedNotification {
                    id: Some(format!("n-{i:012}")),
                    title: format!("Servicio caído {i}"),
                    body: "jellyfin no responde".into(),
                    severity: "critical".into(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        });
        app
    }

    fn banner(app: &App, w: u16, h: u16, ascii: bool) -> ratatui::buffer::Buffer {
        let fx = Fixture::new(ascii);
        let bh = critical_banner_height(app, h);
        render(w, h, |f| {
            let area = Rect {
                height: bh.min(f.area().height),
                ..f.area()
            };
            render_critical_banner(f, area, app, &fx.ctx());
        })
    }

    #[test]
    fn height_is_unchanged() {
        assert_eq!(critical_banner_height(&app(), 40), 0);
        let one = with_criticals(1);
        assert_eq!(critical_banner_height(&one, 24), 3);
        assert_eq!(critical_banner_height(&one, 40), 3);
        let three = with_criticals(3);
        assert_eq!(critical_banner_height(&three, 24), 3);
        assert_eq!(critical_banner_height(&three, 40), 4);
    }

    #[test]
    fn warning_plate_with_count_items_and_hint() {
        let app = with_criticals(3);
        let fx = Fixture::new(false);
        let buf = banner(&app, 120, 40, false);
        let rows: Vec<String> = (0..4).map(|y| row(&buf, y)).collect();
        assert!(rows[0].starts_with("╱╱╱╱"));
        assert!(
            rows[1].starts_with(" WARNING  CRÍTICO (3) · Servicio caído 0 - jellyfin"),
            "{}",
            rows[1]
        );
        assert_eq!(buf[(1, 1)].bg, fx.theme.alert);
        assert_eq!(buf[(1, 1)].fg, fx.theme.on_alert);
        assert!(rows[2].contains("● Servicio caído 1"), "{}", rows[2]);
        assert!(!rows.concat().contains("caído 2"), "solo las que entran");
        assert!(
            rows[3].contains("PESTAÑA ASISTENTE: ENTER CONFIRMA"),
            "{}",
            rows[3]
        );

        // 80x24: una sola, en tres filas
        let buf = banner(&app, 80, 24, false);
        assert!(row(&buf, 1).contains("CRÍTICO (3)"));
        assert!(row(&buf, 2).starts_with("╱╱"));
    }

    #[test]
    fn hint_on_the_assistant_tab() {
        let mut app = with_criticals(1);
        app.view_mode = ViewMode::Dashboard;
        app.active_tab = app
            .tabs()
            .iter()
            .position(|t| *t == Tab::Assistant)
            .unwrap();
        let buf = banner(&app, 80, 24, false);
        assert!(
            row(&buf, 2).contains("ENTER: CONFIRMAR"),
            "{}",
            row(&buf, 2)
        );
    }

    #[test]
    fn single_row_indicator_and_ascii() {
        let app = with_criticals(2);
        let fx = Fixture::new(true);
        let buf = render(80, 1, |f| {
            render_critical_banner(f, f.area(), &app, &fx.ctx())
        });
        assert!(
            row(&buf, 0).starts_with(" WARNING  CRÍTICO (2)"),
            "{}",
            row(&buf, 0)
        );
        let buf = banner(&app, 120, 40, true);
        assert!(row(&buf, 0).starts_with("////"));
        assert!(row(&buf, 2).contains("! Servicio caído 1"));
    }

    #[test]
    fn small_areas_do_not_panic() {
        let app = with_criticals(3);
        for (w, h) in SIZES.iter().chain(TINY.iter()) {
            banner(&app, *w, *h, false);
            banner(&app, *w, *h, true);
            render(*w, *h, |f| {
                render_critical_banner(f, f.area(), &app, &Fixture::new(false).ctx())
            });
        }
    }
}
