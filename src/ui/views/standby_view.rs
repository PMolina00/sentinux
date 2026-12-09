//! Kiosk screensaver (24/7): block clock in `signal`, session label, weather
//! and calendar readouts, and rotating pages (nodes, assistant, next event).
//!
//! The only moving part is the big clock's `:` (1 Hz via `ctx.frame`).
//! All colours come from the theme, which is already dimmed in standby.

use crate::app::{App, StandbyPage};
use crate::i18n::I18n;
use crate::models::AlertSeverity;
use crate::ui::theme::Theme;
use crate::ui::views::render_assistant_panel;
use crate::ui::widgets::hud::{
    cell_width, pad_num, truncate_cells, FrameVariant, HazardBanner, HazardTone, HudFrame,
    LampState, Readout, SegmentMeter, StatusLamp, Tone,
};
use crate::ui::widgets::{BigClock, Icons};
use crate::ui::{wrap_text, Ctx};
use chrono::{DateTime, Datelike, Local};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::BorderType;
use ratatui::Frame;

/// Default width of the central block when `standby_max_width` is 0.
const DEFAULT_MAX_WIDTH: u16 = 88;

pub fn render_standby(
    f: &mut Frame,
    area: Rect,
    app: &App,
    theme: &Theme,
    icons: &Icons,
    i18n: &I18n,
    border_type: BorderType,
) {
    let ctx = Ctx::from_app(theme, icons, i18n, border_type, app);
    render_standby_at(f, area, app, &ctx, Local::now());
}

/// Like `render_standby` with explicit context and time (tests).
pub(crate) fn render_standby_at(
    f: &mut Frame,
    area: Rect,
    app: &App,
    ctx: &Ctx,
    now: DateTime<Local>,
) {
    let area = area.intersection(f.area());
    // Burn-in protection: the content shifts a few cells now and then
    let (ox, oy) = (app.burnin_offset_x, app.burnin_offset_y);
    let safe = Rect {
        x: area.x.saturating_add(ox),
        y: area.y.saturating_add(oy),
        width: area.width.saturating_sub(ox.saturating_mul(2)),
        height: area.height.saturating_sub(oy.saturating_mul(2)),
    }
    .intersection(area);
    if safe.width == 0 || safe.height == 0 {
        return;
    }

    let (content, footer) = if safe.height >= 2 {
        (
            Rect {
                height: safe.height - 1,
                ..safe
            },
            Some(Rect {
                y: safe.bottom() - 1,
                height: 1,
                ..safe
            }),
        )
    } else {
        (safe, None)
    };

    let page = app.standby_page();
    match page {
        StandbyPage::Clock => render_clock_page(f.buffer_mut(), content, app, ctx, now),
        _ => render_rotating_page(f, content, app, page, ctx, now),
    }
    if let Some(footer) = footer {
        render_footer(f.buffer_mut(), footer, app, page, ctx);
    }
}

/// Pages in screensaver rotation order (same rules as `App::standby_page`).
fn standby_pages(app: &App) -> Vec<StandbyPage> {
    let mut pages = vec![StandbyPage::Clock];
    if !app.remote_nodes.is_empty() {
        pages.push(StandbyPage::Nodes);
    }
    if app.config.assistant.enabled && app.assistant.feed.is_some() {
        pages.push(StandbyPage::Assistant);
        if app.next_event_soon().is_some() {
            pages.push(StandbyPage::NextEvent);
        }
    }
    pages
}

// ---------------------------------------------------------------- helpers

fn sep(ctx: &Ctx) -> &'static str {
    if ctx.ascii {
        " - "
    } else {
        " · "
    }
}

/// Draws `line` centred on row `y` of `area` (clipped if it does not fit).
fn center_line(buf: &mut Buffer, area: Rect, y: u16, line: &Line) {
    if area.width == 0 || y < area.y || y >= area.bottom() {
        return;
    }
    let w = (line.width() as u16).min(area.width);
    let x = area.x + (area.width - w) / 2;
    buf.set_line(x, y, line, area.width - (x - area.x));
}

/// Joins span groups with `gap` while they fit in `width` cells.
fn fit_groups(groups: Vec<Vec<Span<'static>>>, gap: &str, width: usize) -> Line<'static> {
    let mut out: Vec<Span<'static>> = Vec::new();
    let mut used = 0;
    for group in groups {
        let w: usize = group.iter().map(|s| cell_width(&s.content)).sum();
        let extra = if out.is_empty() { 0 } else { cell_width(gap) };
        if used + extra + w > width {
            break;
        }
        if extra > 0 {
            out.push(Span::raw(gap.to_string()));
        }
        out.extend(group);
        used += extra + w;
    }
    Line::from(out)
}

/// `SESIÓN 304 · SÁBADO 31 OCT` (number = day of the year, 3 digits).
fn session_spans(ctx: &Ctx, now: &DateTime<Local>) -> Vec<Span<'static>> {
    let t = ctx.theme;
    let strong = Style::default().fg(t.ink).add_modifier(Modifier::BOLD);
    let dim = Style::default().fg(t.ink_dim);
    vec![
        Span::styled(format!("{} ", ctx.i18n.label_session()), dim),
        Span::styled(pad_num(now.ordinal() as u64, 3), strong),
        Span::styled(sep(ctx), dim),
        Span::styled(ctx.i18n.session_date(now), strong),
    ]
}

