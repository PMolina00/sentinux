use super::system_card::{legacy_ctx, wants_ruler};
use crate::i18n::I18n;
use crate::models::{CalendarData, CalendarEventItem};
use crate::ui::theme::Theme;
use crate::ui::widgets::{HudFrame, Icons, Tone};
use crate::ui::Ctx;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{BorderType, Paragraph};
use ratatui::Frame;

/// Eventos que se muestran como mínimo (si hay alto, se muestran más)
const MIN_EVENTS: usize = 4;

pub fn render_calendar_card(
    f: &mut Frame,
    area: Rect,
    calendar: &CalendarData,
    theme: &Theme,
    icons: &Icons,
    i18n: &I18n,
    border_type: BorderType,
) {
    let ctx = legacy_ctx(theme, icons, i18n, border_type);
    render_calendar_card_ctx(f, area, calendar, &ctx);
}

/// Tono de la prioridad: alta en alerta, media en precaución.
fn priority_tone(priority: &str) -> Option<Tone> {
    match priority.to_lowercase().as_str() {
        "alta" | "high" | "urgente" => Some(Tone::Alert),
        "media" | "medium" => Some(Tone::Caution),
        _ => None,
    }
}

/// Una fila de evento. `today` es `AAAA-MM-DD`.
fn event_line(event: &CalendarEventItem, today: &str, ctx: &Ctx) -> Line<'static> {
    let t = ctx.theme;
    let dim = Style::default().fg(t.ink_dim);
    let (date, time) = match event.date.split_once(' ') {
        Some((d, h)) => (d, h),
        None => (event.date.as_str(), ""),
    };
    let is_today = date == today;
    let mut spans = Vec::new();
    if is_today {
        spans.push(Span::styled(
            ctx.i18n.label_today().to_uppercase(),
            t.signal_style(),
        ));
    } else {
        spans.push(Span::styled(date.to_string(), dim));
    }
    if !time.is_empty() {
        spans.push(Span::styled(format!(" {time}"), dim));
    }
    spans.push(Span::raw("  "));
    spans.push(Span::styled(
        event.title.clone(),
        Style::default()
            .fg(if is_today { t.signal } else { t.ink })
            .add_modifier(Modifier::BOLD),
    ));
    let tone = priority_tone(&event.priority);
    if !event.tag.is_empty() {
        spans.push(Span::styled(
            format!(" ({})", event.tag),
            Style::default().fg(tone.map(|x| x.color(ctx)).unwrap_or(t.ink_muted)),
        ));
    }
    // La prioridad lleva palabra, no solo color
    if let Some(tone) = tone {
        spans.push(Span::styled(
            format!(" {}", event.priority.to_uppercase()),
            Style::default()
                .fg(tone.color(ctx))
                .add_modifier(Modifier::BOLD),
        ));
    }
    Line::from(spans)
}

/// Próximos eventos de `events.yaml` en un `HudFrame` `CAL`; los de hoy en `signal`.
pub fn render_calendar_card_ctx(f: &mut Frame, area: Rect, calendar: &CalendarData, ctx: &Ctx) {
    let t = ctx.theme;
    let i18n = ctx.i18n;
    let inner = HudFrame::new(i18n.hud_label_calendar())
        .jp("予定")
        .code("CAL")
        .ruler(wants_ruler(area))
        .render_frame(f, area, ctx);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    if calendar.upcoming_events.is_empty() {
        f.render_widget(
            Paragraph::new(i18n.label_no_events()).style(Style::default().fg(t.ink_muted)),
            inner,
        );
        return;
    }

    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let count = (inner.height as usize).max(MIN_EVENTS);
    let lines: Vec<Line> = calendar
        .upcoming_events
        .iter()
        .take(count)
        .map(|e| event_line(e, &today, ctx))
        .collect();
    f.render_widget(Paragraph::new(lines), inner);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::components::system_card::tests::{render_buf, row_text, screen, Fx, TINY};

    fn ev(title: &str, date: String, priority: &str) -> CalendarEventItem {
        CalendarEventItem {
            title: title.into(),
            date,
            tag: "trabajo".into(),
            priority: priority.into(),
        }
    }

    fn data() -> CalendarData {
        let today = chrono::Local::now().format("%Y-%m-%d").to_string();
        CalendarData {
            upcoming_events: vec![
                ev("Dentista", format!("{today} 10:30"), "alta"),
                ev(
                    "数据库服务进程名称很长 🦀",
                    "2099-01-02 09:00".into(),
                    "media",
                ),
                ev("Backup", "2099-01-03".into(), "normal"),
            ],
            ..Default::default()
        }
    }

    #[test]
    fn today_in_signal_and_priority_words() {
        let fx = Fx::new();
        let ctx = fx.ctx(false);
        let cal = data();
        let buf = render_buf(60, 6, |f| render_calendar_card_ctx(f, f.area(), &cal, &ctx));
        let s = screen(&buf);
        assert!(s.contains("AGENDA") && s.contains("CAL") && s.contains("予定"));
        assert!(s.contains("HOY 10:30  Dentista (trabajo) ALTA"));
        assert!(s.contains("2099-01-02 09:00") && s.contains("Backup"));
        let y = (0..6)
            .find(|&y| row_text(&buf, y).contains("Dentista"))
            .unwrap();
        let x = (0..60).find(|&x| buf[(x, y)].symbol() == "D").unwrap();
        assert_eq!(buf[(x, y)].fg, fx.theme.signal);
        for y in 2..5 {
            assert_eq!(buf[(59, y)].symbol(), "│");
        }
    }

    #[test]
    fn empty_ascii_and_tiny() {
        let fx = Fx::new();
        let ctx = fx.ctx(true);
        let empty = CalendarData::default();
        let buf = render_buf(50, 4, |f| {
            render_calendar_card_ctx(f, f.area(), &empty, &ctx)
        });
        assert!(screen(&buf).contains("Sin tareas"));
        let cal = data();
        for (w, h) in TINY {
            render_buf(w.max(1), h.max(1), |f| {
                render_calendar_card_ctx(f, Rect::new(0, 0, w, h), &cal, &ctx);
                render_calendar_card_ctx(f, Rect::new(0, 0, w, h), &empty, &ctx);
            });
        }
    }
}
