//! Cuadro "Preguntar a OpenClaw" con el sistema DENNŌ: es el puesto de mando del
//! operador (marco `Plate`). Lo que escribe el operador va en `ink`; lo que dice
//! la IA es una señal (`signal`).

use crate::app::{App, AskPhase};
use crate::collectors::ASK_MAX_CHARS;
use crate::ui::components::footer::key_chips;
use crate::ui::widgets::hud::{
    cell_width, kbd, truncate_cells, FrameVariant, HudFrame, LampState, Scanner, StatusLamp,
};
use crate::ui::Ctx;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph};
use ratatui::Frame;
use std::time::Duration;
use unicode_segmentation::UnicodeSegmentation;

/// Código HUD del cuadro.
const CODE: &str = "AST.Q";

/// Corte duro cada `width` celdas sin partir grafemas (texto que se está
/// escribiendo: los espacios finales importan). Siempre al menos una fila.
pub(crate) fn hard_wrap_cells(s: &str, width: usize) -> Vec<String> {
    let width = width.max(2);
    let mut out = vec![String::new()];
    let mut used = 0;
    for g in s.graphemes(true) {
        let w = cell_width(g);
        if used + w > width && used > 0 {
            out.push(String::new());
            used = 0;
        }
        if let Some(row) = out.last_mut() {
            row.push_str(g);
        }
        used += w;
    }
    out
}

/// Parte `s` en filas de hasta `width` celdas cortando por palabras (una palabra
/// más ancha que la fila se corta por grafemas). Respeta los saltos de línea.
pub(crate) fn wrap_cells(s: &str, width: usize) -> Vec<String> {
    let width = width.max(2);
    let mut out = Vec::new();
    for paragraph in s.split('\n') {
        let mut row = String::new();
        let mut row_w = 0;
        for word in paragraph.split_whitespace() {
            let mut ww = cell_width(word);
            let mut word = word.to_string();
            while ww > width {
                if row_w > 0 {
                    out.push(std::mem::take(&mut row));
                    row_w = 0;
                }
                let mut head = String::new();
                let mut hw = 0;
                let mut rest = String::new();
                for g in word.graphemes(true) {
                    let gw = cell_width(g);
                    if rest.is_empty() && hw + gw <= width {
                        head.push_str(g);
                        hw += gw;
                    } else {
                        rest.push_str(g);
                    }
                }
                if head.is_empty() {
                    break;
                }
                out.push(head);
                word = rest;
                ww = cell_width(&word);
            }
            if word.is_empty() {
                continue;
            }
            if row_w > 0 && row_w + 1 + ww > width {
                out.push(std::mem::take(&mut row));
                row_w = 0;
            }
            if row_w > 0 {
                row.push(' ');
                row_w += 1;
            }
            row.push_str(&word);
            row_w += ww;
        }
        out.push(row);
    }
    out
}

/// `MM:SS` (tope 99:59).
fn mmss(d: Duration) -> String {
    let s = d.as_secs().min(99 * 60 + 59);
    format!("{:02}:{:02}", s / 60, s % 60)
}

/// Línea "Thinking": lámpara PROCESANDO con parpadeo + eco + escáner + tiempo.
fn thinking_line(ctx: &Ctx, elapsed: Option<Duration>) -> Line<'static> {
    let t = ctx.theme;
    let mut spans = StatusLamp::new(LampState::Busy).blink(true).spans(ctx);
    if ctx.jp {
        spans.push(Span::styled(" 処理中", Style::default().fg(t.ink_dim)));
    }
    spans.push(Span::raw("  "));
    spans.extend(Scanner::new(ctx.frame).line(ctx).spans);
    if let Some(e) = elapsed {
        spans.push(Span::styled(
            format!("  {}", mmss(e)),
            Style::default().fg(t.ink_dim),
        ));
        spans.push(Span::styled(
            format!("  {}", ctx.i18n.ask_wait_limit()),
            Style::default().fg(t.ink_dim),
        ));
    }
    Line::from(spans)
}

