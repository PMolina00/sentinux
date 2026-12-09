//! Frescura del dato de cada tarjeta: fresco / retrasado / obsoleto / sin
//! datos, con la edad visible en el borde superior de la tarjeta. Los
//! tiempos los anota `App::apply_update` por colector (`App::data_at`).

use crate::app::App;
use crate::events::CollectorKind;
use crate::ui::widgets::hud::cell_width;
use crate::ui::Ctx;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Freshness {
    Fresh,
    /// Llegó tarde (segundos desde el último dato)
    Delayed(u64),
    /// Muy viejo: se muestra el último valor, atenuado
    Stale(u64),
    /// Todavía no llegó ningún dato
    NoData,
}

/// Retrasado si la edad supera 1,5 intervalos (y al menos intervalo + 4 s,
/// para que un colector de 1 s no parpadee); obsoleto pasados 3 intervalos
/// (y al menos intervalo + 15 s).
pub fn classify(age: Option<Duration>, interval: Duration) -> Freshness {
    let Some(age) = age else {
        return Freshness::NoData;
    };
    let iv = interval.as_secs_f64().max(1.0);
    let a = age.as_secs_f64();
    let secs = age.as_secs();
    if a > (iv * 3.0).max(iv + 15.0) {
        Freshness::Stale(secs)
    } else if a > (iv * 1.5).max(iv + 4.0) {
        Freshness::Delayed(secs)
    } else {
        Freshness::Fresh
    }
}

pub fn of(app: &App, kind: CollectorKind) -> Freshness {
    let (age, interval) = app.data_age(kind);
    classify(age, interval)
}

