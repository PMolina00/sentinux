use crate::app::App;
use crate::events::CollectorKind;
use crate::models::{RemoteNodeMetrics, SystemMetrics};
use crate::ui::components::render_header;
use crate::ui::components::storage_card::render_storage_card_ctx;
use crate::ui::components::system_card::{
    fill_well, gap, level_tone, pad_cells, render_system_card_ctx, row,
};
use crate::ui::views::dashboard_view::{column_gap, mark_active};
use crate::ui::views::nodes_view::{age_span, container_line, node_lamp, ping_spans};
use crate::ui::widgets::{kbd, pad_num, truncate_cells, HudFrame, Readout};
use crate::ui::Ctx;
use chrono::Local;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};
use ratatui::Frame;
use std::time::Duration;

/// Celdas visuales del nombre de proceso (con `…` si se corta)
const PROC_NAME_CELLS: usize = 22;
/// Ancho de la columna de nombre (nombre + separación)
const PROC_NAME_COL: usize = 24;
/// Procesos que se listan como máximo
const PROC_MAX: usize = 12;

/// Pestaña de un nodo remoto: cabecera, barra de estado del nodo y el mismo
/// lenguaje de tarjetas que el dashboard local.
pub fn render_remote_node_view(
    f: &mut Frame,
    area: Rect,
    app: &App,
    node: &RemoteNodeMetrics,
    ctx: &Ctx,
) {
    let area = area.intersection(f.area());
    if area.width == 0 || area.height == 0 {
        return;
    }
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2), // Header con pestañas
            Constraint::Length(2), // Estado del nodo + regla
            Constraint::Min(1),    // Contenido detallado
        ])
        .split(area);

    render_header(f, chunks[0], app, ctx.theme, ctx.icons, ctx.i18n);
    let interval = app.data_age(CollectorKind::RemoteNodes).1;
    render_status_bar(f, chunks[1], node, Some(interval), ctx);

    let tab = app
        .remote_nodes
        .iter()
        .position(|n| n.id == node.id)
        .map_or(2, |i| i + 2);
    let code = format!("NOD.{}", pad_num(tab as u64, 2));

    match node.system.as_ref().filter(|_| node.is_online) {
        Some(sys) => render_online(f, chunks[2], node, sys, ctx),
        None => render_offline(f, chunks[2], node, &code, ctx),
    }
}

/// `● EN LÍNEA NODO3 SERVER  REMOTO  HOST …  PING 0003 ms  UPTIME …  visto hace …`
/// y debajo una regla `┄┄┊`.
fn render_status_bar(
    f: &mut Frame,
    area: Rect,
    node: &RemoteNodeMetrics,
    interval: Option<Duration>,
    ctx: &Ctx,
) {
    let t = ctx.theme;
    let i18n = ctx.i18n;
    if ctx.paint_bg && area.width > 0 && area.height > 0 {
        f.buffer_mut().set_style(area, Style::default().bg(t.panel));
    }
    let mut spans = vec![Span::raw(" ")];
    spans.extend(node_lamp(node.is_online).spans(ctx));
    spans.push(Span::styled(
        format!(" {}", node.name.to_uppercase()),
        Style::default().fg(t.ink).add_modifier(Modifier::BOLD),
    ));
    spans.push(gap());
    spans.push(Span::styled(
        i18n.hud_tag_remote(),
        Style::default().fg(t.data).add_modifier(Modifier::BOLD),
    ));
    spans.push(gap());
    spans.extend(Readout::new(i18n.label_host(), node.hostname().to_string()).spans(ctx));
    if node.is_online {
        spans.push(gap());
        spans.extend(ping_spans(node.latency_ms, ctx));
        spans.push(gap());
        spans.extend(Readout::new(i18n.hud_uptime_label(), node.uptime_formatted()).spans(ctx));
    }
    spans.push(gap());
    let age = node.last_seen.map(|t| (Local::now() - t).num_seconds());
    spans.push(age_span(age, node.is_online, interval, ctx));
    spans.push(gap());
    spans.push(Span::styled(
        node.address.clone(),
        Style::default().fg(t.ink_dim),
    ));
    if let Some(r) = row(area, 0) {
        f.render_widget(Paragraph::new(Line::from(spans)), r);
    }
    if let Some(r) = row(area, 1) {
        let (dash, mark) = if ctx.ascii {
            ("-", "+")
        } else {
            ("┄", "┊")
        };
        let ruler: String = (0..r.width)
            .map(|i| if i % 8 == 7 { mark } else { dash })
            .collect();
        f.render_widget(
            Paragraph::new(Span::styled(ruler, Style::default().fg(t.tick))),
            r,
        );
    }
}