/// Width of the central block: `standby_max_width` (0 = 88), capped to the area.
fn central_rect(app: &App, area: Rect) -> Rect {
    let configured = if app.config.ui.standby_max_width > 0 {
        app.config.ui.standby_max_width
    } else {
        DEFAULT_MAX_WIDTH
    };
    let max_w = if area.width > 2 {
        configured.min(area.width - 2)
    } else {
        area.width
    };
    Rect {
        x: area.x + (area.width - max_w) / 2,
        width: max_w,
        ..area
    }
}

// ---------------------------------------------------------------- clock page

/// What goes on the clock page; trimmed step by step until it fits the height.
#[derive(Clone, Copy, Debug)]
struct ClockPlan {
    header: bool,
    large: bool,
    meta: bool,
    gaps: bool,
    alert_rows: u16,
    weather: bool,
    cal_rows: u16,
}

impl ClockPlan {
    fn blocks(&self) -> Vec<u16> {
        let mut b = Vec::new();
        if self.header {
            b.push(1);
        }
        // clock + session label (+ meta)
        b.push(if self.large { 3 } else { 1 } + 1 + u16::from(self.meta));
        if self.alert_rows > 0 {
            b.push(self.alert_rows);
        }
        if self.weather {
            b.push(3);
        }
        if self.cal_rows > 0 {
            b.push(1 + self.cal_rows.max(2));
        }
        b
    }

    fn height(&self) -> u16 {
        let b = self.blocks();
        let gaps = if self.gaps {
            b.len().saturating_sub(1) as u16
        } else {
            0
        };
        b.iter().sum::<u16>() + gaps
    }

    /// One trimming step; `false` when nothing is left to remove.
    fn shrink(&mut self) -> bool {
        if self.gaps {
            self.gaps = false;
        } else if self.cal_rows > 1 {
            self.cal_rows -= 1;
        } else if self.large {
            self.large = false;
        } else if self.cal_rows > 0 {
            self.cal_rows = 0;
        } else if self.header {
            self.header = false;
        } else if self.weather {
            self.weather = false;
        } else if self.meta {
            self.meta = false;
        } else if self.alert_rows > 1 {
            self.alert_rows = 1;
        } else {
            return false;
        }
        true
    }
}

fn render_clock_page(buf: &mut Buffer, area: Rect, app: &App, ctx: &Ctx, now: DateTime<Local>) {
    let target = central_rect(app, area);
    if target.width == 0 || target.height == 0 {
        return;
    }
    let alerts = &app.alert_manager.active_alerts;
    let has_crit = alerts.iter().any(|a| a.severity == AlertSeverity::Critical);
    let show_weather = app.config.ui.standby_show_weather && app.config.weather.enabled;
    let show_cal = app.config.ui.standby_show_calendar && app.config.calendar.enabled;

    let mut plan = ClockPlan {
        header: true,
        large: app.config.ui.clock_size.eq_ignore_ascii_case("large"),
        meta: true,
        gaps: true,
        alert_rows: if has_crit {
            3
        } else {
            u16::from(!alerts.is_empty())
        },
        weather: show_weather,
        cal_rows: if show_cal {
            (app.calendar.upcoming_events.len() as u16).clamp(1, 3)
        } else {
            0
        },
    };
    // The big clock needs room for all 8 digits
    if BigClock::width("00:00:00") > target.width {
        plan.large = false;
    }
    while plan.height() > target.height && plan.shrink() {}

    let total = plan.height().min(target.height);
    let mut y = target.y + (target.height - total) / 2;
    let bottom = target.bottom();
    let gap = u16::from(plan.gaps);
    let t = ctx.theme;

    // Header: <standby title> ──────── STBY
    if plan.header && y < bottom {
        render_header_rule(
            buf,
            Rect {
                y,
                height: 1,
                ..target
            },
            ctx,
        );
        y += 1 + gap;
    }

    // Clock: block digits in signal BOLD, the `:` blinks at 1 Hz
    let clock_style = Style::default().fg(t.signal).add_modifier(Modifier::BOLD);
    let colon_on = ctx.frame % 4 < 2;
    let time = now.format("%H:%M:%S").to_string();
    if plan.large {
        for line in BigClock::lines(&time, clock_style, colon_on, ctx.ascii) {
            center_line(buf, target, y, &line);
            y += 1;
        }
    } else {
        let shown: String = if colon_on {
            time.clone()
        } else {
            time.replace(':', " ")
        };
        center_line(
            buf,
            target,
            y,
            &Line::from(Span::styled(shown, clock_style)),
        );
        y += 1;
    }
    center_line(buf, target, y, &Line::from(session_spans(ctx, &now)));
    y += 1;
    if plan.meta {
        center_line(buf, target, y, &meta_line(app, ctx, target.width as usize));
        y += 1;
    }
    y += gap;

    // Alerts: critical = compact hazard banner; otherwise a lamp
    if plan.alert_rows > 0 && y < bottom {
        let h = plan.alert_rows.min(bottom - y);
        render_alerts(
            buf,
            Rect {
                y,
                height: h,
                ..target
            },
            app,
            ctx,
        );
        y += h + gap;
    }

    if plan.weather && y + 3 <= bottom {
        render_weather(
            buf,
            Rect {
                y,
                height: 3,
                ..target
            },
            app,
            ctx,
        );
        y += 3 + gap;
    }

    if plan.cal_rows > 0 && y < bottom {
        let h = (1 + plan.cal_rows.max(2)).min(bottom - y);
        render_calendar(
            buf,
            Rect {
                y,
                height: h,
                ..target
            },
            app,
            ctx,
            plan.cal_rows,
        );
    }
}

