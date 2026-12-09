use super::system_card::{gap, legacy_ctx, row, wants_ruler};
use crate::i18n::I18n;
use crate::models::NetworkMetrics;
use crate::ui::theme::Theme;
use crate::ui::widgets::{pad_num, HudFrame, Icons, LampState, Readout, StatusLamp};
use crate::ui::Ctx;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{BorderType, Paragraph, Sparkline};
use ratatui::Frame;

pub fn render_network_card(
    f: &mut Frame,
    area: Rect,
    network: &NetworkMetrics,
    theme: &Theme,
    icons: &Icons,
    i18n: &I18n,
    border_type: BorderType,
) {
    let ctx = legacy_ctx(theme, icons, i18n, border_type);
    render_network_card_ctx(f, area, network, &ctx);
}

/// Zero-padded ping (`0014`), or `----` when there is no value.
pub(crate) fn ping_value(ms: Option<f64>) -> String {
    match ms {
        Some(v) if v.is_finite() => pad_num(v.max(0.0).round() as u64, 4),
        _ => "----".to_string(),
    }
}

/// RX/TX rates, link and ping in a `NET` `HudFrame`, with sparklines in `data`.
pub fn render_network_card_ctx(f: &mut Frame, area: Rect, network: &NetworkMetrics, ctx: &Ctx) {
    let t = ctx.theme;
    let i18n = ctx.i18n;
    let inner = HudFrame::new(i18n.hud_label_network())
        .jp("通信")
        .code("NET")
        .ruler(wants_ruler(area))
        .render_frame(f, area, ctx);
    if inner.height < 3 || inner.width == 0 {
        return;
    }

    // 1. Rates, link and ping
    let rx_now = network.rx_history.back().copied().unwrap_or(0);
    let tx_now = network.tx_history.back().copied().unwrap_or(0);
    let mut spans = Readout::new("RX", NetworkMetrics::format_rate(rx_now)).spans(ctx);
    spans.push(gap());
    spans.extend(Readout::new("TX", NetworkMetrics::format_rate(tx_now)).spans(ctx));
    spans.push(gap());
    let lamp = if network.is_connected {
        LampState::Nominal
    } else {
        LampState::Alert
    };
    spans.extend(StatusLamp::new(lamp).spans(ctx));
    spans.push(Span::raw(" "));
    let ping = Readout::new(
        i18n.label_ping(),
        ping_value(network.ping_latency_ms.map(f64::from)),
    );
    // No value, no unit: `PING ----`
    let ping = if network.ping_latency_ms.is_some() {
        ping.unit("ms")
    } else {
        ping
    };
    spans.extend(ping.spans(ctx));
    if !network.default_interface.is_empty() {
        spans.push(Span::styled(
            format!(" ({})", network.default_interface),
            Style::default().fg(t.ink_muted),
        ));
    }
    if let Some(r) = row(inner, 0) {
        f.render_widget(Paragraph::new(Line::from(spans)), r);
    }

    // 2. RX and TX sparklines, each taking half of the remaining height
    let rest = inner.height - 1;
    let rx_h = rest.div_ceil(2);
    let halves = [
        ("RX", &network.rx_history, inner.y + 1, rx_h),
        ("TX", &network.tx_history, inner.y + 1 + rx_h, rest - rx_h),
    ];
    for (label, history, y, h) in halves {
        if h == 0 {
            continue;
        }
        let label_w = 3.min(inner.width);
        f.render_widget(
            Paragraph::new(Span::styled(label, t.label_style())),
            Rect::new(inner.x, y, label_w, 1),
        );
        let spark = Rect::new(inner.x + label_w, y, inner.width - label_w, h);
        let width = spark.width as usize;
        let skip = history.len().saturating_sub(width);
        let data: Vec<u64> = history.iter().skip(skip).copied().collect();
        f.render_widget(
            Sparkline::default()
                .data(&data)
                .style(Style::default().fg(t.data)),
            spark,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::components::system_card::tests::{render_buf, screen, Fx, TINY};

    fn sample(connected: bool) -> NetworkMetrics {
        NetworkMetrics {
            default_interface: "eth0".into(),
            ping_latency_ms: connected.then_some(13.6),
            is_connected: connected,
            rx_history: (0..200).map(|i| i * 1000).collect(),
            tx_history: (0..200).map(|i| i * 10).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn ping_is_zero_padded_and_lamp_has_word() {
        let fx = Fx::new();
        let ctx = fx.ctx(false);
        let net = sample(true);
        let buf = render_buf(90, 10, |f| render_network_card_ctx(f, f.area(), &net, &ctx));
        let s = screen(&buf);
        assert!(s.contains("RED") && s.contains("NET") && s.contains("通信"));
        assert!(s.contains("PING 0014 ms") && s.contains("EN LÍNEA") && s.contains("eth0"));
        assert!(s.contains("RX") && s.contains("TX"));
        let off = sample(false);
        let buf = render_buf(90, 10, |f| render_network_card_ctx(f, f.area(), &off, &ctx));
        let s = screen(&buf);
        assert!(s.contains("FALLO") && s.contains("PING ----"));
        assert_eq!(ping_value(Some(3.2)), "0003");
    }

    #[test]
    fn ascii_and_tiny() {
        let fx = Fx::new();
        let ctx = fx.ctx(true);
        let net = sample(true);
        let empty = NetworkMetrics::default();
        for (w, h) in TINY {
            render_buf(w.max(1), h.max(1), |f| {
                render_network_card_ctx(f, Rect::new(0, 0, w, h), &net, &ctx);
                render_network_card_ctx(f, Rect::new(0, 0, w, h), &empty, &ctx);
            });
        }
        let buf = render_buf(60, 5, |f| {
            render_network_card_ctx(f, f.area(), &empty, &ctx)
        });
        assert!(screen(&buf).contains('*'), "ASCII lamp");
    }
}