/// Nodo caído (o en línea sin datos todavía): lámpara FALLO y el motivo en `alert`.
fn render_offline(f: &mut Frame, area: Rect, node: &RemoteNodeMetrics, code: &str, ctx: &Ctx) {
    let t = ctx.theme;
    let i18n = ctx.i18n;
    let inner = HudFrame::new(&node.name)
        .jp("節点")
        .code(code)
        .render_frame(f, area, ctx);
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    let muted = Style::default().fg(t.ink_muted);

    let mut lines = Vec::new();
    if node.is_online {
        // En línea pero todavía sin métricas
        let mut l = node_lamp(true).spans(ctx);
        l.push(gap());
        l.push(Span::styled(i18n.label_no_data(), t.stale_style()));
        lines.push(Line::from(l));
    } else {
        let mut l = node_lamp(false).spans(ctx);
        l.push(gap());
        l.push(Span::styled(
            i18n.remote_offline_title(),
            Style::default().fg(t.alert).add_modifier(Modifier::BOLD),
        ));
        lines.push(Line::from(l));
        lines.push(Line::from(""));
        let mut addr = Readout::new(i18n.label_address(), node.address.clone()).spans(ctx);
        addr.insert(0, Span::raw("  "));
        lines.push(Line::from(addr));
        let err = node
            .error_message
            .clone()
            .unwrap_or_else(|| i18n.no_response().to_string());
        lines.push(Line::from(vec![
            Span::raw("  "),
            Span::styled(format!("{} ", i18n.label_diagnosis()), t.label_style()),
            Span::styled(err, Style::default().fg(t.alert)),
        ]));
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            format!("  {}", i18n.remote_offline_hint()),
            muted,
        )));
        lines.push(Line::from(Span::styled(
            "    sudo systemctl status sentinux-agent",
            Style::default().fg(t.data).add_modifier(Modifier::BOLD),
        )));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(vec![
        Span::raw("  "),
        kbd("Tab", ctx),
        Span::raw(" "),
        kbd("1", ctx),
        Span::styled(format!(" {}", i18n.remote_back_hint()), muted),
    ]));
    f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
}

fn render_online(
    f: &mut Frame,
    area: Rect,
    node: &RemoteNodeMetrics,
    sys: &SystemMetrics,
    ctx: &Ctx,
) {
    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(52), Constraint::Percentage(48)])
        .spacing(column_gap(area.width))
        .split(area);

    // Izquierda: SYS.01 (foco de trabajo) y STO del nodo
    let left = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Percentage(55), Constraint::Percentage(45)])
        .split(columns[0]);
    render_system_card_ctx(f, left[0], sys, ctx);
    mark_active(f, left[0], ctx.i18n.hud_label_system(), ctx);
    render_storage_card_ctx(f, left[1], &node.disks, ctx);

    // Derecha: procesos y contenedores (y los addons del nodo, si exporta alguno)
    if node.addons.is_empty() {
        let right = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Percentage(60), Constraint::Percentage(40)])
            .split(columns[1]);
        render_processes(f, right[0], sys, ctx);
        render_containers(f, right[1], sys, ctx);
    } else {
        let right = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Percentage(45),
                Constraint::Percentage(25),
                Constraint::Percentage(30),
            ])
            .split(columns[1]);
        render_processes(f, right[0], sys, ctx);
        render_containers(f, right[1], sys, ctx);
        crate::ui::components::addons_card::render_addons_card_ctx(f, right[2], &node.addons, ctx);
    }
}

/// Nombre de proceso cortado a 22 celdas visuales (con `…`) y rellenado a la columna.
pub(crate) fn proc_name_cell(name: &str) -> String {
    pad_cells(&truncate_cells(name, PROC_NAME_CELLS), PROC_NAME_COL)
}

