//! Dígitos de bloque de 3 filas (reloj del salvapantallas, `TitleCard`).
//!
//! Cada dígito ocupa 3 celdas de ancho y el `:` 1; entre glifos va una celda
//! de separación. Sin estado: el parpadeo del `:` lo decide quien llama.

use ratatui::style::Style;
use ratatui::text::{Line, Span};

pub struct BigClock;

/// Alto de los dígitos en filas.
pub const DIGIT_ROWS: u16 = 3;

impl BigClock {
    /// Compatibilidad: dígitos de bloque Unicode con el `:` siempre visible.
    pub fn render_time(time_str: &str, style: Style) -> Vec<Line<'static>> {
        Self::lines(time_str, style, true, false)
    }

    /// Las 3 filas de `text`. Con `colon_on = false` los `:` quedan en blanco
    /// (mismo ancho, así nada se corre al parpadear). `ascii` usa `#`.
    pub fn lines(text: &str, style: Style, colon_on: bool, ascii: bool) -> Vec<Line<'static>> {
        let mut rows: [String; 3] = Default::default();
        for (i, ch) in text.chars().enumerate() {
            let glyph = if ch == ':' && !colon_on {
                [" ", " ", " "]
            } else {
                Self::glyph(ch, ascii)
            };
            for (row, part) in rows.iter_mut().zip(glyph) {
                if i > 0 {
                    row.push(' ');
                }
                row.push_str(part);
            }
        }
        rows.into_iter()
            .map(|r| Line::from(Span::styled(r, style)))
            .collect()
    }

    /// Ancho en celdas de `text` dibujado con dígitos de bloque.
    pub fn width(text: &str) -> u16 {
        let n = text.chars().count();
        let glyphs: usize = text.chars().map(Self::glyph_width).sum();
        (glyphs + n.saturating_sub(1)) as u16
    }

    fn glyph_width(ch: char) -> usize {
        if ch == ':' || ch == '.' || ch == ' ' {
            1
        } else {
            3
        }
    }

    /// Las 3 filas de un glifo. Caracteres sin dibujo quedan en blanco.
    pub fn glyph(ch: char, ascii: bool) -> [&'static str; 3] {
        if ascii {
            return match ch {
                '0' => ["###", "# #", "###"],
                '1' => [" # ", " # ", " # "],
                '2' => ["###", " ##", "## "],
                '3' => ["###", " ##", "###"],
                '4' => ["# #", "###", "  #"],
                '5' => ["###", "## ", " ##"],
                '6' => ["#  ", "###", "###"],
                '7' => ["###", "  #", "  #"],
                '8' => ["###", "###", "###"],
                '9' => ["###", "###", "  #"],
                ':' => [" ", "o", "o"],
                '.' => [" ", " ", "o"],
                '-' => ["   ", "---", "   "],
                ' ' => [" ", " ", " "],
                _ => ["   ", "   ", "   "],
            };
        }
        match ch {
            '0' => ["█▀█", "█ █", "█▄█"],
            '1' => [" █ ", " █ ", " █ "],
            '2' => ["▀▀█", "█▀▀", "█▄▄"],
            '3' => ["▀▀█", " ▀█", "▄▄█"],
            '4' => ["█ █", "█▀█", "  █"],
            '5' => ["█▀▀", "▀▀█", "▄▄█"],
            '6' => ["█▀▀", "█▀█", "█▄█"],
            '7' => ["▀▀█", "  █", "  █"],
            '8' => ["█▀█", "█▀█", "█▄█"],
            '9' => ["█▀█", "▀▀█", "  █"],
            ':' => [" ", "●", "●"],
            '.' => [" ", " ", "▄"],
            '-' => ["   ", "▀▀▀", "   "],
            ' ' => [" ", " ", " "],
            _ => ["   ", "   ", "   "],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::widgets::hud::cell_width;

    fn text(lines: &[Line]) -> Vec<String> {
        lines
            .iter()
            .map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect())
            .collect()
    }

    #[test]
    fn width_matches_rendered_rows() {
        for s in ["21:30:15", "304", "0", "01:20", ""] {
            for ascii in [false, true] {
                let rows = text(&BigClock::lines(s, Style::default(), true, ascii));
                assert_eq!(rows.len(), 3);
                for r in &rows {
                    assert_eq!(cell_width(r), BigClock::width(s) as usize, "{s:?} {r:?}");
                }
            }
        }
        assert_eq!(BigClock::width("21:30"), 3 + 1 + 3 + 1 + 1 + 1 + 3 + 1 + 3);
    }

    #[test]
    fn colon_blinks_without_shifting() {
        let on = text(&BigClock::lines("12:34", Style::default(), true, false));
        let off = text(&BigClock::lines("12:34", Style::default(), false, false));
        assert!(on[1].contains('●') && !off[1].contains('●'));
        for (a, b) in on.iter().zip(&off) {
            assert_eq!(cell_width(a), cell_width(b));
        }
    }

    #[test]
    fn ascii_glyphs_are_ascii() {
        let rows = text(&BigClock::lines(
            "0123456789:",
            Style::default(),
            true,
            true,
        ));
        assert!(rows.iter().all(|r| r.is_ascii()), "{rows:?}");
    }

    #[test]
    fn legacy_render_time_keeps_three_rows() {
        let rows = text(&BigClock::render_time("21:30:15", Style::default()));
        assert_eq!(rows.len(), 3);
        assert!(rows[0].starts_with("▀▀█"));
    }
}
