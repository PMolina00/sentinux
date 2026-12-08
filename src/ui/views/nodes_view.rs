use crate::app::App;
use crate::events::CollectorKind;
use crate::models::{DiskMetrics, DockerContainerInfo, History, SystemMetrics};
use crate::ui::components::freshness::{self, Freshness};
use crate::ui::components::network_card::ping_value;
use crate::ui::components::render_header;
use crate::ui::components::system_card::{fill_well, gap, pad_cells, row};
use crate::ui::views::dashboard_view::column_gap;
use crate::ui::widgets::{
    cell_width, pad_num, truncate_cells, HudFrame, LampState, Readout, SegmentMeter, StatusLamp,
    Tone,
};
use crate::ui::Ctx;
use chrono::Local;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Sparkline, Wrap};
use ratatui::Frame;
use std::time::Duration;

/// Segundos sin dato nuevo a partir de los cuales una lectura se considera
/// vieja cuando no se conoce el intervalo del colector de nodos.
pub(crate) const STALE_SECS: i64 = 30;
/// Alto máximo de la sparkline de CPU en cada tarjeta de nodo
const SPARK_HEIGHT: u16 = 6;
/// Filas fijas de una tarjeta con datos: estado, CPU, RAM, disco, uptime
const FIXED_ROWS: u16 = 5;
/// Ancho mínimo de una tarjeta de la grilla
const CARD_MIN_WIDTH: u16 = 40;

/// Resumen de un nodo (local o remoto) para la grilla.
struct NodeSummary<'a> {
    tab: usize,
    name: &'a str,
    local: bool,
    online: bool,
    latency_ms: Option<f64>,
    /// Segundos desde el último dato (remotos); `None` = nunca visto o local
    age_secs: Option<i64>,
    /// Intervalo del colector de nodos (para la frescura de `age_secs`)
    interval: Option<Duration>,
    system: Option<&'a SystemMetrics>,
    disk: Option<(&'a str, f64)>,
    error: Option<&'a str>,
    /// Aviso discreto: desajuste de versión o "reintento en N s"
    note: Option<String>,
    history: Option<&'a History>,
}

/// Pestaña "Nodos": cabecera más la grilla de nodos.
pub fn render_nodes_view(f: &mut Frame, area: Rect, app: &App, ctx: &Ctx) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(2), Constraint::Min(1)])
        .split(area);
    render_header(f, chunks[0], app, ctx.theme, ctx.icons, ctx.i18n);
    render_nodes_grid(f, chunks[1], app, ctx);
}

/// Grilla con el servidor local y todos los remotos lado a lado
/// (también se usa como página del salvapantallas).
pub fn render_nodes_grid(f: &mut Frame, area: Rect, app: &App, ctx: &Ctx) {
    let area = area.intersection(f.area());
    if area.width == 0 || area.height == 0 {
        return;
    }
    let mut nodes = vec![NodeSummary {
        tab: 1,
        name: app.system.hostname.as_str(),
        local: true,
        online: true,
        latency_ms: None,
        age_secs: None,
        interval: None,
        system: Some(&app.system),
        disk: worst_disk(&app.disks),
        error: None,
        note: None,
        history: Some(&app.cpu_history),
    }];
    let now = Local::now();
    let interval = Some(app.data_age(CollectorKind::RemoteNodes).1);
    for (idx, node) in app.remote_nodes.iter().enumerate() {
        nodes.push(NodeSummary {
            tab: idx + 2,
            name: node.name.as_str(),
            local: false,
            online: node.is_online,
            latency_ms: node.latency_ms,
            age_secs: node.last_seen.map(|t| (now - t).num_seconds()),
            interval,
            system: node.system.as_ref().filter(|_| node.is_online),
            disk: worst_disk(&node.disks),
            error: node.error_message.as_deref(),
            note: node.note(),
            history: app.remote_cpu_history.get(&node.id),
        });
    }

    // Columnas según el ancho (mínimo ~40 columnas por tarjeta)
    let cols = ((area.width / CARD_MIN_WIDTH).max(1) as usize).min(nodes.len());
    let rows = nodes.len().div_ceil(cols);
    let row_chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints(vec![Constraint::Ratio(1, rows as u32); rows])
        .split(area);

    for (r, row_area) in row_chunks.iter().enumerate() {
        let col_chunks = Layout::default()
            .direction(Direction::Horizontal)
            .constraints(vec![Constraint::Ratio(1, cols as u32); cols])
            .spacing(column_gap(area.width))
            .split(*row_area);
        for (c, cell) in col_chunks.iter().enumerate() {
            if let Some(node) = nodes.get(r * cols + c) {
                render_node_card(f, *cell, node, ctx);
            }
        }
    }
}

