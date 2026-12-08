use super::freshness::{self, Freshness};
use super::system_card::{legacy_ctx, wants_ruler};
use crate::i18n::{I18n, Language};
use crate::models::{AddonData, AddonMetricStatus};
use crate::ui::theme::Theme;
use crate::ui::widgets::{
    cell_width, HudFrame, Icons, LampState, Readout, SegmentMeter, StatusLamp, Tone,
};
use crate::ui::Ctx;
use chrono::{DateTime, Local};
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{BorderType, Paragraph};
use ratatui::Frame;
use std::time::Duration;

/// Segundos que se muestra cada página cuando no entran todos los addons
const ROTATE_SECS: i64 = 8;

pub fn render_addons_card(
    f: &mut Frame,
    area: Rect,
    addons: &[AddonData],
    theme: &Theme,
    icons: &Icons,
    i18n: &I18n,
    border_type: BorderType,
) {
    let ctx = legacy_ctx(theme, icons, i18n, border_type);
    render_addons_card_ctx(f, area, addons, &ctx);
}

/// Lámpara del addon según el `status` del payload.
fn payload_state(status: &str) -> LampState {
    match status.to_lowercase().as_str() {
        "ok" => LampState::Nominal,
        "critical" | "error" | "fail" | "failed" => LampState::Alert,
        _ => LampState::Caution,
    }
}

/// "hace N s" / "N s ago" (con minutos y horas si es largo).
fn age_text(secs: i64, i18n: &I18n) -> String {
    let v = if secs < 120 {
        format!("{secs} s")
    } else if secs < 7200 {
        format!("{} min", secs / 60)
    } else {
        format!("{} h", secs / 3600)
    };
    match i18n.lang {
        Language::Es => format!("hace {v}"),
        Language::En => format!("{v} ago"),
    }
}

/// Frescura del payload de un addon con la clasificación de `freshness`:
/// edad desde su última ejecución correcta frente a su propio intervalo
/// (`interval_sec`). Sin intervalo conocido (agente viejo) o sin payload,
/// fresco: entonces solo cuenta `is_stale` (la última ejecución falló).
pub(crate) fn addon_freshness(a: &AddonData, now: DateTime<Local>) -> Freshness {
    match (a.payload.as_ref(), a.interval_sec) {
        (Some(_), Some(iv)) => freshness::classify(
            a.age_secs(now).map(|s| Duration::from_secs(s as u64)),
            Duration::from_secs(iv),
        ),
        _ => Freshness::Fresh,
    }
}

/// Filas imprescindibles de un addon: título + métricas, o una sola de error.
fn essential_rows(a: &AddonData) -> usize {
    if a.payload.is_some() {
        2
    } else {
        1
    }
}

/// Reparte los addons en páginas que entren en `height` filas.
fn pages(addons: &[AddonData], height: usize) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut used = 0;
    for (i, a) in addons.iter().enumerate() {
        let h = essential_rows(a);
        if used > 0 && used + h > height {
            out.push(start..i);
            start = i;
            used = 0;
        }
        used += h;
    }
    if start < addons.len() {
        out.push(start..addons.len());
    }
    out
}

/// Addons externos en un `HudFrame` `ADD`: lámpara + título, métricas y,
/// si sobra alto, medidores para las métricas con porcentaje. Un dato
/// obsoleto se muestra atenuado con "hace N s"; si no entran todos, la tarjeta
/// rota por páginas cada 8 s (indicador `1/3` abajo a la derecha).
pub fn render_addons_card_ctx(f: &mut Frame, area: Rect, addons: &[AddonData], ctx: &Ctx) {
    render_addons_card_at(f, area, addons, ctx, Local::now());
}

