//! Pestaña "Asistente" con el sistema DENNŌ: secciones `HudFrame` con código,
//! salud con `StatusLamp`, notificaciones con palabra de severidad y tareas como
//! `TaskRow`. Lo que redacta el asistente (resumen) es una señal (`signal`).

use crate::app::App;
use crate::models::{
    is_critical, parse_date, parse_time, ActionItem, AssistantFeed, FeedAgendaItem, HealthLevel,
    ItemKind, FEED_STALE_SECS,
};
use crate::ui::components::ask_modal::wrap_cells;
use crate::ui::components::render_header;
use crate::ui::widgets::hud::{
    cell_width, kbd, truncate_cells, HazardBanner, HazardTone, HudFrame, LampState, StatusLamp,
};
use crate::ui::{is_compact, Ctx};
use chrono::{DateTime, Local, NaiveDate};
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph, Wrap};
use ratatui::Frame;
use std::cell::Cell;
use std::time::Instant;

/// Pestaña "Asistente": cabecera más el panel del feed (con selección).
pub fn render_assistant_view(f: &mut Frame, area: Rect, app: &App, ctx: &Ctx) {
    let area = area.intersection(f.area());
    if area.width == 0 || area.height == 0 {
        return;
    }
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(2), Constraint::Min(1)])
        .split(area);
    render_header(f, chunks[0], app, ctx.theme, ctx.icons, ctx.i18n);
    render_assistant_panel(f, chunks[1], app, ctx, true);
}

/// Dibuja el marco y devuelve su interior (vacío si no entra).
fn frame(f: &mut Frame, area: Rect, ctx: &Ctx, hud: HudFrame) -> Rect {
    hud.render_frame(f, area, ctx)
}

/// Panel del asistente: resumen arriba, línea de salud y columnas de
/// notificaciones, agenda/tareas y clima. Con `interactive` (pestaña) se dibuja
/// el cursor de selección; en el salvapantallas es solo lectura.
pub fn render_assistant_panel(f: &mut Frame, area: Rect, app: &App, ctx: &Ctx, interactive: bool) {
    let area = area.intersection(f.area());
    if area.width == 0 || area.height == 0 {
        return;
    }
    let now = Local::now();
    let state = &app.assistant;
    let t = ctx.theme;

    let age = state
        .feed
        .as_ref()
        .and_then(|feed| feed.age_secs(now))
        .or_else(|| state.last_fetch.map(|t| (now - t).num_seconds()));
    let stale = age.is_some_and(|a| a > FEED_STALE_SECS);
    let briefing_label = ctx.i18n.title_briefing();

    let Some(feed) = state.feed.as_ref() else {
        // Sin feed: lámpara FALLO con la palabra y el motivo
        let inner = frame(
            f,
            area,
            ctx,
            HudFrame::new(briefing_label).jp("概要").code("AST.01"),
        );
        let mut lines = vec![
            Line::from(""),
            StatusLamp::new(LampState::Alert)
                .label(ctx.i18n.feed_missing())
                .line(ctx),
        ];
        if let Some(err) = &state.error {
            lines.push(Line::from(Span::styled(
                err.as_str(),
                Style::default().fg(t.alert),
            )));
        }
        f.render_widget(
            Paragraph::new(lines)
                .alignment(Alignment::Center)
                .wrap(Wrap { trim: true }),
            inner,
        );
        return;
    };

    let compact = is_compact(area);
    let briefing_height = if compact { 4 } else { 5 };
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(briefing_height),
            Constraint::Length(1),
            Constraint::Min(3),
        ])
        .split(area);

    // 1. Resumen del día: lo redacta el asistente → signal. Quién y cuándo, en ink_dim
    let inner = frame(
        f,
        rows[0],
        ctx,
        HudFrame::new(briefing_label).jp("概要").code("AST.01"),
    );
    let mut head = Vec::new();
    if let Some(src) = feed.briefing_source.as_deref().filter(|s| !s.is_empty()) {
        let mut label = ctx.i18n.briefing_source_label(src);
        if let Some(time) = feed
            .briefing_generated_at
            .as_deref()
            .and_then(parse_time)
            .map(|t| t.with_timezone(&Local).format("%H:%M").to_string())
        {
            label = format!("{label} {time}");
        }
        head.push(Span::styled(
            format!("[{label}] "),
            Style::default().fg(t.ink_dim),
        ));
    }
    head.push(Span::styled(
        feed.briefing.as_deref().unwrap_or("-"),
        Style::default().fg(t.signal),
    ));
    let mut brief_lines = vec![Line::from(head)];
    if let Some(err) = &state.error {
        brief_lines.push(Line::from(vec![
            Span::styled(
                format!("{} ", LampState::Alert.word(ctx.i18n.lang)),
                Style::default().fg(t.alert).add_modifier(Modifier::BOLD),
            ),
            Span::styled(err.as_str(), t.stale_style()),
        ]));
    }
    f.render_widget(Paragraph::new(brief_lines).wrap(Wrap { trim: true }), inner);

    // 2. Salud de los servicios y antigüedad del feed
    render_health_line(f, rows[1], feed, age, stale, ctx);

    // 3. Columnas
    let col_constraints = if compact {
        vec![Constraint::Percentage(50), Constraint::Percentage(50)]
    } else {
        vec![
            Constraint::Percentage(40),
            Constraint::Percentage(35),
            Constraint::Percentage(25),
        ]
    };
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints(col_constraints)
        .split(rows[2]);

    let items = app.visible_items();
    let selected = if interactive {
        app.selected_index(&items)
    } else {
        None
    };
    // Tarea esperando la segunda pulsación (solo en la pestaña)
    let confirm_key = app
        .assist
        .confirm
        .as_ref()
        .filter(|(_, until)| interactive && Instant::now() < *until)
        .map(|(k, _)| k.as_str());
    let list = ListCtx {
        feed,
        items: &items,
        selected,
        interactive,
        confirm_key,
    };

    render_notifications(f, cols[0], &list, &app.assist.notif_scroll, ctx);

    let middle = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Percentage(45), Constraint::Percentage(55)])
        .split(cols[1]);
    render_agenda(f, middle[0], feed, now, ctx);
    render_tasks(f, middle[1], &list, now, &app.assist.task_scroll, ctx);

    if !compact {
        if let Some(col) = cols.get(2) {
            render_feed_weather(f, *col, feed, app, ctx);
        }
    }

    // 4. Confirmación pendiente: franja de precaución al pie de las columnas
    if let Some(key) = confirm_key {
        let title = items
            .iter()
            .find(|i| i.key == key && i.kind == ItemKind::Task)
            .and_then(|i| feed.tasks.get(i.feed_idx))
            .map(|t| t.title.as_str())
            .unwrap_or_default();
        render_confirm_banner(f, rows[2], title, ctx);
    }
}

