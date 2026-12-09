use super::system_card::{gap, legacy_ctx, row, temp_spans, wants_ruler};
use crate::i18n::I18n;
use crate::models::DiskMetrics;
use crate::ui::theme::Theme;
use crate::ui::widgets::{HudFrame, Icons, LampState, Readout, SegmentMeter, StatusLamp};
use crate::ui::Ctx;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{BorderType, Paragraph};
use ratatui::Frame;

pub fn render_storage_card(
    f: &mut Frame,
    area: Rect,
    disks: &[DiskMetrics],
    theme: &Theme,
    icons: &Icons,
    i18n: &I18n,
    border_type: BorderType,
) {
    let ctx = legacy_ctx(theme, icons, i18n, border_type);
    render_storage_card_ctx(f, area, disks, &ctx);
}

/// Local and network disks in a `STO` `HudFrame`: two rows per disk
/// (readouts + segmented meter).
pub fn render_storage_card_ctx(f: &mut Frame, area: Rect, disks: &[DiskMetrics], ctx: &Ctx) {
    let t = ctx.theme;
    let i18n = ctx.i18n;
    let inner = HudFrame::new(i18n.hud_label_storage())
        .jp("記憶")
        .code("STO")
        .ruler(wants_ruler(area) && fits_with_ruler(area, disks.len()))
        .render_frame(f, area, ctx);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    if disks.is_empty() {
        f.render_widget(
            Paragraph::new(i18n.no_mounts()).style(Style::default().fg(t.ink_muted)),
            inner,
        );
        return;
    }

    let muted = Style::default().fg(t.ink_muted);
    for (i, disk) in disks.iter().enumerate() {
        let Some(info_row) = row(inner, i as u16 * 2) else {
            break;
        };

        // Local disks in `signal`, network disks in `data` (remote reference)
        let tag = if disk.is_network {
            Span::styled(ctx.icons.net, Style::default().fg(t.data))
        } else {
            Span::styled(ctx.icons.disk, Style::default().fg(t.signal))
        };
        let mut spans = vec![
            tag,
            Span::styled(
                disk.label.clone(),
                Style::default().fg(t.ink).add_modifier(Modifier::BOLD),
            ),
            Span::styled(format!(" ({})", disk.mount_point), muted),
            gap(),
        ];

        let meter_line = if !disk.is_accessible {
            let mut lamp = StatusLamp::new(LampState::Alert).spans(ctx);
            lamp.push(Span::styled(
                format!(" {}", disk.status_text),
                Style::default().fg(t.alert).add_modifier(Modifier::BOLD),
            ));
            spans.extend(lamp);
            // Unlit meter + alert word
            let off = if ctx.ascii { "-" } else { "▱" };
            Line::from(vec![
                Span::styled(off.repeat(8), Style::default().fg(t.tick)),
                Span::styled(
                    format!(" {}", i18n.label_disk_inaccessible()),
                    Style::default().fg(t.alert).add_modifier(Modifier::BOLD),
                ),
            ])
        } else {
            spans.extend(
                Readout::new(
                    i18n.label_used(),
                    format!(
                        "{} / {}",
                        DiskMetrics::format_bytes(disk.used_bytes),
                        DiskMetrics::format_bytes(disk.total_bytes)
                    ),
                )
                .spans(ctx),
            );
            spans.push(gap());
            spans.extend(
                Readout::new(
                    i18n.label_free(),
                    DiskMetrics::format_bytes(disk.free_bytes),
                )
                .spans(ctx),
            );
            if let Some(temp) = disk.temperature_celsius {
                spans.push(gap());
                spans.extend(temp_spans(i18n.label_temp(), temp, 50.0, 60.0, ctx));
            }
            SegmentMeter::new(disk.used_percent / 100.0)
                .readout(format!("{:.1}%", disk.used_percent))
                .line(inner.width, ctx)
        };

        f.render_widget(Paragraph::new(Line::from(spans)), info_row);
        if let Some(meter_row) = row(inner, i as u16 * 2 + 1) {
            f.render_widget(Paragraph::new(meter_line), meter_row);
        }
    }
}

/// Show the ruler only if it does not take a row away from any disk.
fn fits_with_ruler(area: Rect, disks: usize) -> bool {
    area.height.saturating_sub(3) as usize >= disks.max(1) * 2
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::components::system_card::tests::{render_buf, row_text, screen, Fx, TINY};

    fn disk(label: &str, pct: f64, ok: bool) -> DiskMetrics {
        DiskMetrics {
            label: label.into(),
            mount_point: "/mnt/x".into(),
            total_bytes: 100 << 30,
            used_bytes: (pct as u64) << 30,
            free_bytes: (100 - pct as u64) << 30,
            used_percent: pct,
            is_network: !ok,
            is_accessible: ok,
            temperature_celsius: ok.then_some(55.0),
            status_text: if ok { "OK" } else { "TIMEOUT" }.into(),
        }
    }

    #[test]
    fn meters_lamp_and_words() {
        let fx = Fx::new();
        let ctx = fx.ctx(false);
        let disks = vec![
            disk("OS", 43.0, true),
            disk("数据库服务进程名称很长", 95.0, true),
            disk("NAS", 0.0, false),
        ];
        let buf = render_buf(100, 9, |f| {
            render_storage_card_ctx(f, f.area(), &disks, &ctx)
        });
        let s = screen(&buf);
        assert!(s.contains("ALMACENAMIENTO") && s.contains("STO") && s.contains("記憶"));
        assert!(s.contains("43.0%") && s.contains("95.0%") && s.contains("LÍMITE"));
        assert!(s.contains("FALLO") && s.contains("TIMEOUT") && s.contains("SIN ACCESO"));
        assert!(s.contains("CALIENTE"), "disk at 55 °C");
        assert!(s.contains("LIBRE"));
        // The right border stays in place with wide names
        for y in 1..8 {
            assert_eq!(
                buf[(99, y)].symbol(),
                if y == 1 { "┃" } else { "│" },
                "{}",
                row_text(&buf, y)
            );
        }
    }

    #[test]
    fn empty_ascii_and_tiny() {
        let fx = Fx::new();
        let ctx = fx.ctx(true);
        let buf = render_buf(40, 5, |f| render_storage_card_ctx(f, f.area(), &[], &ctx));
        assert!(screen(&buf).contains("Sin puntos de montaje"));
        let disks = vec![disk("OS", 80.0, true), disk("🦀 emoji", 10.0, false)];
        let buf = render_buf(40, 6, |f| {
            render_storage_card_ctx(f, f.area(), &disks, &ctx)
        });
        let s = screen(&buf);
        assert!(s.contains('#') && !s.contains('▰') && s.contains("ALTO"));
        for (w, h) in TINY {
            render_buf(w.max(1), h.max(1), |f| {
                render_storage_card_ctx(f, Rect::new(0, 0, w, h), &disks, &ctx);
                render_storage_card_ctx(f, Rect::new(0, 0, w, h), &[], &ctx);
            });
        }
    }
}