/// `LABEL ─────── CODE` on one row (light header, no box).
fn render_header_rule(buf: &mut Buffer, row: Rect, ctx: &Ctx) {
    let t = ctx.theme;
    let w = row.width as usize;
    let label = truncate_cells(ctx.i18n.standby_title(), w);
    let code = " STBY";
    let lw = cell_width(&label);
    buf.set_stringn(
        row.x,
        row.y,
        &label,
        w,
        Style::default()
            .fg(t.ink_muted)
            .add_modifier(Modifier::BOLD),
    );
    let code_w = cell_width(code);
    if lw + 2 + code_w <= w {
        let rule = if ctx.ascii { "-" } else { "─" };
        let n = w - lw - 1 - code_w;
        buf.set_stringn(
            row.x + lw as u16 + 1,
            row.y,
            rule.repeat(n),
            n,
            Style::default().fg(t.line),
        );
        buf.set_stringn(
            row.x + (w - code_w) as u16,
            row.y,
            code,
            code_w,
            Style::default().fg(t.ink_dim),
        );
    }
}

/// `nodo1-server · UPTIME 1d 1h · BRIGHTNESS 080 %`
fn meta_line(app: &App, ctx: &Ctx, width: usize) -> Line<'static> {
    let t = ctx.theme;
    let dim = Style::default().fg(t.ink_dim);
    let ink = Style::default().fg(t.ink_muted);
    let bright = if app.brightness.is_available {
        "%".to_string()
    } else {
        "% (soft)".to_string()
    };
    let groups = vec![
        vec![Span::styled(app.system.hostname.clone(), ink)],
        vec![
            Span::styled("UPTIME ", dim),
            Span::styled(app.system.format_uptime(), ink),
        ],
        vec![
            Span::styled(
                format!("{} ", ctx.i18n.label_brightness().to_uppercase()),
                dim,
            ),
            Span::styled(pad_num(app.brightness.current_percent as u64, 3), ink),
            Span::styled(format!(" {bright}"), dim),
        ],
    ];
    fit_groups(groups, sep(ctx), width)
}

fn render_alerts(buf: &mut Buffer, area: Rect, app: &App, ctx: &Ctx) {
    let alerts = &app.alert_manager.active_alerts;
    let crits: Vec<_> = alerts
        .iter()
        .filter(|a| a.severity == AlertSeverity::Critical)
        .collect();
    if let Some(first) = crits.first() {
        let mut title = format!("{}: {}", first.title, first.message);
        if crits.len() > 1 {
            title.push_str(&format!(" (+{})", crits.len() - 1));
        }
        HazardBanner::new(HazardTone::Alert, title).render(buf, area, ctx);
        return;
    }
    let Some(first) = alerts.first() else {
        return;
    };
    let state = match first.severity {
        AlertSeverity::Warning => LampState::Caution,
        _ => LampState::Active,
    };
    let mut label = format!("{}: {}", first.title, first.message);
    if alerts.len() > 1 {
        label.push_str(&format!(" (+{})", alerts.len() - 1));
    }
    let lamp = StatusLamp::new(state).label(label);
    let mut spans = lamp.spans(ctx);
    let used: usize = spans[..spans.len() - 1]
        .iter()
        .map(|s| cell_width(&s.content))
        .sum();
    if let Some(last) = spans.last_mut() {
        last.content =
            truncate_cells(&last.content, (area.width as usize).saturating_sub(used)).into();
    }
    center_line(buf, area, area.y, &Line::from(spans));
}

fn render_weather(buf: &mut Buffer, area: Rect, app: &App, ctx: &Ctx) {
    let i18n = ctx.i18n;
    let w = &app.weather;
    let mut label = if w.city_name.is_empty() {
        i18n.hud_label_weather().to_string()
    } else {
        format!("{}{}{}", i18n.hud_label_weather(), sep(ctx), w.city_name)
    };
    // Data attribution (Open-Meteo, CC BY 4.0) when there is data
    if !w.daily_forecast.is_empty() || !w.last_updated_str.is_empty() {
        label = format!("{label}{}Open-Meteo", sep(ctx));
    }
    let inner = HudFrame::new(&label)
        .jp("天気")
        .code("WX")
        .variant(FrameVariant::Bare)
        .render(buf, area, ctx);
    if inner.height == 0 {
        return;
    }
    let t = ctx.theme;
    let tone = if w.is_stale { Tone::Ink } else { Tone::Signal };
    let width = inner.width as usize;
    let readouts = vec![
        Readout::new(i18n.label_temp(), format!("{:.1}", w.current_temp))
            .unit("°C")
            .tone(tone)
            .spans(ctx),
        Readout::new(i18n.label_humidity(), pad_num(w.humidity_percent as u64, 3))
            .unit("%")
            .spans(ctx),
        Readout::new(
            i18n.label_wind(),
            pad_num(w.wind_speed_kmh.max(0.0).round() as u64, 3),
        )
        .unit("km/h")
        .spans(ctx),
        vec![Span::styled(
            i18n.weather_condition(w.weather_code).to_uppercase(),
            Style::default().fg(t.data).add_modifier(Modifier::BOLD),
        )],
    ];
    buf.set_line(
        inner.x + 1,
        inner.y,
        &fit_groups(readouts, "   ", width.saturating_sub(1)),
        inner.width.saturating_sub(1),
    );

    if inner.height >= 2 {
        let days: Vec<Vec<Span<'static>>> = w
            .daily_forecast
            .iter()
            .take(5)
            .map(|d| {
                vec![
                    Span::styled(
                        format!("{} ", i18n.format_day_short(&d.day_name).to_uppercase()),
                        Style::default().fg(t.ink_dim),
                    ),
                    Span::styled(
                        format!("{:.0}°/{:.0}°", d.temp_min, d.temp_max),
                        Style::default().fg(t.ink_muted),
                    ),
                ]
            })
            .collect();
        buf.set_line(
            inner.x + 1,
            inner.y + 1,
            &fit_groups(days, "   ", width.saturating_sub(1)),
            inner.width.saturating_sub(1),
        );
    }
}