/// Franja `CAUTION` con las teclas para confirmar o cancelar.
fn render_confirm_banner(f: &mut Frame, area: Rect, task: &str, ctx: &Ctx) {
    let muted = Style::default().fg(ctx.theme.ink_muted);
    let banner =
        HazardBanner::new(HazardTone::Caution, ctx.i18n.confirm_task_title(task)).body(vec![
            Line::from(vec![
                kbd("ENTER", ctx),
                Span::styled(format!(" {}", ctx.i18n.word_confirm()), muted),
                Span::raw("  "),
                kbd("ESC", ctx),
                Span::styled(format!(" {}", ctx.i18n.word_cancel()), muted),
            ]),
        ]);
    let h = banner.height().min(area.height);
    if h == 0 || area.width == 0 {
        return;
    }
    let rect = Rect {
        y: area.bottom() - h,
        height: h,
        ..area
    };
    f.render_widget(Clear, rect);
    banner.render_frame(f, rect, ctx);
}

/// Lo que las listas seleccionables necesitan saber.
struct ListCtx<'a> {
    feed: &'a AssistantFeed,
    items: &'a [ActionItem],
    selected: Option<usize>,
    interactive: bool,
    /// Clave de la tarea pendiente de confirmar
    confirm_key: Option<&'a str>,
}

impl ListCtx<'_> {
    fn selected_kind(&self) -> Option<ItemKind> {
        self.selected
            .and_then(|i| self.items.get(i))
            .map(|i| i.kind)
    }
}

fn lamp_for(level: HealthLevel) -> LampState {
    match level {
        HealthLevel::Ok => LampState::Nominal,
        HealthLevel::Warn => LampState::Caution,
        HealthLevel::Error => LampState::Alert,
    }
}