/// Prefijo de la pregunta del operador.
fn operator_mark(ctx: &Ctx) -> &'static str {
    if ctx.ascii {
        "> "
    } else {
        "› "
    }
}

/// Cuadro modal "Preguntar a OpenClaw": escribir, esperar, leer la respuesta.
pub fn render_ask_modal(f: &mut Frame, area: Rect, app: &App, ctx: &Ctx) {
    let ask = &app.assist.ask;
    let area = area.intersection(f.area());
    if !ask.open || area.width < 20 || area.height < 8 {
        return;
    }
    let i18n = ctx.i18n;
    let t = ctx.theme;
    let ink = Style::default().fg(t.ink);
    let muted = Style::default().fg(t.ink_muted);
    let dim = Style::default().fg(t.ink_dim);

    // Ancho: cómodo para escribir; más grande para leer la respuesta
    let max_w = if ask.phase == AskPhase::Answer {
        100
    } else {
        76
    };
    let width = area
        .width
        .saturating_sub(4)
        .clamp(20, max_w)
        .min(area.width);
    let text_w = (width as usize).saturating_sub(4); // bordes + una columna de margen por lado

    let mut lines: Vec<Line> = Vec::new();
    let mut min_height = 0u16;
    // Filas (relativas al interior) que forman el pozo de la respuesta
    let mut well: Option<(u16, u16)> = None;
    let label = match ask.phase {
        AskPhase::Answer => i18n.ask_answer_title(),
        AskPhase::Failed => i18n.ask_failed_title(),
        _ => i18n.hud_label_ask(),
    };
    let mark = operator_mark(ctx);

    match ask.phase {
        AskPhase::Input => {
            // Entrada: las últimas 3 filas, con cursor que parpadea (1 s encendido, 1 s apagado)
            let cursor_on = (ctx.frame / 4).is_multiple_of(2);
            let cursor = match (cursor_on, ctx.ascii) {
                (false, _) => " ",
                (true, true) => "_",
                (true, false) => "▏",
            };
            let cursor_span = Span::styled(cursor, ctx.theme.signal_style());
            let mark_span = Span::styled(mark, muted.add_modifier(Modifier::BOLD));
            if ask.input.is_empty() {
                lines.push(Line::from(vec![
                    mark_span,
                    cursor_span,
                    Span::styled(format!(" {}", i18n.ask_placeholder()), dim),
                ]));
            } else {
                let rows = hard_wrap_cells(&ask.input, text_w.saturating_sub(3));
                let skip = rows.len().saturating_sub(3);
                let last = rows.len() - 1;
                for (i, row) in rows.into_iter().enumerate().skip(skip) {
                    let mut spans = vec![if i == skip {
                        mark_span.clone()
                    } else {
                        Span::raw("  ")
                    }];
                    spans.push(Span::styled(row, ink.add_modifier(Modifier::BOLD)));
                    if i == last {
                        spans.push(cursor_span.clone());
                    }
                    lines.push(Line::from(spans));
                }
            }

            // Rótulo de sugerencias con el contador n/MAX a la derecha
            let n = ask.input.chars().count();
            let counter = format!("{n}/{ASK_MAX_CHARS}");
            let counter_style = if n * 10 >= ASK_MAX_CHARS * 9 {
                Style::default().fg(t.caution).add_modifier(Modifier::BOLD)
            } else {
                dim
            };
            let quick = truncate_cells(
                &i18n.ask_quick().to_uppercase(),
                text_w.saturating_sub(cell_width(&counter) + 1),
            );
            let gap = text_w.saturating_sub(cell_width(&quick) + cell_width(&counter));
            lines.push(Line::from(""));
            lines.push(Line::from(vec![
                Span::styled(quick, ctx.theme.label_style()),
                Span::raw(" ".repeat(gap)),
                Span::styled(counter, counter_style),
            ]));
            for (i, preset) in i18n.ask_presets().iter().enumerate() {
                let active = ask.preset == Some(i);
                let key = format!("Alt+{}", i + 1);
                let room = text_w.saturating_sub(cell_width(&key) + 4);
                let mut line = Line::from(vec![
                    kbd(&key, ctx),
                    Span::styled(
                        format!(" {}", truncate_cells(preset, room)),
                        if active {
                            ink.add_modifier(Modifier::BOLD)
                        } else {
                            muted
                        },
                    ),
                ]);
                if active {
                    line.style = Style::default().bg(t.selection);
                }
                lines.push(line);
            }
            lines.push(Line::from(""));
            lines.push(Line::from(key_chips(&i18n.ask_hint_input(), ctx)));
        }
        AskPhase::Waiting => {
            let rows = wrap_cells(&ask.question, text_w.saturating_sub(2));
            for (i, row) in rows.into_iter().take(4).enumerate() {
                lines.push(Line::from(vec![
                    Span::styled(
                        if i == 0 { mark } else { "  " },
                        muted.add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(row, ink),
                ]));
            }
            lines.push(Line::from(""));
            lines.push(thinking_line(ctx, ask.started.map(|s| s.elapsed())));
            lines.push(Line::from(""));
            lines.push(Line::from(key_chips(&i18n.ask_hint_waiting(), ctx)));
        }
        AskPhase::Failed => {
            lines.push(StatusLamp::new(LampState::Alert).line(ctx));
            for row in wrap_cells(&ask.error, text_w) {
                lines.push(Line::from(Span::styled(
                    row,
                    Style::default().fg(t.alert).add_modifier(Modifier::BOLD),
                )));
            }
            lines.push(Line::from(""));
            lines.push(Line::from(key_chips(&i18n.ask_hint_failed(), ctx)));
        }
        AskPhase::Answer => {
            // Alto grande para leer: el pozo se desplaza
            let height = area.height.saturating_sub(4).clamp(10, 32).min(area.height);
            min_height = height;
            let inner_h = (height as usize).saturating_sub(2);
            let body_h = inner_h.saturating_sub(2).max(1); // hueco + pie
            let answer_w = text_w.saturating_sub(2).max(2); // margen dentro del pozo

            // Cada turno: pregunta del operador (›) y respuesta de la IA. El último
            // del historial es el turno actual (question/answer)
            let mut rows: Vec<Line> = Vec::new();
            let previous = &ask.history[..ask.history.len().saturating_sub(1)];
            let current = (ask.question.clone(), ask.answer.clone());
            let last = previous.len();
            for (i, (question, answer)) in previous.iter().chain([&current]).enumerate() {
                let is_last = i == last;
                if i > 0 {
                    rows.push(Line::from(""));
                }
                rows.push(Line::from(vec![
                    Span::styled(format!(" {mark}"), muted.add_modifier(Modifier::BOLD)),
                    Span::styled(
                        truncate_cells(question, answer_w.saturating_sub(2)),
                        if is_last { ink } else { muted },
                    ),
                ]));
                let mut text = wrap_cells(answer, answer_w);
                if !is_last && text.len() > 3 {
                    text.truncate(3);
                    let cut = truncate_cells(&text[2], answer_w.saturating_sub(1));
                    text[2] = format!("{}…", cut.trim_end_matches('…'));
                }
                let style = if is_last {
                    Style::default().fg(t.signal)
                } else {
                    muted
                };
                rows.extend(
                    text.into_iter()
                        .map(|r| Line::from(Span::styled(format!(" {r}"), style))),
                );
            }
            let total = rows.len();
            let max_scroll = total.saturating_sub(body_h);
            let scroll = (ask.scroll.get() as usize).min(max_scroll);
            ask.scroll.set(scroll as u16);
            lines.extend(rows.into_iter().skip(scroll).take(body_h));
            well = Some((0, body_h as u16));
            while lines.len() < inner_h.saturating_sub(1) {
                lines.push(Line::from(""));
            }
            let mut hint = key_chips(&i18n.ask_hint_answer(), ctx);
            if max_scroll > 0 {
                let pos = format!("{}-{}/{}", scroll + 1, (scroll + body_h).min(total), total);
                let used: usize = hint.iter().map(|s| cell_width(&s.content)).sum();
                let gap = text_w.saturating_sub(used + cell_width(&pos)).max(2);
                hint.push(Span::raw(" ".repeat(gap)));
                hint.push(Span::styled(pos, dim));
            }
            lines.push(Line::from(hint));
        }
    }

    let height = (lines.len() as u16 + 2).max(min_height).min(area.height);
    let popup = Rect {
        x: area.x + area.width.saturating_sub(width) / 2,
        y: area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    };
    f.render_widget(Clear, popup);
    let interior = HudFrame::new(label)
        .jp("質問")
        .code(CODE)
        .active(ask.phase != AskPhase::Failed)
        .variant(FrameVariant::Plate)
        .render_frame(f, popup, ctx);
    if interior.width < 2 || interior.height == 0 {
        return;
    }
    // Una columna de margen a cada lado
    let text_area = Rect {
        x: interior.x + 1,
        width: interior.width - 2,
        ..interior
    };
    if let Some((start, len)) = well {
        if ctx.paint_bg {
            let well_rect = Rect {
                y: interior.y + start,
                height: len.min(interior.height.saturating_sub(start)),
                ..text_area
            };
            f.buffer_mut()
                .set_style(well_rect, Style::default().bg(t.panel2));
        }
    }
    f.render_widget(Paragraph::new(lines), text_area);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::components::header::test_support::*;
    use std::time::Instant;

    fn modal(app: &App, w: u16, h: u16, ascii: bool) -> String {
        let fx = Fixture::new(ascii);
        let buf = render(w, h, |f| {
            let a = f.area();
            render_ask_modal(f, a, app, &fx.ctx());
        });
        text(&buf)
    }

    fn open_app() -> App {
        let mut app = app();
        app.open_ask();
        app
    }

    #[test]
    fn wrap_helpers_measure_cells() {
        assert_eq!(hard_wrap_cells("", 5), vec![String::new()]);
        assert_eq!(hard_wrap_cells("abcdef", 4), vec!["abcd", "ef"]);
        // CJK: 2 celdas por carácter
        assert_eq!(hard_wrap_cells("日本語です", 4), vec!["日本", "語で", "す"]);
        assert_eq!(wrap_cells("hola que tal", 8), vec!["hola que", "tal"]);
        assert_eq!(wrap_cells("abcdefghij", 4), vec!["abcd", "efgh", "ij"]);
        for row in wrap_cells("日本語のとても長い単語です ok", 6) {
            assert!(cell_width(&row) <= 6, "{row}");
        }
        assert_eq!(mmss(Duration::from_secs(7)), "00:07");
        assert_eq!(mmss(Duration::from_secs(100)), "01:40");
    }

    #[test]
    fn input_phase_shows_plate_label_counter_and_presets() {
        let mut app = open_app();
        app.assist.ask.input = "¿qué pasa?".into();
        let screen = modal(&app, 80, 24, false);
        assert!(screen.contains("PREGUNTAR"), "{screen}");
        assert!(screen.contains("AST.Q"));
        assert!(screen.contains("╱"), "chaflán de la chapa");
        assert!(screen.contains("› ¿qué pasa?▏"), "{screen}");
        assert!(screen.contains("10/500"));
        assert!(screen.contains(" ALT+1 ") && screen.contains(" ALT+4 "));
        assert!(screen.contains("Resumime el día"));
        let ascii = modal(&app, 80, 24, true);
        assert!(ascii.contains("> ¿qué pasa?_"), "{ascii}");
    }

    #[test]
    fn waiting_phase_shows_thinking_with_elapsed_time() {
        let mut app = open_app();
        app.assist.ask.question = "¿Cómo está el homelab?".into();
        app.assist.ask.phase = AskPhase::Waiting;
        app.assist.ask.started = Instant::now().checked_sub(Duration::from_secs(7));
        let screen = modal(&app, 80, 24, false);
        assert!(screen.contains("PROCESANDO"), "{screen}");
        assert!(screen.contains("00:07"), "{screen}");
        assert!(screen.contains("█"), "escáner");
        assert!(screen.contains("› ¿Cómo está el homelab?"));
        app.assist.ask.started = None;
        let screen = modal(&app, 80, 24, false);
        assert!(screen.contains("PROCESANDO") && !screen.contains("00:0"));
    }

    #[test]
    fn answer_phase_marks_operator_and_ai_turns() {
        let mut app = open_app();
        app.assist.ask.history = vec![
            ("preg-uno".into(), "a\nb\nc\nd\ne".into()),
            ("preg-dos".into(), "resp-dos".into()),
        ];
        app.assist.ask.question = "preg-dos".into();
        app.assist.ask.answer = "resp-dos".into();
        app.assist.ask.phase = AskPhase::Answer;
        for (w, h) in [(80, 24), (120, 40)] {
            let screen = modal(&app, w, h, false);
            assert!(screen.contains("RESPUESTA DEL ASISTENTE"));
            assert!(screen.contains("› preg-uno") && screen.contains("› preg-dos"));
            assert!(screen.contains("resp-dos"));
            assert!(
                screen.contains("c…"),
                "anterior recortada a 3 filas:\n{screen}"
            );
            assert!(!screen.contains(" d "), "{screen}");
        }
        // La última respuesta va en signal; la anterior en ink_muted
        let fx = Fixture::new(false);
        let buf = render(80, 24, |f| {
            let a = f.area();
            render_ask_modal(f, a, &app, &fx.ctx());
        });
        let find = |needle: &str| {
            (0..24)
                .find_map(|y| {
                    let r = row(&buf, y);
                    r.find(needle).map(|b| (r[..b].chars().count() as u16, y))
                })
                .unwrap()
        };
        let (x, y) = find("resp-dos");
        assert_eq!(buf[(x, y)].fg, fx.theme.signal);
        assert_eq!(buf[(x, y)].bg, fx.theme.panel2, "pozo");
        let (x, y) = find("c…");
        assert_eq!(buf[(x, y)].fg, fx.theme.ink_muted);
    }

    #[test]
    fn counter_turns_caution_near_the_limit() {
        let mut app = open_app();
        app.assist.ask.input = "x".repeat(460);
        let fx = Fixture::new(false);
        let buf = render(80, 24, |f| {
            let a = f.area();
            render_ask_modal(f, a, &app, &fx.ctx());
        });
        let (x, y) = (0..24)
            .find_map(|y| {
                let r = row(&buf, y);
                r.find("460/500")
                    .map(|b| (r[..b].chars().count() as u16, y))
            })
            .unwrap();
        assert_eq!(buf[(x, y)].fg, fx.theme.caution);
    }

    #[test]
    fn no_panic_on_tiny_areas_in_every_phase() {
        let mut app = open_app();
        app.assist.ask.input = "日本語".repeat(80);
        app.assist.ask.question = "q".into();
        app.assist.ask.answer = "respuesta larga ".repeat(50);
        app.assist.ask.error = "fallo".into();
        for phase in [
            AskPhase::Input,
            AskPhase::Waiting,
            AskPhase::Answer,
            AskPhase::Failed,
        ] {
            app.assist.ask.phase = phase;
            for (w, h) in TINY
                .iter()
                .copied()
                .chain([(20, 8), (21, 9), (80, 24), (120, 40)])
            {
                modal(&app, w, h, false);
                modal(&app, w, h, true);
            }
            let fx = Fixture::new(false);
            render(10, 10, |f| {
                render_ask_modal(f, Rect::default(), &app, &fx.ctx());
            });
        }
    }
}
