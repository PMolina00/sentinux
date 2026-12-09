use crate::app::App;
use crate::events::CollectorKind;
use crate::ui::components::addons_card::render_addons_card_ctx;
use crate::ui::components::calendar_card::render_calendar_card_ctx;
use crate::ui::components::freshness;
use crate::ui::components::network_card::render_network_card_ctx;
use crate::ui::components::remote_nodes_card::render_remote_nodes_card_ctx;
use crate::ui::components::storage_card::render_storage_card_ctx;
use crate::ui::components::system_card::{render_system_card_hist, SystemHistory};
use crate::ui::components::weather_card::render_weather_card_ctx;
use crate::ui::components::{render_alerts_banner, render_header, render_trends_card};
use crate::ui::widgets::cell_width;
use crate::ui::{is_compact, Ctx, WIDE_MIN_WIDTH};
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::Frame;

/// Width from which columns are separated by one background cell
/// (so frames do not touch as `││`).
pub(crate) const COLUMN_GAP_MIN_WIDTH: u16 = 120;

/// Horizontal gap between columns for a given width.
pub(crate) fn column_gap(width: u16) -> u16 {
    u16::from(width >= COLUMN_GAP_MIN_WIDTH)
}

/// Local dashboard: header, alerts and cards in 1, 2 or 3 columns.
pub fn render_dashboard(f: &mut Frame, area: Rect, app: &App, ctx: &Ctx) {
    let has_alerts = !app.alert_manager.is_empty();

    let main_constraints = if has_alerts {
        vec![
            Constraint::Length(2), // Header
            Constraint::Length(3), // Alerts banner
            Constraint::Min(10),   // Main content
        ]
    } else {
        vec![
            Constraint::Length(2), // Header
            Constraint::Min(10),   // Main content
        ]
    };

    let main_chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints(main_constraints)
        .split(area);

    let mut content_idx = 1;
    render_header(f, main_chunks[0], app, ctx.theme, ctx.icons, ctx.i18n);

    if has_alerts {
        render_alerts_banner(
            f,
            main_chunks[1],
            &app.alert_manager.active_alerts,
            ctx.theme,
            ctx.icons,
            ctx.i18n,
            ctx.border,
        );
        content_idx = 2;
    }

    let content = main_chunks[content_idx];
    if is_compact(area) {
        render_compact(f, content, app, ctx);
    } else if area.width >= WIDE_MIN_WIDTH {
        render_wide(f, content, app, ctx);
    } else {
        render_two_columns(f, content, app, ctx);
    }
}

/// Marks a frame already drawn by a card as active (work focus): corners and
/// label in `signal`, like `HudFrame::active(true)`. The `_ctx` cards do not
/// take the flag, so it is repainted on top.
pub(crate) fn mark_active(f: &mut Frame, area: Rect, label: &str, ctx: &Ctx) {
    let area = area.intersection(f.area());
    if area.width < 3 || area.height < 3 {
        return;
    }
    let style = ctx.theme.frame_style(true);
    let (l, r, top, bottom) = (area.left(), area.right() - 1, area.top(), area.bottom() - 1);
    let mut cells = vec![
        (l, top),
        (l + 1, top),
        (r - 1, top),
        (r, top),
        (l, bottom),
        (l + 1, bottom),
        (r - 1, bottom),
        (r, bottom),
    ];
    if top + 1 < bottom {
        cells.push((l, top + 1));
        cells.push((r, top + 1));
    }
    // Label ` SYSTEM ` from x+2, clipped to the header width
    let label_w = (cell_width(label) as u16 + 2).min(area.width.saturating_sub(4));
    cells.extend((0..label_w).map(|i| (l + 2 + i, top)));
    let buf = f.buffer_mut();
    for pos in cells {
        if let Some(cell) = buf.cell_mut(pos) {
            cell.set_style(style);
        }
    }
}