fn render_calendar(buf: &mut Buffer, area: Rect, app: &App, ctx: &Ctx, rows: u16) {
    let inner = HudFrame::new(ctx.i18n.hud_label_calendar())
        .jp("予定")
        .code("CAL")
        .variant(FrameVariant::Bare)
        .render(buf, area, ctx);
    if inner.height == 0 {
        return;
    }
    let t = ctx.theme;
    let events = &app.calendar.upcoming_events;
    if events.is_empty() {
        buf.set_stringn(
            inner.x + 1,
            inner.y,
            ctx.i18n.label_no_events(),
            inner.width.saturating_sub(1) as usize,
            Style::default().fg(t.ink_dim),
        );
        return;
    }
    let shown = (rows.min(inner.height)) as usize;
    let date_w = events
        .iter()
        .take(shown)
        .map(|e| cell_width(&e.date))
        .max()
        .unwrap_or(0);
    for (i, ev) in events.iter().take(shown).enumerate() {
        let date = format!("{:<date_w$}", ev.date);
        let mut r = Readout::new(&date, ev.title.clone()).tone(Tone::Ink);
        if !ev.tag.is_empty() {
            r = r.unit(&ev.tag);
        }
        let mut spans = r.spans(ctx);
        // The date is a reference: it goes in `data`
        if let Some(first) = spans.first_mut() {
            first.style = Style::default().fg(t.data).add_modifier(Modifier::BOLD);
        }
        let w = inner.width.saturating_sub(1);
        buf.set_line(inner.x + 1, inner.y + i as u16, &Line::from(spans), w);
    }
}

// ---------------------------------------------------------------- footer

/// `● ○ ○   Press ANY key…` (the indicator only when pages rotate).
fn render_footer(buf: &mut Buffer, row: Rect, app: &App, page: StandbyPage, ctx: &Ctx) {
    let t = ctx.theme;
    let pages = standby_pages(app);
    let mut spans: Vec<Span<'static>> = Vec::new();
    if pages.len() > 1 && app.config.ui.standby_rotate_seconds > 0 {
        let (on, off) = if ctx.ascii {
            ("*", ".")
        } else {
            ("●", "○")
        };
        for (i, p) in pages.iter().enumerate() {
            if i > 0 {
                spans.push(Span::raw(" "));
            }
            if *p == page {
                spans.push(Span::styled(on, Style::default().fg(t.signal)));
            } else {
                spans.push(Span::styled(off, Style::default().fg(t.ink_dim)));
            }
        }
        spans.push(Span::raw("   "));
    }
    let used: usize = spans.iter().map(|s| cell_width(&s.content)).sum();
    let hint = truncate_cells(
        ctx.i18n.standby_wakeup_footer(),
        (row.width as usize).saturating_sub(used),
    );
    spans.push(Span::styled(hint, Style::default().fg(t.ink_dim)));
    center_line(buf, row, row.y, &Line::from(spans));
}

// ---------------------------------------------------------------- rotating pages

/// Nodes, assistant or next-event page: time and session on top, the panel
/// below.
fn render_rotating_page(
    f: &mut Frame,
    area: Rect,
    app: &App,
    page: StandbyPage,
    ctx: &Ctx,
    now: DateTime<Local>,
) {
    let body = if area.height >= 3 {
        let t = ctx.theme;
        let mut spans = vec![
            Span::styled(
                now.format("%H:%M").to_string(),
                Style::default().fg(t.signal).add_modifier(Modifier::BOLD),
            ),
            Span::raw("   "),
        ];
        spans.extend(session_spans(ctx, &now));
        center_line(f.buffer_mut(), area, area.y, &Line::from(spans));
        Rect {
            y: area.y + 1,
            height: area.height - 1,
            ..area
        }
    } else {
        area
    };

    match page {
        StandbyPage::Nodes => render_nodes(f.buffer_mut(), body, app, ctx, now),
        StandbyPage::Assistant => render_assistant_panel(f, body, app, ctx, false),
        StandbyPage::NextEvent => render_next_event(f.buffer_mut(), body, app, ctx, now),
        StandbyPage::Clock => {}
    }
}