pub fn render_addons_card_at(
    f: &mut Frame,
    area: Rect,
    addons: &[AddonData],
    ctx: &Ctx,
    now: DateTime<Local>,
) {
    let t = ctx.theme;
    let i18n = ctx.i18n;
    let total: usize = addons.iter().map(essential_rows).sum();
    let inner = HudFrame::new(i18n.hud_label_addons())
        .jp("拡張")
        .code("ADD")
        .ruler(wants_ruler(area) && area.height.saturating_sub(3) as usize >= total)
        .render_frame(f, area, ctx);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    if addons.is_empty() {
        f.render_widget(
            Paragraph::new(i18n.no_addons()).style(Style::default().fg(t.ink_muted)),
            inner,
        );
        return;
    }

    let pages = pages(addons, inner.height as usize);
    let page = (now.timestamp().max(0) / ROTATE_SECS) as usize % pages.len().max(1);
    let shown = &addons[pages.get(page).cloned().unwrap_or(0..0)];
    let essential: usize = shown.iter().map(essential_rows).sum();

    // Filas libres para medidores, después de las líneas esenciales
    let mut spare = (inner.height as usize).saturating_sub(essential);
    let muted = Style::default().fg(t.ink_muted);
    let mut lines = Vec::new();

    for addon in shown {
        if let Some(ref payload) = addon.payload {
            let fresh = addon_freshness(addon, now);
            // Atenuado si la última ejecución falló o si el dato es obsoleto
            let stale = addon.is_stale() || matches!(fresh, Freshness::Stale(_));
            let state = if stale {
                LampState::Idle
            } else {
                payload_state(&payload.status)
            };
            let mut title = StatusLamp::new(state).spans(ctx);
            let title_style = if stale {
                muted
            } else {
                Style::default().fg(t.ink).add_modifier(Modifier::BOLD)
            };
            title.push(Span::styled(
                format!(" {}", addon.display_title()),
                title_style,
            ));
            title.push(Span::styled(format!(" ({})", addon.id), muted));
            match fresh {
                Freshness::Stale(s) => title.push(Span::styled(
                    format!(" · {}", i18n.fresh_stale(s)),
                    t.stale_style(),
                )),
                Freshness::Delayed(s) if !addon.is_stale() => title.push(Span::styled(
                    format!(" · {}", i18n.fresh_delayed(s)),
                    Style::default().fg(t.caution),
                )),
                _ if stale => {
                    if let Some(age) = addon.age_secs(now) {
                        title.push(Span::styled(format!(" · {}", age_text(age, i18n)), muted));
                    }
                }
                _ => {}
            }
            lines.push(Line::from(title));

            // Métricas (atenuadas si el dato es viejo)
            let mut metric_spans = vec![Span::raw("  ")];
            for (m_idx, m) in payload.metrics.iter().enumerate() {
                if stale {
                    metric_spans.push(Span::styled(
                        format!("{} {}", m.label.to_uppercase(), m.value),
                        muted,
                    ));
                } else {
                    let tone = match m.status {
                        AddonMetricStatus::Ok => Tone::Ink,
                        AddonMetricStatus::Warning => Tone::Caution,
                        AddonMetricStatus::Critical => Tone::Alert,
                        AddonMetricStatus::Info => Tone::Data,
                    };
                    metric_spans.extend(
                        Readout::new(&m.label, m.value.clone())
                            .tone(tone)
                            .spans(ctx),
                    );
                }
                if m_idx + 1 < payload.metrics.len() {
                    let sep = if ctx.ascii { "  |  " } else { "  │  " };
                    metric_spans.push(Span::styled(sep, Style::default().fg(t.line)));
                }
            }
            lines.push(Line::from(metric_spans));

            // Medidores de las métricas con porcentaje (VRAM, cuotas…); no
            // para un dato obsoleto
            for m in payload
                .metrics
                .iter()
                .filter(|m| m.progress_percent.is_some() && !stale)
            {
                if spare == 0 {
                    break;
                }
                spare -= 1;
                let pct = m.progress_percent.unwrap_or(0.0);
                let label = format!("  {} ", m.label.to_uppercase());
                let meter_w = (inner.width as usize).saturating_sub(cell_width(&label)) as u16;
                let mut spans = vec![Span::styled(label, t.label_style())];
                spans.extend(
                    SegmentMeter::new(pct as f64 / 100.0)
                        .line(meter_w, ctx)
                        .spans,
                );
                lines.push(Line::from(spans));
            }
        } else {
            let (state, detail) = match addon.error_message.as_deref() {
                Some(err) => (LampState::Alert, err),
                None => (LampState::Idle, i18n.label_addon_inactive()),
            };
            let mut spans = StatusLamp::new(state).spans(ctx);
            spans.push(Span::styled(
                format!(" {}", addon.name),
                Style::default().fg(t.ink),
            ));
            spans.push(Span::styled(" - ", muted));
            spans.push(Span::styled(
                detail.to_string(),
                Style::default().fg(if state == LampState::Alert {
                    t.alert
                } else {
                    t.ink_muted
                }),
            ));
            lines.push(Line::from(spans));
        }
    }

    f.render_widget(Paragraph::new(lines), inner);
    // Indicador de página en la esquina inferior derecha
    if pages.len() > 1 {
        let tag = format!(" {}/{} ", page + 1, pages.len());
        let w = cell_width(&tag) as u16;
        if inner.width > w {
            let r = Rect {
                x: inner.right() - w,
                y: inner.bottom() - 1,
                width: w,
                height: 1,
            };
            f.render_widget(Paragraph::new(Span::styled(tag, t.label_style())), r);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{AddonMetric, AddonPayload};
    use crate::ui::components::system_card::tests::{render_buf, screen, Fx, TINY};

    fn addons() -> Vec<AddonData> {
        let ok = AddonData {
            id: "gpu".into(),
            name: "GPU".into(),
            source: "custom".into(),
            is_active: true,
            last_execution: None,
            payload: Some(AddonPayload {
                id: Some("gpu".into()),
                title: "GPU 数据库服务进程名称很长 🦀".into(),
                status: "ok".into(),
                metrics: vec![
                    AddonMetric {
                        label: "vram".into(),
                        value: "92%".into(),
                        status: AddonMetricStatus::Critical,
                        progress_percent: Some(92.0),
                    },
                    AddonMetric {
                        label: "temp".into(),
                        value: "61 °C".into(),
                        status: AddonMetricStatus::Ok,
                        progress_percent: None,
                    },
                ],
                ..Default::default()
            }),
            error_message: None,
            ..Default::default()
        };
        let broken = AddonData {
            id: "backup".into(),
            name: "Backup".into(),
            source: "custom".into(),
            is_active: false,
            last_execution: None,
            payload: None,
            error_message: Some("exit 1".into()),
            ..Default::default()
        };
        vec![ok, broken]
    }

    #[test]
    fn lamps_metrics_and_meter() {
        let fx = Fx::new();
        let ctx = fx.ctx(false);
        let addons = addons();
        let buf = render_buf(70, 8, |f| {
            render_addons_card_ctx(f, f.area(), &addons, &ctx)
        });
        let s = screen(&buf);
        assert!(s.contains("ADDONS Y SERVICIOS") && s.contains("ADD") && s.contains("拡張"));
        assert!(s.contains("EN LÍNEA") && s.contains("FALLO") && s.contains("exit 1"));
        assert!(s.contains("VRAM 92%") && s.contains("TEMP 61 °C"));
        assert!(s.contains("▰") && s.contains("LÍMITE"), "medidor de VRAM");
        for y in 2..7 {
            assert_eq!(buf[(69, y)].symbol(), "│");
        }
    }

    #[test]
    fn meter_is_dropped_when_there_is_no_room() {
        let fx = Fx::new();
        let ctx = fx.ctx(false);
        let addons = addons();
        let buf = render_buf(70, 5, |f| {
            render_addons_card_ctx(f, f.area(), &addons, &ctx)
        });
        let s = screen(&buf);
        assert!(s.contains("FALLO") && !s.contains('▰'));
    }

    #[test]
    fn empty_ascii_and_tiny() {
        let fx = Fx::new();
        let ctx = fx.ctx(true);
        let buf = render_buf(50, 4, |f| render_addons_card_ctx(f, f.area(), &[], &ctx));
        assert!(screen(&buf).contains("No hay addons"));
        let addons = addons();
        for (w, h) in TINY {
            render_buf(w.max(1), h.max(1), |f| {
                render_addons_card_ctx(f, Rect::new(0, 0, w, h), &addons, &ctx);
                render_addons_card_ctx(f, Rect::new(0, 0, w, h), &[], &ctx);
            });
        }
    }

    fn many(n: usize) -> Vec<AddonData> {
        (0..n)
            .map(|i| AddonData {
                id: format!("a{i}"),
                name: format!("Addon {i}"),
                payload: Some(AddonPayload {
                    title: format!("Titulo {i}"),
                    metrics: vec![AddonMetric {
                        label: "m".into(),
                        value: "1".into(),
                        status: AddonMetricStatus::Ok,
                        progress_percent: None,
                    }],
                    ..Default::default()
                }),
                ..Default::default()
            })
            .collect()
    }

    #[test]
    fn stale_data_is_dimmed_with_its_age() {
        let fx = Fx::new();
        let ctx = fx.ctx(false);
        let now = Local::now();
        let mut a = addons();
        a[0].last_success = Some(now - chrono::Duration::seconds(42));
        a[0].stale_since = Some(now - chrono::Duration::seconds(30));
        let buf = render_buf(90, 8, |f| render_addons_card_at(f, f.area(), &a, &ctx, now));
        let s = screen(&buf);
        assert!(s.contains("hace 42 s"), "{s}");
        assert!(!s.contains('▰'), "sin medidor para un dato viejo");
        let y = (0..8)
            .find(|y| s.lines().nth(*y as usize).unwrap().contains("hace 42"))
            .unwrap();
        let x = s
            .lines()
            .nth(y as usize + 1)
            .unwrap()
            .chars()
            .position(|c| c == 'V')
            .unwrap();
        assert_eq!(
            buf[(x as u16, y + 1)].fg,
            fx.theme.ink_muted,
            "métricas atenuadas"
        );
    }

    #[test]
    fn freshness_follows_each_addon_interval() {
        let fx = Fx::new();
        let ctx = fx.ctx(false);
        let now = Local::now();
        let ago = |s| Some(now - chrono::Duration::seconds(s));
        let mut a = addons();
        a[0].interval_sec = Some(10);
        let draw = |a: &[AddonData]| {
            render_buf(90, 8, |f| render_addons_card_at(f, f.area(), a, &ctx, now))
        };
        // Dentro del intervalo: sin marca, con medidor
        a[0].last_success = ago(5);
        assert_eq!(addon_freshness(&a[0], now), Freshness::Fresh);
        let s = screen(&draw(&a));
        assert!(!s.contains("RETRASADO") && !s.contains("OBSOLETO") && s.contains('▰'));
        // 20 s con intervalo 10: retrasado en `caution`, sin atenuar
        a[0].last_success = ago(20);
        let buf = draw(&a);
        let s = screen(&buf);
        assert!(s.contains("RETRASADO 20 s"), "{s}");
        assert!(s.contains('▰'), "retrasado conserva los medidores");
        let (x, y) = find(&s, "RETRASADO");
        assert_eq!(buf[(x, y)].fg, fx.theme.caution);
        // 60 s: obsoleto, atenuado y sin medidor
        a[0].last_success = ago(60);
        let buf = draw(&a);
        let s = screen(&buf);
        assert!(s.contains("OBSOLETO 1 min") && !s.contains('▰'), "{s}");
        let (x, y) = find(&s, "OBSOLETO");
        assert_eq!(buf[(x, y)].fg, fx.theme.stale_style().fg.unwrap());
        // Mismo dato con intervalo de 1 h: normal
        a[0].interval_sec = Some(3600);
        assert_eq!(addon_freshness(&a[0], now), Freshness::Fresh);
        // Sin intervalo (agente viejo): como antes, solo cuenta el fallo
        a[0].interval_sec = None;
        a[0].last_success = ago(7200);
        let s = screen(&draw(&a));
        assert!(!s.contains("OBSOLETO") && !s.contains("hace"), "{s}");
        // Sin payload: nunca marca de frescura
        assert_eq!(addon_freshness(&a[1], now), Freshness::Fresh);
    }

    /// (columna, fila) en celdas del primer `needle` de la pantalla.
    fn find(s: &str, needle: &str) -> (u16, u16) {
        s.lines()
            .enumerate()
            .find_map(|(y, l)| {
                l.find(needle)
                    .map(|b| (cell_width(&l[..b]) as u16, y as u16))
            })
            .unwrap()
    }

    #[test]
    fn remote_interval_is_clamped_by_sanitize() {
        let mut a = addons().remove(0);
        a.interval_sec = Some(0);
        a.sanitize();
        assert_eq!(a.interval_sec, Some(2));
        a.interval_sec = Some(u64::MAX);
        a.sanitize();
        assert_eq!(a.interval_sec, Some(86_400));
        // Un agente viejo no manda el campo
        let json = serde_json::to_string(&AddonData::default()).unwrap();
        assert!(!json.contains("interval_sec"));
        let back: AddonData = serde_json::from_str(r#"{"id":"x","name":"x","source":"s","is_active":true,"last_execution":null,"payload":null,"error_message":null}"#).unwrap();
        assert_eq!(back.interval_sec, None);
    }

    #[test]
    fn more_addons_than_fit_rotate_by_pages() {
        let fx = Fx::new();
        let ctx = fx.ctx(false);
        let a = many(5);
        // 6 filas internas => 3 addons por página, 2 páginas
        let t0 = Local::now();
        let base = t0.timestamp() - t0.timestamp().rem_euclid(2 * ROTATE_SECS);
        let at = |secs: i64| chrono::TimeZone::timestamp_opt(&Local, secs, 0).unwrap();
        let p1 = screen(&render_buf(60, 8, |f| {
            render_addons_card_at(f, f.area(), &a, &ctx, at(base))
        }));
        let p2 = screen(&render_buf(60, 8, |f| {
            render_addons_card_at(f, f.area(), &a, &ctx, at(base + ROTATE_SECS))
        }));
        assert!(
            p1.contains("Titulo 0") && p1.contains("Titulo 2") && !p1.contains("Titulo 3"),
            "{p1}"
        );
        assert!(p1.contains("1/2"), "{p1}");
        assert!(
            p2.contains("Titulo 3") && p2.contains("Titulo 4") && p2.contains("2/2"),
            "{p2}"
        );
        // Si entran todos no hay indicador (antes se cortaba en 3 sin avisar)
        let all = screen(&render_buf(60, 14, |f| {
            render_addons_card_at(f, f.area(), &a, &ctx, t0)
        }));
        assert!(all.contains("Titulo 4") && !all.contains("1/"), "{all}");
    }
}
