use super::network_card::ping_value;
use super::system_card::{gap, legacy_ctx, pct_spans, wants_ruler};
use crate::i18n::I18n;
use crate::models::RemoteNodeMetrics;
use crate::ui::theme::Theme;
use crate::ui::widgets::{kbd, HudFrame, Icons, LampState, Readout, StatusLamp, Tone};
use crate::ui::Ctx;
use chrono::Local;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{BorderType, Paragraph};
use ratatui::Frame;

pub fn render_remote_nodes_card(
    f: &mut Frame,
    area: Rect,
    nodes: &[RemoteNodeMetrics],
    theme: &Theme,
    icons: &Icons,
    i18n: &I18n,
    border_type: BorderType,
) {
    let ctx = legacy_ctx(theme, icons, i18n, border_type);
    render_remote_nodes_card_ctx(f, area, nodes, &ctx);
}

/// Resumen de nodos remotos en un `HudFrame` `NOD`: lámpara de estado, ping
/// y CPU/RAM/disco con umbrales.
pub fn render_remote_nodes_card_ctx(
    f: &mut Frame,
    area: Rect,
    nodes: &[RemoteNodeMetrics],
    ctx: &Ctx,
) {
    let t = ctx.theme;
    let i18n = ctx.i18n;
    // La regla solo si no le quita filas a los nodos
    let needed = (nodes.len().max(1) * 2) as u16;
    let inner = HudFrame::new(i18n.hud_label_nodes())
        .jp("節点")
        .code("NOD")
        .ruler(wants_ruler(area) && area.height.saturating_sub(3) >= needed)
        .render_frame(f, area, ctx);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    if nodes.is_empty() {
        f.render_widget(
            Paragraph::new(i18n.no_remote_nodes()).style(Style::default().fg(t.ink_muted)),
            inner,
        );
        return;
    }

    // Separar los nodos con una línea en blanco solo si entran todos así
    let rows_needed = nodes.len() as u16 * 3 - 1;
    let spaced = inner.height >= rows_needed;
    let muted = Style::default().fg(t.ink_muted);

    let mut lines = Vec::new();
    for (idx, node) in nodes.iter().enumerate() {
        let tab_num = idx + 2; // Pestaña 1 es local, 2+ son nodos remotos

        // Línea 1: [n] ● ESTADO Nombre · ping o antigüedad del último dato
        // (el modelo no distingue "reconectando": sin parpadeo)
        let state = if node.is_online {
            LampState::Nominal
        } else {
            LampState::Alert
        };
        let mut l1 = vec![kbd(&tab_num.to_string(), ctx), Span::raw(" ")];
        l1.extend(StatusLamp::new(state).spans(ctx));
        l1.push(Span::styled(
            format!(" {}", node.name),
            Style::default().fg(t.ink).add_modifier(Modifier::BOLD),
        ));
        l1.push(Span::styled(" · ", muted));
        if node.is_online {
            l1.extend(
                Readout::new("", ping_value(node.latency_ms))
                    .unit("ms")
                    .tone(Tone::Data)
                    .spans(ctx),
            );
        } else {
            let seen = match node.last_seen {
                Some(when) => i18n.last_seen_ago((Local::now() - when).num_seconds()),
                None => i18n.never_seen().to_string(),
            };
            l1.push(Span::styled(seen, Style::default().fg(t.ink_dim)));
        }
        if let Some(n) = node.note() {
            l1.push(Span::styled(
                format!(" · {n}"),
                Style::default().fg(t.caution),
            ));
        }
        lines.push(Line::from(l1));

        // Línea 2: métricas resumidas, o el motivo de la desconexión
        if node.is_online {
            let mut l2 = vec![Span::raw("    ")];
            l2.extend(pct_spans("CPU", node.cpu_percent(), ctx));
            l2.push(gap());
            l2.extend(pct_spans("RAM", node.ram_percent(), ctx));
            l2.push(Span::styled(
                format!(" ({})", node.ram_used_formatted()),
                muted,
            ));
            l2.push(gap());
            match node
                .disks
                .iter()
                .max_by(|a, b| a.used_percent.total_cmp(&b.used_percent))
            {
                Some(d) => l2.extend(pct_spans(
                    &format!("{} {}", i18n.label_disk(), d.mount_point),
                    d.used_percent as f32,
                    ctx,
                )),
                None => l2.extend(Readout::new(i18n.label_disk(), "N/A").spans(ctx)),
            }
            lines.push(Line::from(l2));
        } else {
            lines.push(Line::from(vec![
                Span::raw("    "),
                Span::styled(
                    node.error_message
                        .clone()
                        .unwrap_or_else(|| i18n.no_response().to_string()),
                    Style::default().fg(t.alert),
                ),
            ]));
        }

        if spaced && idx + 1 < nodes.len() {
            lines.push(Line::from(""));
        }
    }

    if inner.height > (lines.len() as u16 + 1) {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            i18n.tab_hint(),
            Style::default().fg(t.ink_dim),
        )));
    }

    f.render_widget(Paragraph::new(lines), inner);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{DiskMetrics, SystemMetrics};
    use crate::ui::components::system_card::tests::{render_buf, screen, Fx, TINY};

    fn nodes() -> Vec<RemoteNodeMetrics> {
        let mut nodo3 = RemoteNodeMetrics::new_offline(
            "nodo3".into(),
            "数据库服务进程名称很长 🦀".into(),
            "http://x".into(),
            true,
        );
        nodo3.is_online = true;
        nodo3.latency_ms = Some(3.2);
        nodo3.error_message = None;
        nodo3.system = Some(SystemMetrics {
            cpu_global_usage: 95.0,
            ram_used_percent: 40.0,
            ..Default::default()
        });
        nodo3.disks = vec![DiskMetrics {
            label: "OS".into(),
            mount_point: "/".into(),
            total_bytes: 100,
            used_bytes: 80,
            free_bytes: 20,
            used_percent: 80.0,
            is_network: false,
            is_accessible: true,
            temperature_celsius: None,
            status_text: "OK".into(),
        }];
        let mut nodo4 = RemoteNodeMetrics::new_offline(
            "nodo4".into(),
            "Nodo4 Cloud".into(),
            "http://y".into(),
            true,
        );
        nodo4.error_message = Some("HTTP 401".into());
        vec![nodo3, nodo4]
    }

    #[test]
    fn lamps_ping_and_thresholds() {
        let fx = Fx::new();
        let ctx = fx.ctx(false);
        let nodes = nodes();
        let buf = render_buf(90, 10, |f| {
            render_remote_nodes_card_ctx(f, f.area(), &nodes, &ctx)
        });
        let s = screen(&buf);
        assert!(s.contains("NODOS REMOTOS") && s.contains("NOD") && s.contains("節点"));
        assert!(s.contains("EN LÍNEA") && s.contains("FALLO"));
        assert!(s.contains("0003 ms"));
        assert!(s.contains("CPU 95 % ✕ LÍMITE") && s.contains("DISCO / 80 % ▲ ALTO"));
        assert!(s.contains("HTTP 401") && s.contains("sin datos desde el arranque"));
        assert!(s.contains("数据库服务"));
        // El nombre ancho no rompe el borde derecho
        for y in 2..9 {
            assert_eq!(buf[(89, y)].symbol(), "│");
        }
    }

    #[test]
    fn empty_ascii_and_tiny() {
        let fx = Fx::new();
        let ctx = fx.ctx(true);
        let buf = render_buf(50, 4, |f| {
            render_remote_nodes_card_ctx(f, f.area(), &[], &ctx)
        });
        assert!(screen(&buf).contains("No hay servidores"));
        let nodes = nodes();
        for (w, h) in TINY {
            render_buf(w.max(1), h.max(1), |f| {
                render_remote_nodes_card_ctx(f, Rect::new(0, 0, w, h), &nodes, &ctx);
                render_remote_nodes_card_ctx(f, Rect::new(0, 0, w, h), &[], &ctx);
            });
        }
    }
}