/// SYSTEM card, the work focus of the local dashboard.
fn render_focused_system(f: &mut Frame, area: Rect, app: &App, ctx: &Ctx) {
    let history = SystemHistory {
        cpu: Some(&app.cpu_history),
        ram: Some(&app.ram_history),
    };
    render_system_card_hist(f, area, &app.system, history, ctx);
    mark_active(f, area, ctx.i18n.hud_label_system(), ctx);
    fresh(f, area, app, ctx, CollectorKind::System, "SYS.01");
}

/// Freshness marker (late/stale/no data) on a card border.
fn fresh(f: &mut Frame, area: Rect, app: &App, ctx: &Ctx, kind: CollectorKind, code: &str) {
    freshness::overlay(f.buffer_mut(), area, code, freshness::of(app, kind), ctx);
}

/// Minimum height of the nodes mini-card: 2 rows per node + borders
fn remote_card_min(app: &App) -> u16 {
    app.remote_nodes.len() as u16 * 2 + 2
}

/// 80x24 and similar: essentials only, in one column
fn render_compact(f: &mut Frame, area: Rect, app: &App, ctx: &Ctx) {
    let mut constraints = vec![Constraint::Min(7), Constraint::Length(6)];
    if !app.remote_nodes.is_empty() {
        constraints.push(Constraint::Length(remote_card_min(app)));
    }
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints(constraints)
        .split(area);
    render_focused_system(f, rows[0], app, ctx);
    render_storage_card_ctx(f, rows[1], &app.disks, ctx);
    fresh(f, rows[1], app, ctx, CollectorKind::Disks, "STO");
    if !app.remote_nodes.is_empty() {
        render_remote_nodes_card_ctx(f, rows[2], &app.remote_nodes, ctx);
        fresh(f, rows[2], app, ctx, CollectorKind::RemoteNodes, "NOD");
    }
}

/// Hardware column: system, storage and addons (if any)
fn render_hardware_column(f: &mut Frame, area: Rect, app: &App, ctx: &Ctx) {
    let has_addons = !app.addons_data.is_empty();
    let constraints = if has_addons {
        vec![
            Constraint::Percentage(46), // System/Docker
            Constraint::Percentage(32), // Storage
            Constraint::Percentage(22), // External addons
        ]
    } else {
        vec![
            Constraint::Percentage(55), // System/Docker
            Constraint::Percentage(45), // Storage
        ]
    };
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints(constraints)
        .split(area);
    render_focused_system(f, chunks[0], app, ctx);
    render_storage_card_ctx(f, chunks[1], &app.disks, ctx);
    fresh(f, chunks[1], app, ctx, CollectorKind::Disks, "STO");
    if has_addons {
        render_addons_card_ctx(f, chunks[2], &app.addons_data, ctx);
        fresh(f, chunks[2], app, ctx, CollectorKind::Addons, "ADD");
    }
}

/// Medium screens: hardware on the left; network, trends (if tall enough),
/// nodes, weather and calendar on the right
fn render_two_columns(f: &mut Frame, area: Rect, app: &App, ctx: &Ctx) {
    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(52), Constraint::Percentage(48)])
        .spacing(column_gap(area.width))
        .split(area);
    render_hardware_column(f, columns[0], app, ctx);

    let show_trends = area.height >= 40;
    let mut constraints = vec![Constraint::Percentage(if show_trends { 22 } else { 28 })];
    if show_trends {
        constraints.push(Constraint::Length(10));
    }
    if !app.remote_nodes.is_empty() {
        constraints.push(Constraint::Min(remote_card_min(app)));
    }
    // The weather card is only laid out when weather is enabled (off by default).
    let show_weather = app.config.weather.enabled;
    if show_weather {
        constraints.push(Constraint::Percentage(24)); // Weather
    }
    constraints.push(Constraint::Percentage(if show_weather { 18 } else { 30 })); // Calendar
    let right = Layout::default()
        .direction(Direction::Vertical)
        .constraints(constraints)
        .split(columns[1]);

    let mut i = 0;
    render_network_card_ctx(f, right[i], &app.network, ctx);
    fresh(f, right[i], app, ctx, CollectorKind::Network, "NET");
    i += 1;
    if show_trends {
        render_trends_card(f, right[i], app, ctx);
        fresh(f, right[i], app, ctx, CollectorKind::System, "TLM");
        i += 1;
    }
    if !app.remote_nodes.is_empty() {
        render_remote_nodes_card_ctx(f, right[i], &app.remote_nodes, ctx);
        fresh(f, right[i], app, ctx, CollectorKind::RemoteNodes, "NOD");
        i += 1;
    }
    if show_weather {
        render_weather_card_ctx(f, right[i], &app.weather, ctx);
        fresh(f, right[i], app, ctx, CollectorKind::Weather, "WX");
        i += 1;
    }
    render_calendar_card_ctx(f, right[i], &app.calendar, ctx);
    fresh(f, right[i], app, ctx, CollectorKind::Calendar, "CAL");
}