/// Una línea: cada servicio con su lámpara (los problemas primero y con su
/// detalle) y, a la derecha, la lámpara del feed con su antigüedad.
fn render_health_line(
    f: &mut Frame,
    area: Rect,
    feed: &AssistantFeed,
    age: Option<i64>,
    stale: bool,
    ctx: &Ctx,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let t = ctx.theme;
    // Derecha: feed viejo → PRECAUCIÓN con la palabra; si no, EN LÍNEA
    let mut right: Vec<Span> = Vec::new();
    if let Some(a) = age {
        let lamp = if stale {
            StatusLamp::new(LampState::Caution).label(format!(
                "{} · {}",
                ctx.i18n.feed_stale(),
                ctx.i18n.generated_ago(a)
            ))
        } else {
            StatusLamp::new(LampState::Nominal).label(ctx.i18n.generated_ago(a))
        };
        right = lamp.spans(ctx);
        right.push(Span::raw(" "));
    }
    let right_w = right
        .iter()
        .map(|s| cell_width(&s.content))
        .sum::<usize>()
        .min(area.width as usize) as u16;
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Min(1), Constraint::Length(right_w)])
        .split(area);

    let left_w = cols[0].width as usize;
    let mut spans = vec![Span::styled(
        format!(" {} ", ctx.i18n.label_health()),
        t.label_style(),
    )];
    let mut items: Vec<_> = feed
        .health
        .as_ref()
        .map(|h| h.items.iter().collect())
        .unwrap_or_default();
    items.sort_by_key(|i| std::cmp::Reverse(i.level()));
    if items.is_empty() {
        spans.push(Span::styled("-", Style::default().fg(t.ink_dim)));
    }
    let mut used: usize = spans.iter().map(|s| cell_width(&s.content)).sum();
    for item in items {
        let mut text = item.name.clone();
        if item.level() != HealthLevel::Ok && !item.detail.is_empty() {
            text = format!("{text}: {}", item.detail);
        }
        let lamp = StatusLamp::new(lamp_for(item.level())).label(text);
        let mut part = lamp.spans(ctx);
        part.push(Span::raw("  "));
        let w: usize = part.iter().map(|s| cell_width(&s.content)).sum();
        if used + w > left_w {
            // Lo que no entra se corta con «…» (el primero siempre se ve)
            // Una celda libre antes de la lámpara del feed
            let room = left_w.saturating_sub(used + 1);
            if room > 1 {
                let flat: String = part.iter().map(|s| s.content.as_ref()).collect();
                let color = lamp_for(item.level()).color(ctx);
                spans.push(Span::styled(
                    truncate_cells(&flat, room),
                    Style::default().fg(color),
                ));
            }
            break;
        }
        used += w;
        spans.extend(part);
    }
    f.render_widget(Paragraph::new(Line::from(spans)), cols[0]);
    if !right.is_empty() {
        f.render_widget(
            Paragraph::new(Line::from(right)).alignment(Alignment::Right),
            cols[1],
        );
    }
}

/// Palabra y color de la severidad (nunca solo color).
fn severity(ctx: &Ctx, sev: &str) -> (&'static str, Color) {
    let critical = is_critical(sev);
    let warning = matches!(
        sev.trim().to_lowercase().as_str(),
        "warning" | "warn" | "aviso"
    );
    let color = if critical {
        ctx.theme.alert
    } else if warning {
        ctx.theme.caution
    } else {
        ctx.theme.data
    };
    (ctx.i18n.severity_word(critical, warning), color)
}

fn short_time(s: &str) -> String {
    parse_time(s)
        .map(|t| t.with_timezone(&Local).format("%H:%M").to_string())
        .unwrap_or_default()
}

/// Marca de la fila resaltada (`▸ `) o su hueco; vacío si no es interactivo.
fn cursor_span(ctx: &Ctx, list: &ListCtx, selected: bool) -> Option<Span<'static>> {
    if !list.interactive {
        return None;
    }
    Some(if selected {
        Span::styled(
            if ctx.ascii { "> " } else { "▸ " },
            ctx.theme.signal_style(),
        )
    } else {
        Span::raw("  ")
    })
}

/// Fondo de la fila resaltada.
fn highlight(ctx: &Ctx) -> Style {
    Style::default().bg(ctx.theme.selection)
}

fn spans_width(spans: &[Span]) -> usize {
    spans.iter().map(|s| cell_width(&s.content)).sum()
}

/// Recorta `lines` a la ventana visible: recuerda el desplazamiento y lo mueve
/// solo lo necesario para que quede a la vista el rango `sel` (primera y última línea).
fn visible_window<'a>(
    lines: Vec<Line<'a>>,
    sel: Option<(usize, usize)>,
    height: usize,
    memory: &Cell<usize>,
) -> (Vec<Line<'a>>, bool, bool) {
    let max = lines.len().saturating_sub(height);
    let mut offset = memory.get().min(max);
    if let Some((start, end)) = sel {
        if start < offset {
            offset = start;
        } else if end + 1 > offset + height {
            offset = (end + 1).saturating_sub(height).min(start);
        }
    }
    memory.set(offset);
    let more_below = offset < max;
    (
        lines.into_iter().skip(offset).collect(),
        offset > 0,
        more_below,
    )
}