/// Ancho en celdas de una fila de spans.
fn line_cells(spans: &[Span]) -> usize {
    spans.iter().map(|s| cell_width(&s.content)).sum()
}

/// Disco más lleno: (punto de montaje, % usado).
fn worst_disk(disks: &[DiskMetrics]) -> Option<(&str, f64)> {
    disks
        .iter()
        .max_by(|a, b| a.used_percent.total_cmp(&b.used_percent))
        .map(|d| (d.mount_point.as_str(), d.used_percent))
}

/// `● EN LÍNEA` / `● FALLO` según el estado del nodo.
pub(crate) fn node_lamp(online: bool) -> StatusLamp {
    StatusLamp::new(if online {
        LampState::Nominal
    } else {
        LampState::Alert
    })
}

/// Frescura del último dato de un nodo con la clasificación de `freshness`
/// y el intervalo del colector de nodos. Sin intervalo, el umbral fijo de
/// antes: obsoleto pasados `STALE_SECS` (nunca retrasado).
pub(crate) fn node_freshness(age_secs: i64, interval: Option<Duration>) -> Freshness {
    let secs = age_secs.max(0) as u64;
    match interval {
        Some(iv) => freshness::classify(Some(Duration::from_secs(secs)), iv),
        None if age_secs > STALE_SECS => Freshness::Stale(secs),
        None => Freshness::Fresh,
    }
}

/// Antigüedad del último dato: `ink_dim` si es reciente, `caution` si viene
/// retrasada y `stale_style` si es vieja o el nodo está caído. `interval` es
/// el del colector de nodos (`App::data_age(RemoteNodes)`).
pub(crate) fn age_span(
    age_secs: Option<i64>,
    online: bool,
    interval: Option<Duration>,
    ctx: &Ctx,
) -> Span<'static> {
    let t = ctx.theme;
    match age_secs {
        Some(secs) => {
            let style = match node_freshness(secs, interval) {
                _ if !online => t.stale_style(),
                Freshness::Stale(_) | Freshness::NoData => t.stale_style(),
                Freshness::Delayed(_) => Style::default().fg(t.caution),
                Freshness::Fresh => Style::default().fg(t.ink_dim),
            };
            Span::styled(ctx.i18n.last_seen_ago(secs), style)
        }
        None => Span::styled(ctx.i18n.never_seen().to_string(), t.stale_style()),
    }
}

/// `PING 0003 ms` en `data` (lo remoto).
pub(crate) fn ping_spans(latency_ms: Option<f64>, ctx: &Ctx) -> Vec<Span<'static>> {
    Readout::new(ctx.i18n.label_ping(), ping_value(latency_ms))
        .unit("ms")
        .tone(Tone::Data)
        .spans(ctx)
}

/// `LABEL ▰▰▰▱▱ 42.0%` con el label rellenado a `label_w` celdas.
fn meter_line(label: &str, label_w: usize, pct: f64, width: u16, ctx: &Ctx) -> Line<'static> {
    let label = format!("{} ", pad_cells(label, label_w));
    let meter_w = width.saturating_sub(label_w as u16 + 1);
    let mut spans = vec![Span::styled(label, ctx.theme.label_style())];
    spans.extend(
        SegmentMeter::new(pct / 100.0)
            .readout(format!("{pct:.1}%"))
            .line(meter_w, ctx)
            .spans,
    );
    Line::from(spans)
}

/// Contenedor con lámpara: ACTIVO si está sano o arriba, PRECAUCIÓN si no.
pub(crate) fn container_line(
    c: &DockerContainerInfo,
    name_cells: usize,
    ctx: &Ctx,
) -> Line<'static> {
    let t = ctx.theme;
    let ok = c.is_healthy || c.status.to_lowercase().starts_with("up");
    let mut spans = StatusLamp::new(if ok {
        LampState::Active
    } else {
        LampState::Caution
    })
    .spans(ctx);
    spans.push(Span::styled(
        format!(" {}", truncate_cells(&c.name, name_cells)),
        Style::default().fg(t.ink).add_modifier(Modifier::BOLD),
    ));
    spans.push(Span::styled(
        format!("  {}", c.status),
        Style::default().fg(t.ink_dim),
    ));
    Line::from(spans)
}