/// One node on the nodes page.
struct NodeRow {
    state: LampState,
    name: String,
    cpu: Option<f64>,
    detail: Vec<Span<'static>>,
}

fn node_rows(app: &App, ctx: &Ctx, now: DateTime<Local>) -> Vec<NodeRow> {
    let t = ctx.theme;
    let dim = Style::default().fg(t.ink_dim);
    let mut rows = vec![NodeRow {
        state: LampState::Active,
        name: app.system.hostname.clone(),
        cpu: Some(app.system.cpu_global_usage as f64),
        detail: vec![Span::styled(
            ctx.i18n.label_local(),
            Style::default().fg(t.signal),
        )],
    }];
    for node in &app.remote_nodes {
        let sys = node.system.as_ref().filter(|_| node.is_online);
        let state = match (node.is_online, sys.is_some()) {
            (true, true) => LampState::Nominal,
            (true, false) => LampState::Caution,
            (false, _) => LampState::Alert,
        };
        let detail = if node.is_online {
            match node.latency_ms {
                Some(ms) => Readout::new("", pad_num(ms.max(0.0).round() as u64, 4))
                    .unit("ms")
                    .tone(Tone::Data)
                    .spans(ctx),
                None => Vec::new(),
            }
        } else {
            match node.last_seen {
                Some(seen) => vec![Span::styled(
                    ctx.i18n.last_seen_ago((now - seen).num_seconds()),
                    dim,
                )],
                None => vec![Span::styled(ctx.i18n.status_offline(), dim)],
            }
        };
        rows.push(NodeRow {
            state,
            name: node.name.clone(),
            cpu: sys.map(|s| s.cpu_global_usage as f64),
            detail,
        });
    }
    rows
}

fn render_nodes(buf: &mut Buffer, area: Rect, app: &App, ctx: &Ctx, now: DateTime<Local>) {
    let rows = node_rows(app, ctx, now);
    let target = central_rect(app, area);
    if target.width < 3 || target.height < 3 {
        return;
    }
    let n = rows.len() as u16;
    let spaced = target.height >= n * 2 + 3;
    let h = if spaced { n * 2 + 3 } else { n + 2 }.min(target.height);
    let frame_area = Rect {
        y: target.y + (target.height - h) / 2,
        height: h,
        ..target
    };
    let inner = HudFrame::new(ctx.i18n.title_nodes_grid())
        .jp("端末")
        .code("NOD")
        .render(buf, frame_area, ctx);
    if inner.width < 2 || inner.height == 0 {
        return;
    }
    let t = ctx.theme;
    let lang = ctx.i18n.lang;
    let word_w = rows
        .iter()
        .map(|r| cell_width(r.state.word(lang)))
        .max()
        .unwrap_or(0);
    let name_w = rows
        .iter()
        .map(|r| cell_width(&r.name))
        .max()
        .unwrap_or(0)
        .min(24);
    let width = inner.width.saturating_sub(2) as usize;
    let meter_w = 10 + 5 + 9; // segments + " 042%" + " ✕ LÍMITE" (widest level word)

    for (i, r) in rows.iter().enumerate() {
        let y = inner.y + if spaced { 1 + 2 * i as u16 } else { i as u16 };
        if y >= inner.bottom() {
            break;
        }
        let lamp = StatusLamp::new(r.state);
        let mut spans = lamp.spans(ctx);
        let lamp_w = 2 + word_w;
        let pad = word_w.saturating_sub(cell_width(r.state.word(lang)));
        spans.push(Span::raw(" ".repeat(pad + 2)));
        let mut used = lamp_w + 2;

        let room_name = width.saturating_sub(used);
        let name = truncate_cells(&r.name, name_w.min(room_name));
        let nw = cell_width(&name);
        spans.push(Span::styled(
            name,
            Style::default().fg(t.ink).add_modifier(Modifier::BOLD),
        ));
        spans.push(Span::raw(" ".repeat(name_w.saturating_sub(nw) + 2)));
        used += name_w + 2;

        let x0 = inner.x + 1;
        if used + meter_w <= width {
            buf.set_line(x0, y, &Line::from(spans), inner.width - 1);
            let mx = x0 + used as u16;
            match r.cpu {
                Some(cpu) => {
                    let v = cpu / 100.0;
                    let meter = SegmentMeter::new(v).segments(10).readout(format!(
                        "{}%",
                        pad_num(cpu.clamp(0.0, 100.0).round() as u64, 3)
                    ));
                    buf.set_line(mx, y, &meter.line(meter_w as u16, ctx), meter_w as u16);
                }
                None => {
                    let off = if ctx.ascii { "-" } else { "▱" };
                    buf.set_stringn(
                        mx,
                        y,
                        format!("{} ---", off.repeat(10)),
                        meter_w,
                        Style::default().fg(t.tick),
                    );
                }
            }
            let dx = used + meter_w + 1;
            let dw: usize = r.detail.iter().map(|s| cell_width(&s.content)).sum();
            if dx + dw <= width {
                buf.set_line(x0 + dx as u16, y, &Line::from(r.detail.clone()), dw as u16);
            }
        } else {
            buf.set_line(x0, y, &Line::from(spans), inner.width - 1);
        }
    }
}