/// Flechas en el rótulo cuando la lista continúa fuera de la vista.
fn scroll_marks(above: bool, below: bool, ascii: bool) -> &'static str {
    match (above, below, ascii) {
        (true, true, false) => " ↑↓",
        (true, false, false) => " ↑",
        (false, true, false) => " ↓",
        (true, true, true) => " ^v",
        (true, false, true) => " ^",
        (false, true, true) => " v",
        _ => "",
    }
}

fn render_notifications(
    f: &mut Frame,
    area: Rect,
    list: &ListCtx,
    scroll: &Cell<usize>,
    ctx: &Ctx,
) {
    let t = ctx.theme;
    let feed = list.feed;
    let notifs: Vec<(usize, &ActionItem)> = list
        .items
        .iter()
        .enumerate()
        .filter(|(_, i)| i.kind == ItemKind::Notification)
        .collect();

    // El interior del marco: 2 de borde
    let inner_w = area.width.saturating_sub(2) as usize;
    let inner_h = area.height.saturating_sub(2) as usize;
    let mut lines: Vec<Line> = Vec::new();
    let mut sel_range = None;
    if notifs.is_empty() {
        lines.push(Line::from(Span::styled(
            ctx.i18n.no_notifications(),
            Style::default().fg(t.ink_dim),
        )));
    }
    for (pos, item) in &notifs {
        let Some(n) = feed.notifications.get(item.feed_idx) else {
            continue;
        };
        let is_sel = list.selected == Some(*pos);
        let start = lines.len();
        let (word, color) = severity(ctx, &n.severity);
        let mut head = Vec::new();
        head.extend(cursor_span(ctx, list, is_sel));
        head.push(Span::styled(
            format!("{word} "),
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        ));
        let time = short_time(&n.time);
        let meta = [time.as_str(), n.source.as_str()]
            .iter()
            .filter(|s| !s.is_empty())
            .copied()
            .collect::<Vec<_>>()
            .join(" ");
        let meta = if meta.is_empty() {
            String::new()
        } else {
            format!("  {meta}")
        };
        let room = inner_w.saturating_sub(spans_width(&head));
        let title_w = cell_width(&n.title);
        let show_meta = title_w + cell_width(&meta) <= room;
        head.push(Span::styled(
            truncate_cells(&n.title, room),
            Style::default().fg(t.ink).add_modifier(Modifier::BOLD),
        ));
        if show_meta && !meta.is_empty() {
            head.push(Span::styled(meta, Style::default().fg(t.ink_dim)));
        }
        lines.push(Line::from(head));
        if !n.body.is_empty() {
            let indent = if list.interactive { 4 } else { 2 };
            for part in wrap_cells(&n.body, inner_w.saturating_sub(indent).max(8)) {
                lines.push(Line::from(Span::styled(
                    format!("{}{part}", " ".repeat(indent)),
                    Style::default().fg(t.ink_muted),
                )));
            }
        }
        if is_sel {
            for l in &mut lines[start..] {
                l.style = highlight(ctx);
            }
            sel_range = Some((start, lines.len() - 1));
        }
    }

    let (window, above, below) = visible_window(lines, sel_range, inner_h, scroll);
    let label = format!(
        "{} ({}){}",
        ctx.i18n.title_notifications(),
        notifs.len(),
        scroll_marks(above, below, ctx.ascii)
    );
    let inner = frame(
        f,
        area,
        ctx,
        HudFrame::new(&label)
            .jp("通知")
            .code("AST.02")
            .active(list.selected_kind() == Some(ItemKind::Notification)),
    );
    f.render_widget(Paragraph::new(window), inner);
}

/// Eventos de hoy y mañana (y los que no tienen fecha legible, al final).
fn agenda_window(
    items: &[FeedAgendaItem],
    now: DateTime<Local>,
) -> Vec<(Option<DateTime<Local>>, &FeedAgendaItem)> {
    let today = now.date_naive();
    let tomorrow = today.succ_opt().unwrap_or(today);
    let mut out: Vec<_> = items
        .iter()
        .map(|i| (i.when().map(|t| t.with_timezone(&Local)), i))
        .filter(|(t, _)| match t {
            Some(t) => t.date_naive() == today || t.date_naive() == tomorrow,
            None => true,
        })
        .collect();
    out.sort_by_key(|(t, _)| t.map(|t| t.timestamp()).unwrap_or(i64::MAX));
    out
}

