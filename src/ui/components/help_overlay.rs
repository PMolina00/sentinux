use crate::ui::widgets::hud::{cell_width, kbd, truncate_cells, FrameVariant, HudFrame};
use crate::ui::Ctx;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph};
use ratatui::Frame;

/// Panel de ayuda centrado sobre la vista actual (tecla `?`): chapa `AYUDA`
/// con filas `[TECLA]  descripción`.
pub fn render_help_overlay(f: &mut Frame, area: Rect, ctx: &Ctx) {
    render_help_overlay_with(f, area, ctx, &[]);
}

/// Como [`render_help_overlay`], con filas extra al final (teclas de los
/// addons de vista: `(tecla, nombre)`), bajo un encabezado `ADDONS`.
pub fn render_help_overlay_with(f: &mut Frame, area: Rect, ctx: &Ctx, extra: &[(String, String)]) {
    let area = area.intersection(f.area());
    if area.width == 0 || area.height == 0 {
        return;
    }
    let t = ctx.theme;
    let mut rows: Vec<(&str, &str)> = ctx.i18n.help_rows();
    if !extra.is_empty() {
        rows.push(("", ""));
        rows.push(("Addons", ""));
        rows.extend(extra.iter().map(|(k, d)| (k.as_str(), d.as_str())));
    }
    // Ancho de la columna de teclas: chip " TECLA " de las filas con descripción
    let key_width = rows
        .iter()
        .filter(|(k, d)| !k.is_empty() && !d.is_empty())
        .map(|(k, _)| cell_width(&k.to_uppercase()) + 2)
        .max()
        .unwrap_or(0);

    let lines: Vec<Line> = rows
        .iter()
        .map(|(key, desc)| match (key.is_empty(), desc.is_empty()) {
            // Fila en blanco
            (true, true) => Line::default(),
            // Encabezado de sección
            (false, true) => Line::from(Span::styled(
                format!(" {}", key.to_uppercase()),
                t.label_style(),
            )),
            // Nota sin tecla
            (true, false) => Line::from(Span::styled(
                format!(" {desc}"),
                Style::default().fg(t.ink_muted),
            )),
            (false, false) => {
                let chip = kbd(key, ctx);
                let pad = key_width.saturating_sub(cell_width(&chip.content));
                Line::from(vec![
                    Span::raw(" "),
                    chip,
                    Span::raw(" ".repeat(pad + 2)),
                    Span::styled(desc.to_string(), t.ink_style()),
                ])
            }
        })
        .collect();

    // Borde (2) + margen derecho (1)
    let content_width = lines
        .iter()
        .map(ratatui::prelude::Line::width)
        .max()
        .unwrap_or(20) as u16
        + 3;
    let title_width = cell_width(ctx.i18n.hud_help_label()) as u16 + 16;
    let width = content_width.max(title_width).min(area.width);
    let height = (lines.len() as u16 + 2).min(area.height);
    let popup = Rect {
        x: area.x + area.width.saturating_sub(width) / 2,
        y: area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    };

    f.render_widget(Clear, popup);
    let inner = HudFrame::new(ctx.i18n.hud_help_label())
        .code("SYS.HLP")
        .variant(FrameVariant::Plate)
        .active(true)
        .render_frame(f, popup, ctx);
    if ctx.paint_bg {
        f.buffer_mut()
            .set_style(popup, Style::default().bg(t.panel2));
    }
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    // Las filas que no entran a lo ancho se cortan con `…` en vez de desbordar
    let max = inner.width as usize;
    let lines: Vec<Line> = lines
        .into_iter()
        .map(|l| {
            if l.width() <= max {
                l
            } else {
                let text: String = l.spans.iter().map(|s| s.content.as_ref()).collect();
                Line::from(Span::styled(truncate_cells(&text, max), t.ink_style()))
            }
        })
        .collect();
    f.render_widget(Paragraph::new(lines), inner);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::components::header::test_support::*;

    fn help(w: u16, h: u16, ascii: bool) -> ratatui::buffer::Buffer {
        let fx = Fixture::new(ascii);
        render(w, h, |f| render_help_overlay(f, f.area(), &fx.ctx()))
    }

    #[test]
    fn plate_with_label_code_and_key_rows() {
        let fx = Fixture::new(false);
        for (w, h) in [(80, 24), (120, 40)] {
            let buf = help(w, h, false);
            let screen = text(&buf);
            assert!(screen.contains(" AYUDA "), "{screen}");
            assert!(screen.contains("SYS.HLP"), "{screen}");
            assert!(screen.contains("╱"), "chaflán de chapa");
            assert!(screen.contains(" Q / ESC "), "{screen}");
            assert!(screen.contains("Preguntar al asistente"));
            assert!(screen.contains("ASISTENTE"));
            // Fondo panel2 dentro del panel
            let y = (0..h).find(|y| row(&buf, *y).contains("Q / ESC")).unwrap();
            let x = row(&buf, y).chars().position(|c| c == 'Q').unwrap() as u16;
            assert_eq!(buf[(x, y)].bg, fx.theme.signal, "chip kbd");
            assert_eq!(buf[(x - 3, y)].bg, fx.theme.panel2);
        }
    }

    #[test]
    fn ascii_and_small_areas_do_not_panic() {
        let screen = text(&help(120, 40, true));
        assert!(screen.contains(" AYUDA ") && !screen.contains('╱'));
        for (w, h) in SIZES.iter().chain(TINY.iter()) {
            help(*w, *h, false);
            help(*w, *h, true);
        }
        let fx = Fixture::new(false);
        render(10, 10, |f| {
            render_help_overlay(f, Rect::default(), &fx.ctx())
        });
    }

    #[test]
    fn narrow_rows_are_cut_inside_the_panel() {
        let buf = help(40, 10, false);
        for y in 0..10 {
            let r = row(&buf, y);
            assert_eq!(r.chars().count(), 40, "{r}");
        }
        assert!(text(&buf).contains('…'));
    }

    #[test]
    fn addon_view_keys_are_listed() {
        let fx = Fixture::new(false);
        let extra = vec![("g".to_string(), "Galería".to_string())];
        let buf = render(120, 50, |f| {
            render_help_overlay_with(f, f.area(), &fx.ctx(), &extra)
        });
        let screen = text(&buf);
        assert!(
            screen.contains("ADDONS") && screen.contains("Galería"),
            "{screen}"
        );
    }
}