/// Top de procesos en un `HudFrame` `PRC`, sobre el pozo `panel2`.
fn render_processes(f: &mut Frame, area: Rect, sys: &SystemMetrics, ctx: &Ctx) {
    let t = ctx.theme;
    let inner = HudFrame::new(ctx.i18n.hud_label_processes())
        .jp("工程")
        .code("PRC")
        .render_frame(f, area, ctx);
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    fill_well(f, inner, ctx);
    let muted = Style::default().fg(t.ink_muted);
    let mut lines = vec![Line::from(Span::styled(
        format!(
            "{:<7} {} {:>8} {:>9}",
            "PID",
            pad_cells(ctx.i18n.hud_label_processes(), PROC_NAME_COL),
            "% CPU",
            "MEM MB"
        ),
        t.label_style(),
    ))];
    for proc in sys.top_processes.iter().take(PROC_MAX) {
        let mem_mb = proc.memory_bytes as f64 / (1024.0 * 1024.0);
        let tone = level_tone(proc.cpu_usage as f64 / 100.0, 0.2, 0.5);
        lines.push(Line::from(vec![
            Span::styled(format!("{:<7} ", proc.pid), Style::default().fg(t.ink_dim)),
            Span::styled(
                format!("{} ", proc_name_cell(&proc.name)),
                Style::default().fg(t.ink),
            ),
            Span::styled(
                format!("{:>7.1}%", proc.cpu_usage),
                Style::default()
                    .fg(tone.color(ctx))
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(format!(" {:>9.1}", mem_mb), muted),
        ]));
    }
    if sys.top_processes.is_empty() {
        lines.push(Line::from(Span::styled(
            ctx.i18n.label_no_data(),
            t.stale_style(),
        )));
    }
    f.render_widget(Paragraph::new(lines), inner);
}

/// Contenedores del nodo con lámpara ACTIVO / PRECAUCIÓN en un `HudFrame` `DCK`.
fn render_containers(f: &mut Frame, area: Rect, sys: &SystemMetrics, ctx: &Ctx) {
    let t = ctx.theme;
    let inner = HudFrame::new(ctx.i18n.hud_label_containers())
        .jp("容器")
        .code("DCK")
        .render_frame(f, area, ctx);
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    let lines: Vec<Line> = if sys.docker_containers.is_empty() {
        vec![Line::from(Span::styled(
            ctx.i18n.remote_no_containers(),
            Style::default().fg(t.ink_muted),
        ))]
    } else {
        let name_cells = (inner.width as usize / 2).max(4);
        sys.docker_containers
            .iter()
            .take(inner.height as usize)
            .map(|c| container_line(c, name_cells, ctx))
            .collect()
    };
    f.render_widget(Paragraph::new(lines), inner);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::components::system_card::tests::{render_buf, row_text, screen, Fx};
    use crate::ui::views::dashboard_view::tests::{app, dump, find_cells, CJK, SIZES, TINY};
    use crate::ui::widgets::cell_width;
    use ratatui::buffer::Buffer;

    fn view(app: &App, idx: usize, w: u16, h: u16) -> Buffer {
        let fx = Fx::new();
        let ctx = fx.ctx(false);
        render_buf(w, h, |f| {
            render_remote_node_view(f, f.area(), app, &app.remote_nodes[idx], &ctx)
        })
    }

    #[test]
    fn remote_addons_show_freshness_with_their_interval() {
        use crate::models::{AddonData, AddonMetric, AddonMetricStatus, AddonPayload};
        let mut app = app();
        let ago = |s| Some(Local::now() - chrono::Duration::seconds(s));
        let addon = |id: &str, secs, iv| AddonData {
            id: id.into(),
            name: id.to_uppercase(),
            is_active: true,
            last_success: ago(secs),
            interval_sec: iv,
            payload: Some(AddonPayload {
                title: id.to_uppercase(),
                status: "ok".into(),
                metrics: vec![AddonMetric {
                    label: "x".into(),
                    value: "1".into(),
                    status: AddonMetricStatus::Ok,
                    progress_percent: None,
                }],
                ..Default::default()
            }),
            ..Default::default()
        };
        app.remote_nodes[0].addons = vec![
            addon("lento", 300, Some(10)),
            addon("tarde", 20, Some(10)),
            addon("viejo", 300, None),
        ];
        let s = screen(&view(&app, 0, 120, 40));
        assert!(s.contains("OBSOLETO 5 min"), "{s}");
        assert!(s.contains("RETRASADO 20 s"), "{s}");
        // Sin intervalo (agente viejo): sin marca por tiempo
        assert_eq!(s.matches("OBSOLETO").count(), 1, "{s}");
    }

    #[test]
    fn online_node_uses_hud_cards_and_status_bar() {
        let app = app();
        for (w, h) in SIZES {
            let s = screen(&view(&app, 0, w, h));
            assert!(
                s.contains("EN LÍNEA") && s.contains("NODO3 SERVER"),
                "{w}x{h}\n{s}"
            );
            assert!(s.contains("SYS.01") && s.contains("STO"), "{w}x{h}\n{s}");
            assert!(s.contains("PRC") && s.contains("DCK"), "{w}x{h}\n{s}");
        }
        let s = screen(&view(&app, 0, 120, 40));
        assert!(
            s.contains("PING 0003 ms") && s.contains("HOST nodo3-server"),
            "{s}"
        );
        assert!(s.contains("visto hace") && s.contains("sshd"));
        assert!(s.contains("ACTIVO web") && s.contains("PRECAUCIÓN db"));
    }

    #[test]
    fn process_names_are_cut_by_cells_with_ellipsis() {
        let cell = proc_name_cell(CJK);
        assert_eq!(cell_width(&cell), PROC_NAME_COL);
        // 10 ideogramas (20 celdas) + `…`: el 11.º no entra en las 21 restantes
        assert!(cell_width(cell.trim_end()) <= PROC_NAME_CELLS);
        assert!(cell.starts_with("数据库服务进程名称很"));
        assert!(cell.trim_end().ends_with('…'));
        let long = proc_name_cell("nginx-worker-process-pool");
        assert_eq!(long.trim_end(), "nginx-worker-process-…");
        assert_eq!(proc_name_cell("sshd").len(), PROC_NAME_COL);

        // En pantalla, la columna % CPU queda alineada con CJK y ASCII
        let app = app();
        let buf = view(&app, 0, 120, 40);
        let fx = Fx::new();
        let mut cols = Vec::new();
        for y in 0..40 {
            let r = row_text(&buf, y);
            if r.contains("sshd") || r.contains("数据") || r.contains("nginx-worker") {
                // Último `%` de la fila: el de la tabla de procesos (columna derecha)
                let x = (0..120)
                    .rev()
                    .find(|&x| buf[(x, y)].symbol() == "%")
                    .unwrap();
                if x > 60 {
                    cols.push(x);
                    assert_eq!(buf[(x - 10, y)].bg, fx.theme.panel2, "pozo panel2");
                }
            }
        }
        assert_eq!(cols.len(), 3, "{cols:?}");
        assert!(cols.iter().all(|&c| c == cols[0]), "{cols:?}");
    }

    #[test]
    fn offline_node_shows_fault_and_error_in_alert() {
        let fx = Fx::new();
        let app = app();
        let buf = view(&app, 1, 120, 40);
        let s = screen(&buf);
        assert!(s.contains("FALLO") && s.contains("NODO4 CLOUD") && s.contains("NOD.03"));
        assert!(s.contains("HTTP 401") && s.contains("FUERA DE LÍNEA"));
        assert!(s.contains("visto hace 5 min") && s.contains("http://10.0.0.4:9095"));
        let (x, y) = find_cells(&buf, "Token", 2).unwrap();
        assert_eq!(buf[(x, y)].fg, fx.theme.alert);
    }

    #[test]
    fn no_panic_on_tiny_areas_or_missing_data() {
        let fx = Fx::new();
        let ctx = fx.ctx(true);
        let mut app = app();
        let check = |app: &App| {
            for (w, h) in TINY.into_iter().chain(SIZES) {
                for node in &app.remote_nodes {
                    render_buf(w.max(1), h.max(1), |f| {
                        render_remote_node_view(f, Rect::new(0, 0, w, h), app, node, &ctx)
                    });
                }
            }
        };
        check(&app);
        app.remote_nodes[0].system = None;
        app.remote_nodes[0].disks.clear();
        app.remote_nodes[1].error_message = None;
        app.remote_nodes[1].last_seen = None;
        check(&app);
        let s = screen(&view(&app, 0, 120, 40));
        assert!(s.contains("sin datos"), "{s}");
        app.remote_nodes[0].system = Some(Default::default());
        check(&app);
    }

    #[test]
    fn dump_remote_node_120x40() {
        println!("{}", dump(&view(&app(), 0, 120, 40), 14));
    }
}