/// Pinta la frescura en el borde superior de la tarjeta dibujada en `area`,
/// a la izquierda de su código (`SYS.01`, `NET`...). Obsoleto además atenúa
/// el contenido (se sigue viendo el último valor). Fresco no dibuja nada.
pub fn overlay(buf: &mut Buffer, area: Rect, code: &str, fresh: Freshness, ctx: &Ctx) {
    let area = area.intersection(buf.area);
    if area.width < 12 || area.height < 3 || fresh == Freshness::Fresh {
        return;
    }
    let t = ctx.theme;
    let i18n = ctx.i18n;
    let (text, style) = match fresh {
        Freshness::Fresh => return,
        Freshness::Delayed(s) => (
            i18n.fresh_delayed(s),
            Style::default().fg(t.caution).add_modifier(Modifier::BOLD),
        ),
        Freshness::Stale(s) => (
            i18n.fresh_stale(s),
            t.stale_style().add_modifier(Modifier::BOLD),
        ),
        Freshness::NoData => (i18n.fresh_nodata().to_string(), t.stale_style()),
    };
    let text = format!(" {text} ");
    let y = area.y;
    // Posición del código en la fila superior (lo dibuja HudFrame)
    let row: String = (area.left()..area.right())
        .map(|x| buf[(x, y)].symbol().chars().next().unwrap_or(' '))
        .collect();
    // El código va a la derecha y entre espacios (`NOD` no es `NODOS`)
    let code_x = row
        .rfind(&format!(" {code} "))
        .map_or(area.width.saturating_sub(2), |byte| {
            row[..byte].chars().count() as u16 + 1
        });
    let tw = cell_width(&text) as u16;
    // Deja una celda de borde entre el texto y el código (o el esquinero)
    let end = area.x + code_x.saturating_sub(2);
    if end < area.x + 4 + tw {
        return;
    }
    // Solo sobre borde libre: no pisa el título, el eco japonés ni la regla
    let start = end - tw;
    let free = (start - 1..end + 1).all(|x| {
        buf[(x, y)].symbol().chars().all(|c| {
            (('\u{2500}'..='\u{257F}').contains(&c) && c != '┊') || matches!(c, '-' | '=' | '+')
        })
    });
    if !free {
        return;
    }
    buf.set_stringn(end - tw, y, &text, tw as usize, style);

    if let Freshness::Stale(_) = fresh {
        let inner = Rect {
            x: area.x + 1,
            y: area.y + 1,
            width: area.width - 2,
            height: area.height - 2,
        };
        buf.set_style(
            inner,
            Style::default().fg(t.stale).add_modifier(Modifier::DIM),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::components::header::test_support::{self as ts, text, Fixture};
    use crate::ui::widgets::HudFrame;

    #[test]
    fn thresholds() {
        let s = Duration::from_secs;
        assert_eq!(classify(None, s(1)), Freshness::NoData);
        assert_eq!(classify(Some(s(3)), s(1)), Freshness::Fresh);
        assert_eq!(classify(Some(s(6)), s(1)), Freshness::Delayed(6));
        assert_eq!(classify(Some(s(20)), s(1)), Freshness::Stale(20));
        assert_eq!(classify(Some(s(80)), s(60)), Freshness::Fresh);
        assert_eq!(classify(Some(s(100)), s(60)), Freshness::Delayed(100));
        assert_eq!(classify(Some(s(181)), s(60)), Freshness::Stale(181));
    }

    #[test]
    fn overlay_writes_age_left_of_code_and_dims_when_stale() {
        let fx = Fixture::new(false);
        for (fresh, word) in [
            (Freshness::Delayed(12), "RETRASADO 12 s"),
            (Freshness::Stale(240), "OBSOLETO 4 min"),
            (Freshness::NoData, "SIN DATOS"),
        ] {
            let buf = ts::render(60, 6, |f| {
                let a = f.area();
                HudFrame::new("RED")
                    .code("NET")
                    .render(f.buffer_mut(), a, &fx.ctx());
                f.buffer_mut()
                    .set_string(2, 2, "RX 1 MB/s", Style::default().fg(fx.theme.ink));
                overlay(f.buffer_mut(), a, "NET", fresh, &fx.ctx());
            });
            let s = text(&buf);
            let top = s.lines().next().unwrap();
            assert!(top.contains(word) && top.contains("NET"), "{top}");
            assert!(top.find(word).unwrap() < top.find("NET").unwrap());
            let dimmed = buf[(2, 2)].fg == fx.theme.stale;
            assert_eq!(dimmed, matches!(fresh, Freshness::Stale(_)), "{word}");
        }
        // Fresco: nada
        let buf = ts::render(60, 6, |f| {
            let a = f.area();
            HudFrame::new("RED")
                .code("NET")
                .render(f.buffer_mut(), a, &fx.ctx());
            overlay(f.buffer_mut(), a, "NET", Freshness::Fresh, &fx.ctx());
        });
        assert!(!text(&buf).contains("RETRASADO"));
    }

    #[test]
    fn threshold_boundaries() {
        let s = Duration::from_secs;
        let ms = Duration::from_millis;
        // 10 s: retrasado pasado max(15, 14) s, obsoleto pasado max(30, 25) s
        assert_eq!(classify(Some(s(15)), s(10)), Freshness::Fresh);
        assert_eq!(classify(Some(ms(15_001)), s(10)), Freshness::Delayed(15));
        assert_eq!(classify(Some(s(30)), s(10)), Freshness::Delayed(30));
        assert_eq!(classify(Some(ms(30_001)), s(10)), Freshness::Stale(30));
        // Clima (1 h): retrasado a la hora y media, obsoleto a las 3 h
        assert_eq!(classify(Some(s(5400)), s(3600)), Freshness::Fresh);
        assert_eq!(classify(Some(s(5401)), s(3600)), Freshness::Delayed(5401));
        assert_eq!(classify(Some(s(10_801)), s(3600)), Freshness::Stale(10_801));
        // Intervalo 0 cuenta como 1 s (no todo obsoleto)
        assert_eq!(classify(Some(s(2)), s(0)), Freshness::Fresh);
        assert_eq!(classify(Some(s(0)), s(0)), Freshness::Fresh);
    }

    #[test]
    fn overlay_never_covers_title_and_matches_whole_code() {
        let fx = Fixture::new(false);
        // NODOS contiene NOD: la marca va junto al código, no al título
        let buf = ts::render(60, 4, |f| {
            let a = f.area();
            HudFrame::new("NODOS REMOTOS")
                .code("NOD")
                .render(f.buffer_mut(), a, &fx.ctx());
            overlay(f.buffer_mut(), a, "NOD", Freshness::NoData, &fx.ctx());
        });
        let top = text(&buf).lines().next().unwrap().to_string();
        assert!(
            top.contains("NODOS REMOTOS") && top.contains("SIN DATOS ─ NOD"),
            "{top}"
        );
        // Tarjeta angosta: no hay sitio libre, no se dibuja
        let buf = ts::render(24, 4, |f| {
            let a = f.area();
            HudFrame::new("ALMACENAMIENTO")
                .code("STO")
                .render(f.buffer_mut(), a, &fx.ctx());
            overlay(f.buffer_mut(), a, "STO", Freshness::Stale(9999), &fx.ctx());
        });
        let top = text(&buf).lines().next().unwrap().to_string();
        assert!(
            top.contains("ALMACENAMIENTO") && !top.contains("OBSOLETO"),
            "{top}"
        );
    }
}
