use crate::i18n::I18n;
use crate::models::{Alert, AlertSeverity};
use crate::ui::theme::{ColorMode, Theme};
use crate::ui::widgets::hud::{HazardBanner, HazardTone};
use crate::ui::widgets::Icons;
use crate::ui::Ctx;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::BorderType;
use ratatui::Frame;

/// Alertas del servidor como franja de peligro: WARNING si hay alguna crítica,
/// CAUTION si solo hay avisos. La primera va en la chapa; las siguientes (hasta
/// tres en total) en filas propias si el área tiene lugar.
pub fn render_alerts_banner(
    f: &mut Frame,
    area: Rect,
    alerts: &[Alert],
    theme: &Theme,
    icons: &Icons,
    i18n: &I18n,
    border_type: BorderType,
) {
    // Sin `App` acá: el modo ASCII se deduce del juego de iconos
    let ctx = Ctx {
        theme,
        icons,
        i18n,
        border: border_type,
        jp: false,
        frame: 0,
        ascii: icons.online.is_ascii(),
        paint_bg: theme.paints_background(),
        color_mode: ColorMode::TrueColor,
        vga: false,
    };
    render_alerts_banner_ctx(f, area, alerts, &ctx);
}

fn render_alerts_banner_ctx(f: &mut Frame, area: Rect, alerts: &[Alert], ctx: &Ctx) {
    let area = area.intersection(f.area());
    if alerts.is_empty() || area.width == 0 || area.height == 0 {
        return;
    }
    let t = ctx.theme;
    let shown = &alerts[..alerts.len().min(3)];
    let tone = if alerts.iter().any(|a| a.severity == AlertSeverity::Critical) {
        HazardTone::Alert
    } else {
        HazardTone::Caution
    };

    let first = &shown[0];
    let title = format!(
        "{} ({}) · {} {} - {}",
        ctx.i18n.hud_alerts_label(),
        alerts.len(),
        ctx.i18n.hud_severity_word(&first.severity),
        first.title,
        first.message
    );
    let body: Vec<Line> = shown[1..]
        .iter()
        .map(|alert| {
            let color = match alert.severity {
                AlertSeverity::Critical => t.alert,
                AlertSeverity::Warning => t.caution,
                AlertSeverity::Info => t.data,
            };
            Line::from(vec![
                Span::styled(
                    ctx.i18n.hud_severity_word(&alert.severity),
                    Style::default().fg(color).add_modifier(Modifier::BOLD),
                ),
                Span::raw(" "),
                Span::styled(
                    alert.title.clone(),
                    Style::default().fg(t.ink).add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!(" - {}", alert.message),
                    Style::default().fg(t.ink_muted),
                ),
            ])
        })
        .collect();

    HazardBanner::new(tone, title)
        .body(body)
        .render_frame(f, area, ctx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::components::header::test_support::*;
    use chrono::Local;

    fn alert(sev: AlertSeverity, title: &str) -> Alert {
        Alert {
            id: title.into(),
            title: title.into(),
            message: "92%".into(),
            severity: sev,
            timestamp: Local::now(),
        }
    }

    fn banner(alerts: &[Alert], w: u16, h: u16, bh: u16, ascii: bool) -> ratatui::buffer::Buffer {
        let fx = Fixture::new(ascii);
        render(w, h, |f| {
            let area = Rect {
                height: bh.min(f.area().height),
                ..f.area()
            };
            render_alerts_banner(
                f,
                area,
                alerts,
                &fx.theme,
                &fx.icons,
                &fx.i18n,
                BorderType::Plain,
            );
        })
    }

    #[test]
    fn caution_for_warnings_warning_for_criticals() {
        let fx = Fixture::new(false);
        let warn = [alert(AlertSeverity::Warning, "CPU alta")];
        for (w, h) in SIZES {
            let buf = banner(&warn, w, h, 3, false);
            assert!(row(&buf, 0).starts_with("╱╱╱"));
            let r = row(&buf, 1);
            assert!(
                r.starts_with(" CAUTION  ALERTAS (1) · AVISO CPU alta - 92%")
                    || (w < 50 && r.starts_with(" CAUTION  ALERTAS (1)")),
                "{r}"
            );
            assert_eq!(buf[(1, 1)].bg, fx.theme.caution);
            assert_eq!(buf[(1, 1)].fg, fx.theme.on_caution);
        }
        let mixed = [
            alert(AlertSeverity::Warning, "CPU alta"),
            alert(AlertSeverity::Critical, "Disco lleno"),
            alert(AlertSeverity::Info, "Info"),
            alert(AlertSeverity::Warning, "Cuarta"),
        ];
        let buf = banner(&mixed, 120, 40, 5, false);
        assert!(row(&buf, 1).starts_with(" WARNING  ALERTAS (4) · AVISO CPU alta"));
        assert!(row(&buf, 2).contains("CRÍTICA Disco lleno - 92%"));
        assert!(row(&buf, 3).contains("INFO Info"));
        assert!(!text(&buf).contains("Cuarta"), "máximo tres");
        assert_eq!(buf[(1, 1)].bg, fx.theme.alert);
    }

    #[test]
    fn ascii_and_small_areas_do_not_panic() {
        let alerts = [alert(AlertSeverity::Critical, "Disco lleno")];
        let ascii = Fixture::new(true);
        assert!(ascii.icons.online.is_ascii());
        assert!(!Fixture::new(false).icons.online.is_ascii());
        let buf = banner(&alerts, 80, 24, 3, true);
        assert!(row(&buf, 0).starts_with("///"));
        for (w, h) in SIZES.iter().chain(TINY.iter()) {
            for bh in [0, 1, 2, 3] {
                banner(&alerts, *w, *h, bh, false);
            }
        }
        banner(&[], 80, 24, 3, false);
    }
}