fn render_agenda(f: &mut Frame, area: Rect, feed: &AssistantFeed, now: DateTime<Local>, ctx: &Ctx) {
    let t = ctx.theme;
    let items = agenda_window(&feed.agenda, now);
    let mut lines = Vec::new();
    if items.is_empty() {
        lines.push(Line::from(Span::styled(
            ctx.i18n.no_agenda(),
            Style::default().fg(t.ink_dim),
        )));
    }
    let today = now.date_naive();
    // Solo el primer evento que todavía no empezó lleva la cuenta regresiva
    let mut countdown_given = false;
    for (time, item) in items {
        let when = match time {
            Some(t) => {
                let day = if t.date_naive() == today {
                    ctx.i18n.label_today()
                } else {
                    ctx.i18n.label_tomorrow()
                };
                if item.all_day {
                    format!("{day} ({})", ctx.i18n.label_all_day())
                } else {
                    format!("{day} {}", t.format("%H:%M"))
                }
            }
            None => item.time.clone(),
        };
        let mut spans = vec![
            Span::styled(
                format!("{} ", when.to_uppercase()),
                Style::default().fg(t.data).add_modifier(Modifier::BOLD),
            ),
            Span::styled(item.title.as_str(), Style::default().fg(t.ink)),
        ];
        if let Some(ts) = time.filter(|ts| !item.all_day && *ts > now && !countdown_given) {
            countdown_given = true;
            spans.push(Span::styled(
                format!("  {}", ctx.i18n.in_duration((ts - now).num_seconds())),
                t.signal_style(),
            ));
        }
        lines.push(Line::from(spans));
    }
    let inner = frame(
        f,
        area,
        ctx,
        HudFrame::new(ctx.i18n.title_agenda())
            .jp("予定")
            .code("CAL"),
    );
    f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
}

/// Vencimiento de una tarea: palabra fija y color, o la fecha tal como vino.
fn due_label(ctx: &Ctx, raw: Option<&str>, today: NaiveDate) -> Option<(String, Style, bool)> {
    let raw = raw.filter(|d| !d.trim().is_empty())?;
    let t = ctx.theme;
    let bold = |c: Color| Style::default().fg(c).add_modifier(Modifier::BOLD);
    let tomorrow = today.succ_opt().unwrap_or(today);
    Some(match parse_date(raw) {
        Some(d) if d < today => (ctx.i18n.task_due_overdue().to_string(), bold(t.alert), true),
        Some(d) if d == today => (
            ctx.i18n.task_due_today().to_string(),
            bold(t.caution),
            false,
        ),
        Some(d) if d == tomorrow => (
            ctx.i18n.task_due_tomorrow().to_string(),
            Style::default().fg(t.ink_muted),
            false,
        ),
        _ => (raw.to_string(), Style::default().fg(t.ink_dim), false),
    })
}

fn render_tasks(
    f: &mut Frame,
    area: Rect,
    list: &ListCtx,
    now: DateTime<Local>,
    scroll: &Cell<usize>,
    ctx: &Ctx,
) {
    let t = ctx.theme;
    let feed = list.feed;
    let today = now.date_naive();
    let tasks: Vec<(usize, &ActionItem)> = list
        .items
        .iter()
        .enumerate()
        .filter(|(_, i)| i.kind == ItemKind::Task)
        .collect();
    let inner_w = area.width.saturating_sub(2) as usize;
    let inner_h = area.height.saturating_sub(2) as usize;

    let mut lines = Vec::new();
    let mut sel_range = None;
    if tasks.is_empty() {
        lines.push(Line::from(Span::styled(
            ctx.i18n.no_tasks(),
            Style::default().fg(t.ink_dim),
        )));
    }
    for (pos, item) in &tasks {
        let Some(task) = feed.tasks.get(item.feed_idx) else {
            continue;
        };
        let is_sel = list.selected == Some(*pos);
        let pending = list.confirm_key == Some(item.key.as_str());
        let due = due_label(ctx, task.due.as_deref(), today);
        let overdue = due.as_ref().is_some_and(|d| d.2);

        // TaskRow: ▸ [ ] título ··· VENCIMIENTO
        let mut spans = Vec::new();
        spans.extend(cursor_span(ctx, list, is_sel));
        let (check, check_style) = if task.done || pending {
            (
                "[x] ",
                Style::default().fg(if pending { t.caution } else { t.nominal }),
            )
        } else {
            (
                "[ ] ",
                Style::default().fg(if overdue { t.alert } else { t.ink_muted }),
            )
        };
        spans.push(Span::styled(
            check,
            check_style.add_modifier(Modifier::BOLD),
        ));
        let room = inner_w.saturating_sub(spans_width(&spans));
        let due_w = due.as_ref().map(|d| cell_width(&d.0) + 1).unwrap_or(0);
        // El vencimiento se ve siempre que deje al menos 6 celdas al título
        let (title_room, show_due) = if due_w > 0 && room >= due_w + 6 {
            (room - due_w, true)
        } else {
            (room, false)
        };
        let title = truncate_cells(&task.title, title_room);
        let title_w = cell_width(&title);
        spans.push(Span::styled(
            title,
            Style::default().fg(if task.done { t.ink_dim } else { t.ink }),
        ));
        if let Some((word, style, _)) = due.filter(|_| show_due) {
            let gap = title_room.saturating_sub(title_w) + 1;
            spans.push(Span::raw(" ".repeat(gap)));
            spans.push(Span::styled(word, style));
        }
        let mut line = Line::from(spans);
        if is_sel {
            line.style = highlight(ctx);
            sel_range = Some((lines.len(), lines.len()));
        }
        lines.push(line);
    }

    let (window, above, below) = visible_window(lines, sel_range, inner_h, scroll);
    let label = format!(
        "{} ({}){}",
        ctx.i18n.title_tasks(),
        tasks.len(),
        scroll_marks(above, below, ctx.ascii)
    );
    let inner = frame(
        f,
        area,
        ctx,
        HudFrame::new(&label)
            .jp("任務")
            .code("TSK")
            .active(list.selected_kind() == Some(ItemKind::Task)),
    );
    f.render_widget(Paragraph::new(window), inner);
}