fn render_node_card(f: &mut Frame, area: Rect, node: &NodeSummary, ctx: &Ctx) {
    let t = ctx.theme;
    let i18n = ctx.i18n;
    let code = format!("NOD.{}", pad_num(node.tab as u64, 2));
    let inner = HudFrame::new(node.name)
        .jp("節点")
        .code(&code)
        .ruler(area.height >= FIXED_ROWS + SPARK_HEIGHT + 3)
        .render_frame(f, area, ctx);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    // Fila 0: lámpara + LOCAL/REMOTO + ping y antigüedad (remotos)
    let mut status = node_lamp(node.online).spans(ctx);
    status.push(gap());
    if node.local {
        status.push(Span::styled(i18n.hud_tag_local(), t.signal_style()));
    } else {
        status.push(Span::styled(
            i18n.hud_tag_remote(),
            Style::default().fg(t.data).add_modifier(Modifier::BOLD),
        ));
        if node.online {
            status.push(gap());
            status.extend(ping_spans(node.latency_ms, ctx));
        }
    }
    // La antigüedad va en la fila 0 si entra; si no, al final de la fila 4
    let mut age = (!node.local).then(|| age_span(node.age_secs, node.online, node.interval, ctx));
    if let Some(a) = age.take_if(|a| {
        line_cells(&status) + 2 + cell_width(&a.content) <= inner.width as usize
            || node.system.is_none()
    }) {
        status.push(gap());
        status.push(a);
    }
    // Aviso discreto (versión distinta) en la fila 0 solo si entra
    if let Some(n) = node.note.as_deref().filter(|_| node.online) {
        if line_cells(&status) + 2 + cell_width(n) <= inner.width as usize {
            status.push(gap());
            status.push(Span::styled(n.to_string(), Style::default().fg(t.caution)));
        }
    }
    if let Some(r) = row(inner, 0) {
        f.render_widget(Paragraph::new(Line::from(status)), r);
    }

    let Some(sys) = node.system else {
        // Caído o sin datos: el motivo en `alert`
        if inner.height > 2 {
            let mut msg = node.error.unwrap_or_else(|| i18n.no_response()).to_string();
            if let Some(n) = node.note.as_deref().filter(|_| !node.online) {
                msg = format!("{msg} · {n}");
            }
            let msg = msg.as_str();
            let style = if node.online {
                t.stale_style()
            } else {
                Style::default().fg(t.alert)
            };
            let body = Rect {
                y: inner.y + 2,
                height: inner.height - 2,
                ..inner
            };
            f.render_widget(
                Paragraph::new(Span::styled(msg.to_string(), style)).wrap(Wrap { trim: true }),
                body,
            );
        }
        return;
    };

    // Filas 1-3: medidores con el label alineado
    let disk_label = node
        .disk
        .map(|(mount, _)| format!("DSK {}", truncate_cells(mount, 10)))
        .unwrap_or_else(|| "DSK".to_string());
    let label_w = cell_width(&disk_label).max(3);
    let meters = [
        Some(meter_line(
            "CPU",
            label_w,
            sys.cpu_global_usage as f64,
            inner.width,
            ctx,
        )),
        Some(meter_line(
            "RAM",
            label_w,
            sys.ram_used_percent as f64,
            inner.width,
            ctx,
        )),
        node.disk
            .map(|(_, used)| meter_line(&disk_label, label_w, used, inner.width, ctx)),
    ];
    for (i, line) in meters.into_iter().enumerate() {
        let Some(r) = row(inner, 1 + i as u16) else {
            break;
        };
        let line = line.unwrap_or_else(|| {
            Line::from(vec![
                Span::styled(format!("{} ", pad_cells("DSK", label_w)), t.label_style()),
                Span::styled(i18n.label_no_data(), t.stale_style()),
            ])
        });
        f.render_widget(Paragraph::new(line), r);
    }

    // Fila 4: uptime y contenedores activos
    let mut info = Readout::new(i18n.hud_uptime_label(), sys.format_uptime()).spans(ctx);
    if sys.docker_active {
        info.push(gap());
        info.extend(
            Readout::new(
                i18n.hud_label_containers(),
                sys.docker_running_count.to_string(),
            )
            .spans(ctx),
        );
    }
    if let Some(r) = row(inner, 4) {
        f.render_widget(Paragraph::new(Line::from(info)), r);
    }
    // Fila 5 (solo si la antigüedad no entró en la fila 0)
    let fixed = FIXED_ROWS + u16::from(age.is_some());
    if let (Some(a), Some(r)) = (age, row(inner, FIXED_ROWS)) {
        f.render_widget(Paragraph::new(Line::from(a)), r);
    }

    // Sparkline de CPU: `signal` lo local, `data` lo remoto
    let rest = inner.height.saturating_sub(fixed);
    let spark_h = SPARK_HEIGHT.min(rest);
    if let Some(h) = node.history.filter(|_| spark_h > 0) {
        let spark = Rect {
            y: inner.y + fixed,
            height: spark_h,
            ..inner
        };
        let data = h.tail_u64(spark.width as usize, 10.0);
        f.render_widget(
            Sparkline::default()
                .data(&data)
                .max(1000)
                .style(Style::default().fg(if node.local { t.signal } else { t.data })),
            spark,
        );
    }

    // Con alto de sobra: contenedores en el pozo
    let well_h = rest - spark_h;
    if well_h > 1 && !sys.docker_containers.is_empty() {
        let well = Rect {
            y: inner.y + fixed + spark_h,
            height: well_h,
            ..inner
        };
        fill_well(f, well, ctx);
        let name_cells = (inner.width as usize / 2).max(4);
        let mut lines = vec![Line::from(Span::styled(
            i18n.hud_label_containers(),
            t.label_style(),
        ))];
        lines.extend(
            sys.docker_containers
                .iter()
                .take(well_h as usize - 1)
                .map(|c| container_line(c, name_cells, ctx)),
        );
        f.render_widget(Paragraph::new(lines), well);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::components::system_card::tests::{render_buf, row_text, screen, Fx};
    use crate::ui::views::dashboard_view::tests::{app, dump, find_cells, SIZES, TINY};
    use ratatui::buffer::Buffer;

    fn grid(app: &App, w: u16, h: u16) -> Buffer {
        let fx = Fx::new();
        let ctx = fx.ctx(false);
        render_buf(w, h, |f| render_nodes_view(f, f.area(), app, &ctx))
    }

    #[test]
    fn every_node_has_frame_code_lamp_and_tag() {
        let app = app();
        for (w, h) in SIZES {
            let s = screen(&grid(&app, w, h));
            assert!(
                s.contains("NODO1-SERVER") && s.contains("NOD.01"),
                "{w}x{h}\n{s}"
            );
            assert!(
                s.contains("NODO3 SERVER") && s.contains("NOD.02"),
                "{w}x{h}\n{s}"
            );
            assert!(s.contains("EN LÍNEA") && s.contains("LOCAL") && s.contains("REMOTO"));
            assert!(s.contains("▰"), "medidores en {w}x{h}");
        }
        let s = screen(&grid(&app, 120, 40));
        assert!(s.contains("PING 0003 ms"), "{s}");
        assert!(s.contains("UPTIME") && s.contains("DSK /"));
        assert!(s.contains("CONTENEDORES") && s.contains("ACTIVO web"));
        assert!(s.contains("PRECAUCIÓN db"));
    }

    #[test]
    fn local_tag_and_spark_in_signal_remote_in_data() {
        let fx = Fx::new();
        let app = app();
        let buf = grid(&app, 120, 40);
        let (x, y) = find_cells(&buf, "LOCAL", 2).unwrap();
        assert_eq!(buf[(x, y)].fg, fx.theme.signal);
        let (x, y) = find_cells(&buf, "REMOTO", 2).unwrap();
        assert_eq!(buf[(x, y)].fg, fx.theme.data);
        // Sparklines: alguna celda de barra en signal (columna local) y en data
        let bars = |color| {
            (0..40).any(|y| {
                (0..120).any(|x| {
                    let c = &buf[(x, y)];
                    "▁▂▃▄▅▆▇█".contains(c.symbol()) && c.fg == color
                })
            })
        };
        assert!(bars(fx.theme.signal) && bars(fx.theme.data));
    }

    #[test]
    fn offline_node_shows_fault_lamp_error_and_stale_age() {
        let fx = Fx::new();
        let app = app();
        let buf = grid(&app, 120, 40);
        let s = screen(&buf);
        assert!(s.contains("NODO4 CLOUD") && s.contains("NOD.03"));
        assert!(s.contains("FALLO"), "{s}");
        assert!(s.contains("HTTP 401") && s.contains("visto hace 5 min"));
        let (x, y) = find_cells(&buf, "Token", 2).unwrap();
        assert_eq!(buf[(x, y)].fg, fx.theme.alert);
        let (x, y) = find_cells(&buf, "visto hace 5", 2).unwrap();
        assert_eq!(buf[(x, y)].fg, fx.theme.ink_dim);
        assert!(
            buf[(x, y)].modifier.contains(Modifier::ITALIC),
            "dato viejo"
        );
    }

    #[test]
    fn node_age_uses_collector_interval() {
        let s = Duration::from_secs;
        // Sin intervalo: el umbral fijo de antes (obsoleto pasados 30 s)
        assert_eq!(node_freshness(30, None), Freshness::Fresh);
        assert_eq!(node_freshness(31, None), Freshness::Stale(31));
        assert_eq!(node_freshness(-3, None), Freshness::Fresh);
        // Intervalo 5 s: retrasado pasados 9 s, obsoleto pasados 20 s
        assert_eq!(node_freshness(9, Some(s(5))), Freshness::Fresh);
        assert_eq!(node_freshness(12, Some(s(5))), Freshness::Delayed(12));
        assert_eq!(node_freshness(25, Some(s(5))), Freshness::Stale(25));
        // Intervalo 60 s: 45 s es normal (antes salía viejo)
        assert_eq!(node_freshness(45, Some(s(60))), Freshness::Fresh);
        assert_eq!(node_freshness(200, Some(s(60))), Freshness::Stale(200));

        let fx = Fx::new();
        let ctx = fx.ctx(false);
        let t = &fx.theme;
        let fg = |age, online, iv| age_span(Some(age), online, iv, &ctx).style.fg;
        assert_eq!(fg(3, true, Some(s(5))), Some(t.ink_dim));
        assert_eq!(fg(12, true, Some(s(5))), Some(t.caution));
        assert_eq!(fg(25, true, Some(s(5))), t.stale_style().fg);
        assert_eq!(fg(25, true, None), Some(t.ink_dim));
        assert_eq!(fg(31, true, None), t.stale_style().fg);
        // Caído: siempre viejo
        assert_eq!(fg(1, false, Some(s(5))), t.stale_style().fg);
    }

    #[test]
    fn grid_age_follows_configured_node_interval() {
        let fx = Fx::new();
        let mut app = app();
        let idx = app.remote_nodes.iter().position(|n| n.is_online).unwrap();
        app.remote_nodes[idx].last_seen = Some(Local::now() - chrono::Duration::seconds(12));
        // Intervalo 5 s: 12 s es retrasado (caution)
        app.config.remote_nodes.update_interval_sec = 5;
        let buf = grid(&app, 120, 40);
        let (x, y) = find_cells(&buf, "visto hace 12", 2).unwrap();
        assert_eq!(buf[(x, y)].fg, fx.theme.caution);
        // Intervalo 60 s: los mismos 12 s son normales
        app.config.remote_nodes.update_interval_sec = 60;
        let buf = grid(&app, 120, 40);
        let (x, y) = find_cells(&buf, "visto hace 12", 2).unwrap();
        assert_eq!(buf[(x, y)].fg, fx.theme.ink_dim);
    }

    #[test]
    fn frames_do_not_touch_from_120() {
        let app = app();
        let buf = grid(&app, 120, 40);
        for y in 2..40 {
            let r = row_text(&buf, y);
            assert!(!r.contains("││") && !r.contains("┃┃"), "y={y}: {r}");
        }
    }

    #[test]
    fn no_panic_on_tiny_areas_without_nodes_or_data() {
        let fx = Fx::new();
        let ctx = fx.ctx(true);
        let mut app = app();
        let check = |app: &App| {
            for (w, h) in TINY.into_iter().chain(SIZES) {
                render_buf(w.max(1), h.max(1), |f| {
                    render_nodes_view(f, Rect::new(0, 0, w, h), app, &ctx);
                    render_nodes_grid(f, Rect::new(0, 0, w, h), app, &ctx);
                });
            }
        };
        check(&app);
        // Nodo en línea pero sin datos todavía
        app.remote_nodes[0].system = None;
        app.remote_nodes[0].disks.clear();
        app.remote_cpu_history.clear();
        check(&app);
        let s = screen(&grid(&app, 120, 40));
        assert!(s.contains("NODO3 SERVER"));
        // Sin nodos remotos y sin datos locales
        app.remote_nodes.clear();
        app.system = Default::default();
        app.disks.clear();
        check(&app);
    }

    #[test]
    fn dump_nodes_120x40() {
        println!("{}", dump(&grid(&app(), 120, 40), 14));
    }
}