/// Next event: title, day and time, and a big countdown ("01:20" =
/// hours:minutes) with "in 1 h 20 min" below. No blinking.
fn render_next_event(buf: &mut Buffer, area: Rect, app: &App, ctx: &Ctx, now: DateTime<Local>) {
    let target = central_rect(app, area);
    let inner = HudFrame::new(ctx.i18n.title_next_event())
        .jp("予定")
        .code("CAL")
        .render(buf, target, ctx);
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    let Some((when, title)) = app.next_event_soon() else {
        return;
    };
    let t = ctx.theme;
    let i18n = ctx.i18n;
    let secs = (when - now).num_seconds().max(0);
    let day = if when.date_naive() == now.date_naive() {
        i18n.label_today()
    } else {
        i18n.label_tomorrow()
    };

    let mut lines: Vec<Line> = Vec::new();
    for row in wrap_text(&title, inner.width.saturating_sub(6) as usize)
        .into_iter()
        .take(2)
    {
        lines.push(Line::from(Span::styled(
            row,
            Style::default().fg(t.ink).add_modifier(Modifier::BOLD),
        )));
    }
    lines.push(Line::from(Span::styled(
        format!("{day} {}", when.format("%H:%M")),
        Style::default().fg(t.data),
    )));
    lines.push(Line::from(""));
    let countdown_style = Style::default().fg(t.signal).add_modifier(Modifier::BOLD);
    let count = format!("{:02}:{:02}", secs / 3600, (secs % 3600) / 60);
    // With little height or width, the countdown is text only
    if inner.height >= lines.len() as u16 + 5 && BigClock::width(&count) <= inner.width {
        lines.extend(BigClock::lines(&count, countdown_style, true, ctx.ascii));
        lines.push(Line::from(""));
    }
    lines.push(Line::from(Span::styled(
        i18n.in_duration(secs),
        countdown_style,
    )));

    // Vertically centred; if not everything fits, the countdown wins
    let n = lines.len() as u16;
    if n > inner.height {
        let skip = (n - inner.height) as usize;
        let keep_tail = lines.split_off(lines.len() - 1);
        lines.truncate(lines.len().saturating_sub(skip));
        lines.extend(keep_tail);
    }
    let top = inner.y + inner.height.saturating_sub(lines.len() as u16) / 2;
    for (i, line) in lines.iter().enumerate() {
        center_line(buf, inner, top + i as u16, line);
    }
}