/// Wide screens (e.g. a 227x54 panel): three columns
fn render_wide(f: &mut Frame, area: Rect, app: &App, ctx: &Ctx) {
    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(36),
            Constraint::Percentage(34),
            Constraint::Percentage(30),
        ])
        .spacing(column_gap(area.width))
        .split(area);
    render_hardware_column(f, columns[0], app, ctx);

    // Centre: network, trends and remote nodes
    let mut constraints = vec![Constraint::Percentage(30), Constraint::Min(10)];
    if !app.remote_nodes.is_empty() {
        constraints.push(Constraint::Length(
            (app.remote_nodes.len() as u16 * 3 + 3).max(remote_card_min(app)),
        ));
    }
    let middle = Layout::default()
        .direction(Direction::Vertical)
        .constraints(constraints)
        .split(columns[1]);
    render_network_card_ctx(f, middle[0], &app.network, ctx);
    fresh(f, middle[0], app, ctx, CollectorKind::Network, "NET");
    render_trends_card(f, middle[1], app, ctx);
    fresh(f, middle[1], app, ctx, CollectorKind::System, "TLM");
    if !app.remote_nodes.is_empty() {
        render_remote_nodes_card_ctx(f, middle[2], &app.remote_nodes, ctx);
        fresh(f, middle[2], app, ctx, CollectorKind::RemoteNodes, "NOD");
    }

    // Right: weather (only when enabled) and calendar
    if app.config.weather.enabled {
        let right = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Percentage(55), Constraint::Percentage(45)])
            .split(columns[2]);
        render_weather_card_ctx(f, right[0], &app.weather, ctx);
        fresh(f, right[0], app, ctx, CollectorKind::Weather, "WX");
        render_calendar_card_ctx(f, right[1], &app.calendar, ctx);
        fresh(f, right[1], app, ctx, CollectorKind::Calendar, "CAL");
    } else {
        render_calendar_card_ctx(f, columns[2], &app.calendar, ctx);
        fresh(f, columns[2], app, ctx, CollectorKind::Calendar, "CAL");
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::app::App;
    use crate::config::{AppConfig, RemoteServerConfig};
    use crate::models::{
        DiskMetrics, DockerContainerInfo, ProcessInfo, RemoteNodeMetrics, SystemMetrics,
    };
    use crate::ui::components::system_card::tests::{render_buf, row_text, screen, Fx};
    use chrono::Local;
    use ratatui::buffer::Buffer;

    pub(crate) const SIZES: [(u16, u16); 3] = [(80, 24), (120, 40), (227, 54)];
    pub(crate) const TINY: [(u16, u16); 6] = [(0, 0), (1, 1), (20, 1), (20, 3), (20, 24), (3, 20)];
    pub(crate) const CJK: &str = "数据库服务进程名称很长很长";

    pub(crate) fn system(host: &str) -> SystemMetrics {
        SystemMetrics {
            hostname: host.into(),
            cpu_global_usage: 42.0,
            ram_used_percent: 61.0,
            ram_total_bytes: 3 << 30,
            ram_used_bytes: 2 << 30,
            uptime_seconds: 90_000,
            docker_active: true,
            docker_running_count: 2,
            docker_containers: vec![
                DockerContainerInfo {
                    name: "web".into(),
                    compose_project: String::new(),
                    status: "Up 3 hours".into(),
                    is_healthy: true,
                },
                DockerContainerInfo {
                    name: "db".into(),
                    compose_project: String::new(),
                    status: "Restarting (1)".into(),
                    is_healthy: false,
                },
            ],
            top_processes: [(11, CJK), (22, "sshd"), (33, "nginx-worker-process-pool")]
                .into_iter()
                .map(|(pid, name)| ProcessInfo {
                    pid,
                    name: name.into(),
                    cpu_usage: if pid == 11 { 55.0 } else { 2.5 },
                    memory_bytes: 10 << 20,
                })
                .collect(),
            ..Default::default()
        }
    }

    pub(crate) fn disk() -> DiskMetrics {
        DiskMetrics {
            label: "OS".into(),
            mount_point: "/".into(),
            total_bytes: 100 << 30,
            used_bytes: 43 << 30,
            free_bytes: 57 << 30,
            used_percent: 43.0,
            is_network: false,
            is_accessible: true,
            temperature_celsius: None,
            status_text: "OK".into(),
        }
    }

    /// App with local nodo1, nodo3 online and nodo4 down (HTTP 401).
    pub(crate) fn app() -> App {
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
                address: "http://10.0.0.3:9095".into(),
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
        let mut app = App::new(config);
        app.system = system("nodo1-server");
        app.disks = vec![disk()];
        let mut nodo3 = RemoteNodeMetrics::new_offline(
            "nodo3-server".into(),
            "Nodo3 Server".into(),
            "http://10.0.0.3:9095".into(),
            true,
        );
        nodo3.is_online = true;
        nodo3.latency_ms = Some(3.2);
        nodo3.last_seen = Some(Local::now());
        nodo3.error_message = None;
        nodo3.system = Some(system("nodo3-server"));
        nodo3.disks = vec![disk()];
        let mut nodo4 = RemoteNodeMetrics::new_offline(
            "nodo4-server".into(),
            "Nodo4 Cloud".into(),
            "http://10.0.0.4:9095".into(),
            true,
        );
        nodo4.error_message = Some("Invalid or missing token (HTTP 401)".into());
        nodo4.last_seen = Some(Local::now() - chrono::Duration::minutes(5));
        app.remote_nodes = vec![nodo3, nodo4];
        for _ in 0..30 {
            app.record_system_sample();
            app.record_remote_samples();
        }
        app
    }

    /// First (x, y) from row `from_y` where the cells spell `word`
    /// (single-cell ASCII/Latin characters only).
    pub(crate) fn find_cells(buf: &Buffer, word: &str, from_y: u16) -> Option<(u16, u16)> {
        let n = word.chars().count() as u16;
        let (w, h) = (buf.area.width, buf.area.height);
        (from_y..h).find_map(|y| {
            (0..w.saturating_sub(n.saturating_sub(1))).find_map(|x| {
                let s: String = (x..x + n).map(|x| buf[(x, y)].symbol()).collect();
                (s == word).then_some((x, y))
            })
        })
    }

    /// Dump of the first `rows` rows (for inspection: `cargo test -- --nocapture`).
    pub(crate) fn dump(buf: &Buffer, rows: u16) -> String {
        (0..rows.min(buf.area.height))
            .map(|y| row_text(buf, y))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn dashboard(app: &App, w: u16, h: u16) -> Buffer {
        let fx = Fx::new();
        let ctx = fx.ctx(false);
        render_buf(w, h, |f| render_dashboard(f, f.area(), app, &ctx))
    }

    #[test]
    fn renders_all_layouts_with_hud_cards() {
        let mut app = app();
        app.config.weather.enabled = true;
        for (w, h) in SIZES {
            let s = screen(&dashboard(&app, w, h));
            assert!(
                s.contains("SISTEMA") && s.contains("SYS.01"),
                "{w}x{h}\n{s}"
            );
            assert!(s.contains("STO"), "{w}x{h}");
            assert!(s.contains("Nodo3 Server"), "{w}x{h}\n{s}");
            if w >= 100 {
                assert!(s.contains("NET") && s.contains("WX"), "{w}x{h}\n{s}");
            }
        }
        let wide = screen(&dashboard(&app, 227, 54));
        assert!(wide.contains("TLM") && wide.contains("Nodo4 Cloud"));
    }

    #[test]
    fn weather_card_is_hidden_when_weather_is_disabled() {
        let mut app = app();
        assert!(!app.config.weather.enabled, "weather is off by default");
        for (w, h) in [(120, 40), (227, 54)] {
            let s = screen(&dashboard(&app, w, h));
            assert!(!s.contains("WX"), "{w}x{h}\n{s}");
            assert!(
                s.contains("CAL"),
                "{w}x{h}: the calendar takes the space\n{s}"
            );
        }
        app.config.weather.enabled = true;
        for (w, h) in [(120, 40), (227, 54)] {
            let s = screen(&dashboard(&app, w, h));
            assert!(s.contains("WX") && s.contains("CAL"), "{w}x{h}\n{s}");
        }
    }

    #[test]
    fn only_the_system_card_is_active() {
        let fx = Fx::new();
        let app = app();
        for (w, h) in SIZES {
            let buf = dashboard(&app, w, h);
            let mut active = 0;
            for y in 0..h {
                for x in 0..w {
                    let c = &buf[(x, y)];
                    if c.symbol() == "┏" && c.fg == fx.theme.signal {
                        active += 1;
                    }
                }
            }
            assert_eq!(active, 1, "exactly one active frame at {w}x{h}");
        }
    }

    #[test]
    fn columns_do_not_touch_from_120() {
        let app = app();
        for (w, h) in [(120, 40), (227, 54)] {
            let buf = dashboard(&app, w, h);
            // Content rows: no touching `││` or `┛┗`
            for y in 4..h - 1 {
                let r = row_text(&buf, y);
                assert!(!r.contains("││") && !r.contains("┃┃"), "{w}x{h} y={y}: {r}");
                assert!(!r.contains("┐┌") && !r.contains("┓┏"), "{w}x{h} y={y}: {r}");
            }
        }
        assert_eq!(column_gap(119), 0);
        assert_eq!(column_gap(120), 1);
    }

    #[test]
    fn tiny_areas_do_not_panic() {
        let fx = Fx::new();
        let ctx = fx.ctx(true);
        let mut app = app();
        for (w, h) in TINY {
            render_buf(w.max(1), h.max(1), |f| {
                render_dashboard(f, Rect::new(0, 0, w, h), &app, &ctx)
            });
        }
        app.remote_nodes.clear();
        app.system = SystemMetrics::default();
        for (w, h) in TINY.into_iter().chain(SIZES) {
            render_buf(w.max(1), h.max(1), |f| {
                render_dashboard(f, Rect::new(0, 0, w, h), &app, &ctx)
            });
        }
    }

    #[test]
    fn dump_dashboard_120x40() {
        println!("{}", dump(&dashboard(&app(), 120, 40), 14));
    }

    #[test]
    fn freshness_marks_on_cards() {
        use crate::events::CollectorKind;
        use std::time::{Duration, Instant};
        let mut app = app();
        // Startup: no collector has delivered yet
        let s = screen(&dashboard(&app, 120, 40));
        assert!(
            s.contains("SIN DATOS ─ SYS.01") && s.contains("SIN DATOS ─ NET"),
            "{s}"
        );
        // All fresh: nothing is marked
        app.data_at = [Some(Instant::now()); CollectorKind::COUNT];
        let s = screen(&dashboard(&app, 120, 40));
        assert!(
            !s.contains("SIN DATOS") && !s.contains("OBSOLETO") && !s.contains("RETRASADO"),
            "{s}"
        );
        // Network 40 s without data (1 s interval): stale, content in `stale`
        if let Some(old) = Instant::now().checked_sub(Duration::from_secs(40)) {
            app.data_at[CollectorKind::Network.index()] = Some(old);
            let buf = dashboard(&app, 120, 40);
            let s = screen(&buf);
            assert!(s.contains("OBSOLETO 40 s ─ NET"), "{s}");
            let (x, y) = find_cells(&buf, "RX", 3).unwrap();
            assert_eq!(buf[(x, y)].fg, Fx::new().theme.stale);
        }
    }
}