fn render_feed_weather(f: &mut Frame, area: Rect, feed: &AssistantFeed, app: &App, ctx: &Ctx) {
    let t = ctx.theme;
    let mut lines = Vec::new();
    let location;
    match feed.weather.as_ref() {
        Some(w) => {
            location = w.location.clone();
            if let Some(temp) = w.temp_c {
                lines.push(Line::from(Span::styled(
                    format!("{}{:.1}°C", ctx.icons.temp, temp),
                    Style::default().fg(t.ink).add_modifier(Modifier::BOLD),
                )));
            }
            if let (Some(min), Some(max)) = (w.min_c, w.max_c) {
                lines.push(Line::from(Span::styled(
                    format!("{:.0}° / {:.0}°", min, max),
                    Style::default().fg(t.data),
                )));
            }
            let mut extra = Vec::new();
            if let Some(r) = w.rain_mm {
                extra.push(format!("{} {:.1} mm", ctx.i18n.label_rain(), r));
            }
            if let Some(v) = w.wind_kmh {
                extra.push(format!("{} {:.0} km/h", ctx.i18n.label_wind(), v));
            }
            if !extra.is_empty() {
                lines.push(Line::from(Span::styled(
                    extra.join("  "),
                    Style::default().fg(t.ink_muted),
                )));
            }
            if !w.summary.is_empty() {
                lines.push(Line::from(""));
                lines.push(Line::from(Span::styled(
                    w.summary.as_str(),
                    Style::default().fg(t.ink),
                )));
            }
        }
        // Sin clima en el feed: usar el clima que Sentinux consulta localmente
        None => {
            location = app.weather.city_name.clone();
            lines.push(Line::from(Span::styled(
                format!(
                    "{}{:.1}°C",
                    ctx.icons.weather_icon(app.weather.weather_code),
                    app.weather.current_temp
                ),
                Style::default().fg(t.ink).add_modifier(Modifier::BOLD),
            )));
            lines.push(Line::from(Span::styled(
                ctx.i18n.weather_condition(app.weather.weather_code),
                Style::default().fg(t.ink_muted),
            )));
        }
    }
    let label = if location.is_empty() {
        ctx.i18n.title_weather().to_string()
    } else {
        format!("{} {}", ctx.i18n.title_weather(), location)
    };
    let inner = frame(f, area, ctx, HudFrame::new(&label).jp("天気").code("WX"));
    f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), inner);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{FeedHealth, FeedHealthItem, FeedNotification, FeedTask};
    use crate::ui::components::header::test_support::*;
    use crate::ui::Ctx;
    use std::time::Duration;

    fn agenda_now() -> DateTime<Local> {
        parse_time("2026-10-25T21:00:00-03:00")
            .unwrap()
            .with_timezone(&Local)
    }

    #[test]
    fn agenda_window_keeps_today_and_tomorrow_sorted() {
        let now = agenda_now();
        let mk = |time: &str, title: &str| FeedAgendaItem {
            time: time.into(),
            title: title.into(),
            ..Default::default()
        };
        let items = vec![
            mk("2026-10-26T09:00:00-03:00", "mañana"),
            mk("2026-10-30T09:00:00-03:00", "lejos"),
            mk("2026-10-25T22:00:00-03:00", "hoy"),
            mk("sin fecha", "texto"),
        ];
        let titles: Vec<_> = agenda_window(&items, now)
            .iter()
            .map(|(_, i)| i.title.as_str())
            .collect();
        assert_eq!(titles, vec!["hoy", "mañana", "texto"]);
    }

    #[test]
    fn visible_window_follows_selection_without_jumping() {
        let mk = |n: usize| {
            (0..n)
                .map(|i| Line::from(i.to_string()))
                .collect::<Vec<_>>()
        };
        let mem = Cell::new(0);
        // 10 líneas, ventana de 4: seleccionar la línea 6 la deja al fondo
        let (w, above, below) = visible_window(mk(10), Some((6, 6)), 4, &mem);
        assert_eq!((w.len(), above, below), (7, true, true));
        assert_eq!(mem.get(), 3);
        // subir una fila no mueve la ventana mientras siga visible
        let (_, _, _) = visible_window(mk(10), Some((5, 5)), 4, &mem);
        assert_eq!(mem.get(), 3);
        // salir por arriba sí la mueve
        let (_, above, _) = visible_window(mk(10), Some((1, 1)), 4, &mem);
        assert_eq!((mem.get(), above), (1, true));
    }

    /// App con un feed completo: salud, críticas, tareas con cada vencimiento.
    fn feed_app() -> App {
        let mut app = app();
        let now = Local::now();
        let today = now.date_naive();
        let day = |d: i64| {
            (today + chrono::Duration::days(d))
                .format("%Y-%m-%d")
                .to_string()
        };
        app.assistant.feed = Some(AssistantFeed {
            version: 2,
            generated_at: now.to_rfc3339(),
            briefing: Some("Todo bien salvo el disco de nodo3.".into()),
            briefing_source: Some("llm".into()),
            briefing_generated_at: Some(now.to_rfc3339()),
            health: Some(FeedHealth {
                items: vec![
                    FeedHealthItem {
                        name: "OpenClaw".into(),
                        status: "ok".into(),
                        detail: String::new(),
                    },
                    FeedHealthItem {
                        name: "Backup".into(),
                        status: "error".into(),
                        detail: "falló anoche".into(),
                    },
                ],
            }),
            agenda: vec![FeedAgendaItem {
                time: "HH:MM".into(),
                start: Some((now + chrono::Duration::minutes(80)).to_rfc3339()),
                title: "Dentista".into(),
                ..Default::default()
            }],
            notifications: vec![
                FeedNotification {
                    id: Some("n-aaaaaaaaaaaa".into()),
                    title: "Aviso de disco".into(),
                    body: "nodo3 85%".into(),
                    severity: "warning".into(),
                    source: "server".into(),
                    ..Default::default()
                },
                FeedNotification {
                    id: Some("n-bbbbbbbbbbbb".into()),
                    title: "Servicio caído".into(),
                    body: "jellyfin no responde desde hace 10 minutos".into(),
                    severity: "critical".into(),
                    ..Default::default()
                },
            ],
            tasks: vec![
                FeedTask {
                    id: Some("t-111111111111".into()),
                    title: "Pagar luz".into(),
                    due: Some(day(-2)),
                    ..Default::default()
                },
                FeedTask {
                    id: Some("t-222222222222".into()),
                    title: "Renovar dominio".into(),
                    due: Some(day(0)),
                    ..Default::default()
                },
                FeedTask {
                    id: Some("t-333333333333".into()),
                    title: "Llamar al técnico".into(),
                    due: Some(day(1)),
                    ..Default::default()
                },
                FeedTask {
                    id: Some("t-444444444444".into()),
                    title: "Revisar backups".into(),
                    due: Some("2031-03-04".into()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        });
        app
    }

    fn draw_view(app: &App, w: u16, h: u16, ascii: bool) -> ratatui::buffer::Buffer {
        let fx = Fixture::new(ascii);
        let ctx: Ctx = fx.ctx();
        render(w, h, |f| {
            let a = f.area();
            render_assistant_view(f, a, app, &ctx);
        })
    }

    fn select_key(app: &mut App, key: &str) {
        app.assist.selected_key = app
            .visible_items()
            .into_iter()
            .find(|i| i.id.as_deref() == Some(key))
            .map(|i| i.key);
    }

    #[test]
    fn sections_carry_hud_codes_and_words() {
        let mut app = feed_app();
        select_key(&mut app, "t-222222222222");
        let screen = text(&draw_view(&app, 120, 40, false));
        for code in ["AST.01", "AST.02", "CAL", "TSK", "WX"] {
            assert!(screen.contains(code), "{code}:\n{screen}");
        }
        assert!(screen.contains("FALLO Backup: falló anoche"), "{screen}");
        assert!(screen.contains("CRÍTICO Servicio caído"));
        assert!(screen.contains("AVISO Aviso de disco"));
        assert!(screen.contains("[IA "), "fuente del resumen");
        assert!(screen.contains("ATRASADA"));
        assert!(screen.contains("VENCE HOY"));
        assert!(screen.contains("MAÑANA"));
        assert!(screen.contains("2031-03-04"));
        assert!(screen.contains("▸ [ ] Renovar dominio"), "{screen}");
        let compact = text(&draw_view(&app, 80, 24, false));
        assert!(compact.contains("Salud") && compact.contains("generado hace"));
    }

    #[test]
    fn selected_row_uses_selection_background_and_briefing_is_signal() {
        let mut app = feed_app();
        select_key(&mut app, "t-111111111111");
        let fx = Fixture::new(false);
        let buf = draw_view(&app, 120, 40, false);
        let find = |needle: &str| {
            (0..40)
                .find_map(|y| {
                    let r = row(&buf, y);
                    r.find(needle).map(|b| (r[..b].chars().count() as u16, y))
                })
                .unwrap()
        };
        let (x, y) = find("Pagar luz");
        assert_eq!(buf[(x, y)].bg, fx.theme.selection);
        let (x, y) = find("ATRASADA");
        assert_eq!(buf[(x, y)].fg, fx.theme.alert);
        let (x, y) = find("VENCE HOY");
        assert_eq!(buf[(x, y)].fg, fx.theme.caution);
        let (x, y) = find("Todo bien");
        assert_eq!(buf[(x, y)].fg, fx.theme.signal);
    }

    #[test]
    fn english_due_words() {
        let mut app = feed_app();
        app.config.language = "en".into();
        let mut fx = Fixture::new(false);
        fx.i18n = crate::i18n::I18n::new("en");
        let buf = render(120, 40, |f| {
            let a = f.area();
            render_assistant_view(f, a, &app, &fx.ctx());
        });
        let screen = text(&buf);
        assert!(screen.contains("OVERDUE") && screen.contains("DUE TODAY"));
        assert!(screen.contains("TOMORROW"));
    }

    #[test]
    fn stale_and_missing_feed_use_lamp_words() {
        let mut app = feed_app();
        let old = (Local::now() - chrono::Duration::minutes(45)).to_rfc3339();
        app.assistant.feed.as_mut().unwrap().generated_at = old;
        let screen = text(&draw_view(&app, 120, 40, false));
        assert!(screen.contains("PRECAUCIÓN FEED VIEJO"), "{screen}");

        app.assistant.feed = None;
        app.assistant.error = Some("Sin conexión".into());
        let screen = text(&draw_view(&app, 120, 40, false));
        assert!(screen.contains("FALLO Todavía no hay feed"), "{screen}");
        assert!(screen.contains("Sin conexión"));
    }

    #[test]
    fn pending_confirmation_shows_caution_banner_with_keys() {
        let mut app = feed_app();
        select_key(&mut app, "t-222222222222");
        let key = app.selected_item().unwrap().key;
        app.assist.confirm = Some((key, Instant::now() + Duration::from_secs(3)));
        let screen = text(&draw_view(&app, 120, 40, false));
        assert!(screen.contains("CAUTION"), "{screen}");
        assert!(screen.contains("¿MARCAR COMO HECHA? Renovar dominio"));
        assert!(screen.contains(" ENTER  CONFIRMAR"));
        assert!(screen.contains(" ESC  CANCELAR"));
        assert!(screen.contains("[x] Renovar dominio"));
        // Vencida: no hay franja
        app.assist.confirm = Some((
            app.selected_item().unwrap().key,
            Instant::now().checked_sub(Duration::from_secs(1)).unwrap(),
        ));
        assert!(!text(&draw_view(&app, 120, 40, false)).contains("CAUTION"));
    }

    #[test]
    fn ascii_markers() {
        let mut app = feed_app();
        select_key(&mut app, "t-222222222222");
        let screen = text(&draw_view(&app, 120, 40, true));
        assert!(screen.contains("> [ ] Renovar dominio"), "{screen}");
    }

    #[test]
    fn no_panic_on_tiny_areas_and_empty_feed() {
        let mut app = feed_app();
        select_key(&mut app, "n-bbbbbbbbbbbb");
        let sizes = TINY
            .iter()
            .copied()
            .chain([(20, 24), (80, 24), (120, 40), (0, 0)]);
        for (w, h) in sizes {
            if w == 0 || h == 0 {
                continue;
            }
            draw_view(&app, w, h, false);
            draw_view(&app, w, h, true);
        }
        app.assistant.feed = Some(AssistantFeed::default());
        for (w, h) in [(1, 1), (20, 1), (20, 10), (80, 24)] {
            draw_view(&app, w, h, false);
        }
        let fx = Fixture::new(false);
        render(10, 10, |f| {
            render_assistant_panel(f, Rect::default(), &app, &fx.ctx(), true);
        });
    }
}