// ---------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::ViewMode;
    use crate::models::{Alert, AlertSeverity, CalendarEventItem, DailyForecast};
    use crate::ui::components::header::test_support::{self as ts, row, text};
    use crate::ui::theme::{ColorMode, Theme};
    use chrono::TimeZone;
    use std::time::{Duration, Instant};

    const SIZES: [(u16, u16); 3] = [(80, 24), (120, 40), (227, 54)];

    fn when() -> DateTime<Local> {
        Local.with_ymd_and_hms(2026, 10, 31, 21, 30, 15).unwrap()
    }

    fn standby_app() -> App {
        let mut app = ts::app();
        app.view_mode = ViewMode::Standby;
        app.config.ui.standby_rotate_seconds = 10;
        app.config.ui.clock_size = "large".into();
        app.config.weather.enabled = true;
        app.config.calendar.enabled = true;
        app.config.ui.standby_show_weather = true;
        app.config.ui.standby_show_calendar = true;
        app.system.cpu_global_usage = 42.0;
        app.assistant.feed = Some(crate::models::AssistantFeed::default());
        app.remote_nodes[0].latency_ms = Some(14.2);
        app.remote_nodes[0].system = Some(crate::models::SystemMetrics {
            cpu_global_usage: 93.0,
            ..Default::default()
        });
        app.weather.city_name = "Madrid".into();
        app.weather.current_temp = 21.4;
        app.weather.humidity_percent = 54;
        app.weather.wind_speed_kmh = 12.3;
        app.weather.daily_forecast = vec![DailyForecast {
            day_name: "Sat".into(),
            date_str: String::new(),
            temp_min: 12.0,
            temp_max: 21.0,
            weather_code: 0,
            condition_text: String::new(),
            icon: String::new(),
        }];
        app.calendar.upcoming_events = vec![CalendarEventItem {
            title: "Monthly backup".into(),
            date: "2026-11-02".into(),
            tag: "ops".into(),
            priority: "normal".into(),
        }];
        app
    }

    fn at_page(app: &mut App, page: StandbyPage) {
        let idx = standby_pages(app).iter().position(|p| *p == page).unwrap();
        app.standby_since = Instant::now()
            .checked_sub(Duration::from_secs(10 * idx as u64 + 1))
            .unwrap();
        assert_eq!(app.standby_page(), page);
    }

    struct Fx {
        theme: Theme,
        icons: Icons,
        i18n: I18n,
        ascii: bool,
        frame: u64,
    }

    impl Fx {
        fn new(dimmed: bool, ascii: bool) -> Self {
            Self {
                theme: Theme::get("sec9", dimmed),
                icons: Icons::from_style(if ascii { "ascii" } else { "unicode" }),
                i18n: I18n::new("es"),
                ascii,
                frame: 0,
            }
        }
        fn ctx(&self) -> Ctx<'_> {
            Ctx {
                theme: &self.theme,
                icons: &self.icons,
                i18n: &self.i18n,
                border: BorderType::Plain,
                jp: false,
                frame: self.frame,
                ascii: self.ascii,
                paint_bg: true,
                color_mode: ColorMode::TrueColor,
                vga: false,
            }
        }
    }

    fn draw(app: &App, fx: &Fx, w: u16, h: u16) -> Buffer {
        ts::render(w, h, |f| {
            let area = f.area();
            render_standby_at(f, area, app, &fx.ctx(), when());
        })
    }

    #[test]
    fn clock_page_has_block_clock_session_and_readouts() {
        let mut app = standby_app();
        at_page(&mut app, StandbyPage::Clock);
        let fx = Fx::new(true, false);
        for (w, h) in SIZES {
            let buf = draw(&app, &fx, w, h);
            let s = text(&buf);
            assert!(s.contains("STANDBY"), "{w}x{h}\n{s}");
            assert!(s.contains("SESIÓN 304 · SÁBADO 31 OCT"), "{w}x{h}\n{s}");
            assert!(s.contains("▀▀█"), "block digits {w}x{h}\n{s}");
            assert!(s.contains("TEMP 21.4 °C"), "{w}x{h}\n{s}");
            assert!(s.contains("HUMEDAD 054 %"), "{w}x{h}\n{s}");
            assert!(s.contains("VIENTO 012 km/h"), "{w}x{h}\n{s}");
            assert!(s.contains("Monthly backup"), "{w}x{h}\n{s}");
            assert!(s.contains("● ○ ○"), "indicator {w}x{h}\n{s}");
        }
    }

    #[test]
    fn colors_come_from_the_theme_dimmed_or_not() {
        let mut app = standby_app();
        at_page(&mut app, StandbyPage::Clock);
        for dimmed in [false, true] {
            let fx = Fx::new(dimmed, false);
            let t = &fx.theme;
            let slots = [
                t.bg,
                t.panel,
                t.panel2,
                t.line,
                t.line_strong,
                t.tick,
                t.ink,
                t.ink_muted,
                t.ink_dim,
                t.signal,
                t.signal_soft,
                t.on_signal,
                t.data,
                t.data_soft,
                t.caution,
                t.caution_soft,
                t.on_caution,
                t.alert,
                t.alert_soft,
                t.on_alert,
                t.nominal,
                t.focus,
                t.selection,
                crate::ui::theme::TERMINAL_DEFAULT,
            ];
            let buf = draw(&app, &fx, 120, 40);
            for cell in buf.content() {
                assert!(
                    slots.contains(&cell.fg),
                    "fg outside the theme: {:?}",
                    cell.fg
                );
                assert!(
                    slots.contains(&cell.bg),
                    "bg outside the theme: {:?}",
                    cell.bg
                );
            }
            // The big clock is in signal BOLD
            let s = text(&buf);
            let y = s.lines().position(|l| l.contains("▀▀█")).unwrap() as u16;
            let x = (0..120).find(|&x| buf[(x, y)].symbol() != " ").unwrap();
            assert_eq!(buf[(x, y)].fg, t.signal);
            assert!(buf[(x, y)].modifier.contains(Modifier::BOLD));
        }
        let a = Theme::get("sec9", false);
        let b = Theme::get("sec9", true);
        assert_ne!(a.signal, b.signal, "dimming really changes the colour");
    }

    #[test]
    fn only_the_colon_blinks() {
        let mut app = standby_app();
        at_page(&mut app, StandbyPage::Clock);
        let mut fx = Fx::new(true, false);
        let on = text(&draw(&app, &fx, 120, 40));
        fx.frame = 1;
        assert_eq!(on, text(&draw(&app, &fx, 120, 40)), "same half second");
        fx.frame = 2;
        let off = text(&draw(&app, &fx, 120, 40));
        assert_ne!(on, off);
        let diff: Vec<_> = on
            .chars()
            .zip(off.chars())
            .filter(|(a, b)| a != b)
            .collect();
        assert!(diff.iter().all(|(a, b)| *a == '●' && *b == ' '), "{diff:?}");
    }

    #[test]
    fn normal_clock_size_and_hidden_widgets() {
        let mut app = standby_app();
        app.config.ui.clock_size = "normal".into();
        app.config.ui.standby_show_weather = false;
        app.config.ui.standby_show_calendar = false;
        at_page(&mut app, StandbyPage::Clock);
        let s = text(&draw(&app, &Fx::new(false, false), 120, 40));
        assert!(s.contains("21:30:15"), "{s}");
        assert!(
            !s.contains("▀▀█") && !s.contains("TEMP") && !s.contains("AGENDA"),
            "{s}"
        );
    }

    #[test]
    fn standby_max_width_limits_the_block() {
        let mut app = standby_app();
        app.config.ui.standby_max_width = 50;
        at_page(&mut app, StandbyPage::Clock);
        let buf = draw(&app, &Fx::new(false, false), 120, 40);
        let s = text(&buf);
        let y = s.lines().position(|l| l.contains("STANDBY")).unwrap() as u16;
        let r = row(&buf, y);
        let start = r.find("MODO").unwrap();
        assert_eq!(start, 35, "centred in 50 columns: {r}");
        assert!(r.trim_end().ends_with("STBY"));
        assert_eq!(r.trim_end().chars().count(), 85, "{r}");
    }

    #[test]
    fn critical_alert_is_a_compact_hazard_banner() {
        let mut app = standby_app();
        app.alert_manager.set_alerts(vec![Alert {
            id: "a".into(),
            title: "Disk full".into(),
            message: "/ at 97%".into(),
            severity: AlertSeverity::Critical,
            timestamp: when(),
        }]);
        at_page(&mut app, StandbyPage::Clock);
        for (w, h) in SIZES {
            let s = text(&draw(&app, &Fx::new(true, false), w, h));
            assert!(s.contains("WARNING  Disk full: / at 97%"), "{w}x{h}\n{s}");
            assert!(s.contains("╱╱╱"), "{s}");
        }
        app.alert_manager.active_alerts[0].severity = AlertSeverity::Warning;
        let s = text(&draw(&app, &Fx::new(true, false), 120, 40));
        assert!(s.contains("● PRECAUCIÓN Disk full"), "{s}");
        assert!(!s.contains("╱╱╱"));
    }

    #[test]
    fn nodes_page_has_lamp_name_and_cpu_meter() {
        let mut app = standby_app();
        at_page(&mut app, StandbyPage::Nodes);
        for (w, h) in SIZES {
            let s = text(&draw(&app, &Fx::new(true, false), w, h));
            assert!(s.contains("NODOS DEL CLÚSTER"), "{w}x{h}\n{s}");
            assert!(s.contains("21:30"), "{s}");
            let nodo3 = s.lines().find(|l| l.contains("Nodo3 Server")).unwrap();
            assert!(nodo3.contains("● EN LÍNEA"), "{nodo3}");
            assert!(nodo3.contains("▰▰▰▰▰▰▰▰▰▱ 093% ✕ LÍMITE"), "{nodo3}");
            assert!(nodo3.contains("0014 ms"), "{nodo3}");
            let nodo4 = s.lines().find(|l| l.contains("Nodo4 Cloud")).unwrap();
            assert!(nodo4.contains("● FALLO"), "{nodo4}");
            let local = s.lines().find(|l| l.contains("nodo1-server")).unwrap();
            assert!(
                local.contains("● ACTIVO") && local.contains("042%"),
                "{local}"
            );
            assert!(s.contains("○ ● ○"), "indicator on page 2\n{s}");
        }
    }

    #[test]
    fn ascii_mode_uses_only_ascii_marks() {
        let mut app = standby_app();
        let fx = Fx::new(false, true);
        at_page(&mut app, StandbyPage::Clock);
        let s = text(&draw(&app, &fx, 120, 40));
        assert!(s.contains("### ###"), "{s}");
        assert!(s.contains("* . ."), "{s}");
        assert!(
            !s.contains('●') && !s.contains('▀') && !s.contains('─'),
            "{s}"
        );
        at_page(&mut app, StandbyPage::Nodes);
        let s = text(&draw(&app, &fx, 120, 40));
        assert!(s.contains("#########- 093%"), "{s}");
        assert!(!s.contains('▰') && !s.contains('┏'), "{s}");
    }

    #[test]
    fn burnin_offset_shifts_content() {
        let mut app = standby_app();
        at_page(&mut app, StandbyPage::Clock);
        let fx = Fx::new(true, false);
        let a = text(&draw(&app, &fx, 120, 40));
        app.burnin_offset_x = 2;
        app.burnin_offset_y = 1;
        let b = text(&draw(&app, &fx, 120, 40));
        let ya = a.lines().position(|l| l.contains("SESIÓN")).unwrap();
        let yb = b.lines().position(|l| l.contains("SESIÓN")).unwrap();
        assert_ne!(a, b);
        assert!(yb.abs_diff(ya) <= 1);
    }

    #[test]
    fn no_panic_on_tiny_sizes() {
        let mut app = standby_app();
        app.alert_manager.set_alerts(vec![Alert {
            id: "a".into(),
            title: "X".into(),
            message: "Y".into(),
            severity: AlertSeverity::Critical,
            timestamp: when(),
        }]);
        app.burnin_offset_x = 2;
        app.burnin_offset_y = 1;
        for page in [StandbyPage::Clock, StandbyPage::Nodes] {
            at_page(&mut app, page);
            for ascii in [false, true] {
                let fx = Fx::new(true, ascii);
                for (w, h) in [
                    (1, 1),
                    (20, 1),
                    (20, 3),
                    (20, 10),
                    (4, 2),
                    (80, 24),
                    (227, 54),
                ] {
                    draw(&app, &fx, w, h);
                }
                ts::render(0, 0, |f| {
                    render_standby_at(f, Rect::default(), &app, &fx.ctx(), when())
                });
            }
        }
    }

    /// Manual dump: `cargo test dump_standby -- --ignored --nocapture`
    #[test]
    #[ignore = "manual visual dump; run with --ignored --nocapture"]
    fn dump_standby() {
        let mut app = standby_app();
        let fx = Fx::new(true, false);
        for page in [StandbyPage::Clock, StandbyPage::Nodes] {
            at_page(&mut app, page);
            println!("{}", text(&draw(&app, &fx, 120, 40)));
        }
    }
}
