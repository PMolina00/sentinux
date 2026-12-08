//! Editor de configuración (`c` en el dashboard): chapa `SYS.CFG`, una fila
//! por campo de [`config_form::FIELDS`] y los botones al final.
//!
//! Estado visible: cabecera con `N CAMBIOS SIN GUARDAR`, `*` y valor anterior
//! en cada campo cambiado, etiqueta de cómo se aplica (VIVO / AL GUARDAR /
//! CTRL+R), marca de validación por campo y una línea de estado con lámpara
//! (GUARDANDO → APLICADO, ERROR, CONFIRMAR). `L` abre el registro de avisos.
//! La vista se dibuja con el tema/iconos/idioma del borrador (vista previa).

use crate::app::{App, ConfigState};
use crate::ui::config_form::{self, Button, Kind, Value, FIELDS};
use crate::ui::widgets::hud::{
    cell_width, kbd, truncate_cells, FrameVariant, HudFrame, LampState, Scanner, StatusLamp,
};
use crate::ui::Ctx;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::Frame;

/// Ancho máximo del formulario.
const MAX_WIDTH: u16 = 110;
/// Ancho interior a partir del cual se muestra la columna "cómo se aplica".
const TAG_MIN_WIDTH: usize = 76;
/// … y el valor anterior de los campos cambiados (`era: sec9`).
const WAS_MIN_WIDTH: usize = 92;
/// Celdas reservadas a la derecha para el valor (la etiqueta de cómo se
/// aplica queda a la izquierda de esta zona).
const VALUE_COL: usize = 30;

pub fn render_config_view(f: &mut Frame, area: Rect, app: &App, ctx: &Ctx) {
    render_config_ctx(f.buffer_mut(), area, app, ctx);
}

fn spans_width(spans: &[Span]) -> usize {
    spans.iter().map(|s| cell_width(&s.content)).sum()
}

/// `‹ sec9 ›` en signal (ASCII `< sec9 >`).
fn list_spans(v: &str, ctx: &Ctx) -> Vec<Span<'static>> {
    let (l, r) = if ctx.ascii {
        ("<", ">")
    } else {
        ("‹", "›")
    };
    vec![Span::styled(
        format!("{l} {v} {r}"),
        Style::default()
            .fg(ctx.theme.signal)
            .add_modifier(Modifier::BOLD),
    )]
}

/// Interruptor de dos celdas `[ OFF │ ON ]`: la posición actual invertida
/// (`on_signal` sobre `signal`), la otra en `ink_dim`.
pub(crate) fn switch_spans(on: bool, ctx: &Ctx) -> Vec<Span<'static>> {
    let t = ctx.theme;
    let lit = Style::default()
        .fg(t.on_signal)
        .bg(t.signal)
        .add_modifier(Modifier::BOLD);
    let dark = Style::default().fg(t.ink_dim);
    let bar = if ctx.ascii { "|" } else { "│" };
    vec![
        Span::styled("[", dark),
        Span::styled(" OFF ", if on { dark } else { lit }),
        Span::styled(bar, Style::default().fg(t.line)),
        Span::styled(" ON ", if on { lit } else { dark }),
        Span::styled("]", dark),
    ]
}

/// Seis celdas `██` con signal, data, caution, alert, nominal e ink del tema
/// (resuelto desde el registro: incluye los temas de usuario).
fn swatch_spans(name: &str, app: &App, ctx: &Ctx) -> Vec<Span<'static>> {
    let th = app.theme_registry().resolve(
        name,
        crate::ui::theme::DimLevel::None,
        false,
        ctx.color_mode,
    );
    let block = if ctx.ascii { "##" } else { "██" };
    [th.signal, th.data, th.caution, th.alert, th.nominal, th.ink]
        .into_iter()
        .map(|c| Span::styled(block, Style::default().fg(c)))
        .collect()
}

fn value_text(v: &Value) -> String {
    match v {
        Value::Text(s) => s.clone(),
        Value::Bool(true) => "ON".into(),
        Value::Bool(false) => "OFF".into(),
    }
}

pub(crate) fn render_config_ctx(buf: &mut Buffer, area: Rect, app: &App, ctx: &Ctx) {
    let area = area.intersection(buf.area);
    if area.width == 0 || area.height == 0 {
        return;
    }
    let (body, footer) = if area.height >= 4 {
        (
            Rect {
                height: area.height - 1,
                ..area
            },
            Some(Rect {
                y: area.bottom() - 1,
                height: 1,
                ..area
            }),
        )
    } else {
        (area, None)
    };
    let w = body.width.min(MAX_WIDTH);
    let frame_area = Rect {
        x: body.x + (body.width - w) / 2,
        width: w,
        ..body
    };
    let ruler = frame_area.height >= 24;
    let label = if app.show_notices {
        ctx.i18n.notices_title()
    } else {
        ctx.i18n.hud_label_config()
    };
    let inner = HudFrame::new(label)
        .jp("設定")
        .code("SYS.CFG")
        .variant(FrameVariant::Plate)
        .active(true)
        .ruler(ruler)
        .render(buf, frame_area, ctx);

    if inner.width > 0 && inner.height > 0 {
        if app.show_notices {
            render_notices(buf, inner, app, ctx);
        } else {
            render_form(buf, inner, app, ctx);
        }
    }

    if let Some(row) = footer {
        render_footer_keys(buf, row, ctx);
    }
}

fn render_footer_keys(buf: &mut Buffer, row: Rect, ctx: &Ctx) {
    let t = ctx.theme;
    let words = ctx.i18n.config_key_words();
    let extra = ctx.i18n.config_key_words_extra();
    let keys: [&str; 8] = if ctx.ascii {
        ["J/K", "H/L", "ENTER", "S", "ESC", "R", "CTRL+R", "L"]
    } else {
        ["↑↓", "←→", "ENTER", "S", "ESC", "R", "CTRL+R", "L"]
    };
    let all_words = words.iter().chain(extra.iter());
    let mut spans: Vec<Span<'static>> = Vec::new();
    let max = row.width as usize;
    for (k, word) in keys.iter().zip(all_words) {
        let group = vec![
            kbd(k, ctx),
            Span::styled(format!(" {word}"), Style::default().fg(t.ink_dim)),
        ];
        let gap = if spans.is_empty() { 0 } else { 2 };
        if spans_width(&spans) + gap + spans_width(&group) > max {
            break;
        }
        if gap > 0 {
            spans.push(Span::raw("  "));
        }
        spans.extend(group);
    }
    let used = spans_width(&spans) as u16;
    let x = row.x + (row.width - used.min(row.width)) / 2;
    buf.set_line(x, row.y, &Line::from(spans), row.width - (x - row.x));
}

fn render_form(buf: &mut Buffer, inner: Rect, app: &App, ctx: &Ctx) {
    let rows_total = config_form::rows();
    let sel = app.config_selected_idx.min(rows_total - 1);
    let reg = app.theme_registry();
    let issues = config_form::validate(&app.config_draft, &reg, ctx.i18n);
    let changed = config_form::changed(&app.config_draft, &app.config);

    // Cabecera (contador de cambios) y línea de estado: una fila cada una si hay alto
    let header_rows = u16::from(inner.height >= 6);
    let status_rows = u16::from(inner.height >= 3);
    if header_rows == 1 {
        render_header(buf, inner, changed.len(), app, ctx);
    }
    let list = Rect {
        y: inner.y + header_rows,
        height: inner.height.saturating_sub(header_rows + status_rows),
        ..inner
    };
    let avail = list.height as usize;
    if avail > 0 {
        // Con lugar, una fila en blanco entre opciones; si no, se desplaza para
        // que la seleccionada siempre se vea
        let step = if avail >= rows_total * 2 { 2 } else { 1 };
        let visible = (avail / step).clamp(1, rows_total);
        let first = sel.saturating_sub(visible - 1).min(rows_total - visible);
        for (slot, idx) in (first..first + visible).enumerate() {
            let y = list.y + (slot * step) as u16 + u16::from(step == 2 && avail > rows_total * 2);
            if y >= list.bottom() {
                break;
            }
            let issue = issues.iter().find(|i| i.field == idx);
            render_row(
                buf,
                list,
                y,
                idx,
                idx == sel,
                changed.contains(&idx),
                issue,
                app,
                ctx,
            );
        }
    }
    if status_rows == 1 {
        let issue = issues.iter().find(|i| i.field == sel);
        render_status(buf, inner, sel, issue, app, ctx);
    }
}

fn render_header(buf: &mut Buffer, inner: Rect, dirty: usize, app: &App, ctx: &Ctx) {
    let t = ctx.theme;
    let text = ctx.i18n.cfg_dirty(dirty);
    let mut spans = if dirty > 0 {
        StatusLamp::new(LampState::Caution).word(text).spans(ctx)
    } else {
        vec![Span::styled(text, Style::default().fg(t.ink_dim))]
    };
    let n = app.notices.len();
    if n > 0 {
        let right = format!("  L {} ({n})", ctx.i18n.config_key_words_extra()[1]);
        if spans_width(&spans) + cell_width(&right) + 2 < inner.width as usize {
            let x = inner.right() - cell_width(&right) as u16 - 1;
            buf.set_stringn(
                x,
                inner.y,
                &right,
                right.len(),
                Style::default().fg(t.ink_dim),
            );
        }
    }
    spans.insert(0, Span::raw(" "));
    buf.set_line(inner.x, inner.y, &Line::from(spans), inner.width);
}

#[allow(clippy::too_many_arguments)]
fn render_row(
    buf: &mut Buffer,
    list: Rect,
    y: u16,
    idx: usize,
    selected: bool,
    changed: bool,
    issue: Option<&config_form::Issue>,
    app: &App,
    ctx: &Ctx,
) {
    let t = ctx.theme;
    let w = list.width as usize;
    if selected {
        buf.set_style(
            Rect {
                y,
                height: 1,
                ..list
            },
            Style::default().bg(t.selection),
        );
        let mark = if ctx.ascii { ">" } else { "▸" };
        buf.set_stringn(
            list.x,
            y,
            mark,
            w,
            Style::default().fg(t.signal).add_modifier(Modifier::BOLD),
        );
    }

    let (label, value_spans, tag) = match config_form::button_at(idx) {
        Some(b) => {
            let label = match b {
                Button::Save => ctx.i18n.btn_save_config(),
                Button::Discard => ctx.i18n.btn_discard_config(),
                Button::Reload => ctx.i18n.btn_reload_config(),
                Button::Reexec => ctx.i18n.btn_reexec(),
            };
            (label, Vec::new(), None)
        }
        None => {
            let f = &FIELDS[idx];
            let value = (f.value)(&app.config_draft);
            let mut spans = match (&value, f.kind) {
                (Value::Bool(on), _) => switch_spans(*on, ctx),
                (Value::Text(v), Kind::Theme) => {
                    let mut s = swatch_spans(v, app, ctx);
                    s.push(Span::raw(" "));
                    s.extend(list_spans(v, ctx));
                    // Sin ancho para la muestra de colores, queda solo el nombre
                    if spans_width(&s) + 12 > w.saturating_sub(3) {
                        s = list_spans(v, ctx);
                    }
                    s
                }
                (Value::Text(v), _) => list_spans(v, ctx),
            };
            if changed {
                let mut pre = vec![Span::styled(
                    "* ",
                    Style::default().fg(t.caution).add_modifier(Modifier::BOLD),
                )];
                if w >= WAS_MIN_WIDTH {
                    let was = value_text(&(f.value)(&app.config));
                    pre.insert(
                        0,
                        Span::styled(
                            format!("{} {}  ", ctx.i18n.cfg_was(), truncate_cells(&was, 12)),
                            Style::default().fg(t.ink_dim),
                        ),
                    );
                }
                pre.extend(spans);
                spans = pre;
            }
            if let Some(i) = issue {
                let (glyph, color) = match (i.blocking, ctx.ascii) {
                    (true, false) => ("✕ ", t.alert),
                    (true, true) => ("X ", t.alert),
                    (false, false) => ("▲ ", t.caution),
                    (false, true) => ("! ", t.caution),
                };
                spans.insert(
                    0,
                    Span::styled(
                        glyph,
                        Style::default().fg(color).add_modifier(Modifier::BOLD),
                    ),
                );
            }
            ((f.label)(ctx.i18n), spans, Some(f.apply))
        }
    };

    let vw = spans_width(&value_spans);
    // Columna de "cómo se aplica" en una posición fija (alineada entre filas)
    // a la izquierda de la zona de valores; si el valor es más ancho, pegada a él
    let tag_w = 11usize;
    let tag = tag.filter(|_| w >= TAG_MIN_WIDTH);
    let tag_x = tag.map(|_| {
        let col = if w >= WAS_MIN_WIDTH {
            VALUE_COL + 8
        } else {
            VALUE_COL
        };
        let fixed = w.saturating_sub(1 + col + tag_w);
        fixed.min(w.saturating_sub(1 + vw + 1 + tag_w))
    });
    if let (Some(apply), Some(x)) = (tag, tag_x) {
        buf.set_stringn(
            list.x + x as u16,
            y,
            ctx.i18n.cfg_apply_tag(apply),
            tag_w - 1,
            Style::default().fg(t.ink_dim),
        );
    }

    let label_style = match config_form::button_at(idx) {
        Some(Button::Save) => Style::default().fg(t.signal).add_modifier(Modifier::BOLD),
        Some(Button::Reexec) => Style::default().fg(t.caution),
        _ => Style::default().fg(t.ink_muted),
    };
    let label_x = 2usize;
    let room = match tag_x {
        Some(x) => x.saturating_sub(label_x + 1),
        None => w
            .saturating_sub(label_x + 1)
            .saturating_sub(if vw > 0 { vw + 2 } else { 0 }),
    };
    let text = truncate_cells(&label.to_uppercase(), room);
    if label_x < w {
        buf.set_stringn(list.x + label_x as u16, y, &text, room, label_style);
    }

    if vw > 0 && vw + label_x < w {
        let x = list.x + (w - 1 - vw) as u16;
        buf.set_line(x, y, &Line::from(value_spans), vw as u16);
    }
}

/// Línea de estado: resultado de la última acción, confirmación pendiente,
/// problema del campo elegido o cómo se aplica.
fn render_status(
    buf: &mut Buffer,
    inner: Rect,
    sel: usize,
    issue: Option<&config_form::Issue>,
    app: &App,
    ctx: &Ctx,
) {
    let t = ctx.theme;
    let i18n = ctx.i18n;
    let msg = app.config_status_message.as_deref().unwrap_or("");
    let msg = msg.trim_start_matches(['✓', '✗']).trim();
    let (state, word, text): (LampState, &str, String) = match app.config_state {
        ConfigState::Saving | ConfigState::Applying => {
            (LampState::Busy, i18n.cfg_lamp_saving(), msg.to_string())
        }
        ConfigState::Applied(_) | ConfigState::Reloaded(_) => {
            (LampState::Nominal, i18n.cfg_lamp_applied(), msg.to_string())
        }
        ConfigState::Failed => (LampState::Alert, i18n.cfg_lamp_error(), msg.to_string()),
        ConfigState::ConfirmDiscard(_) | ConfigState::ConfirmReexec(_) => {
            (LampState::Caution, i18n.cfg_lamp_confirm(), msg.to_string())
        }
        ConfigState::Reexecuting => (LampState::Busy, i18n.cfg_reexecuting(), String::new()),
        ConfigState::Idle => match issue {
            Some(i) if i.blocking => (LampState::Alert, i18n.cfg_lamp_error(), i.msg.clone()),
            Some(i) => (LampState::Caution, i18n.cfg_lamp_warning(), i.msg.clone()),
            None => {
                // Sin nada que informar: cómo se aplica el campo elegido
                let y = inner.bottom() - 1;
                if let Some(f) = FIELDS.get(sel) {
                    let hint = format!(
                        " {} · {}",
                        i18n.cfg_apply_tag(f.apply),
                        i18n.cfg_apply_hint(f.apply)
                    );
                    let room = (inner.width as usize).saturating_sub(1);
                    buf.set_stringn(
                        inner.x,
                        y,
                        truncate_cells(&hint, room),
                        room,
                        Style::default().fg(t.ink_dim),
                    );
                }
                return;
            }
        },
    };
    let mut spans = StatusLamp::new(state).word(word).spans(ctx);
    if matches!(
        app.config_state,
        ConfigState::Saving | ConfigState::Applying
    ) {
        spans.push(Span::raw(" "));
        spans.extend(Scanner::new(ctx.frame).line(ctx).spans);
    }
    let used = spans_width(&spans) + 2;
    let room = (inner.width as usize).saturating_sub(used + 1);
    if !text.is_empty() {
        spans.push(Span::styled(
            format!(" {}", truncate_cells(&text, room)),
            Style::default().fg(t.ink),
        ));
    }
    buf.set_line(
        inner.x + 1,
        inner.bottom() - 1,
        &Line::from(spans),
        inner.width.saturating_sub(1),
    );
}

/// Registro de avisos de ejecución (más nuevo arriba).
fn render_notices(buf: &mut Buffer, inner: Rect, app: &App, ctx: &Ctx) {
    let t = ctx.theme;
    let w = inner.width as usize;
    if app.notices.is_empty() {
        buf.set_stringn(
            inner.x + 1,
            inner.y,
            ctx.i18n.notices_empty(),
            w.saturating_sub(1),
            t.stale_style(),
        );
        return;
    }
    for (row, (at, msg)) in app
        .notices
        .iter()
        .rev()
        .take(inner.height as usize)
        .enumerate()
    {
        let y = inner.y + row as u16;
        let stamp = at.format("%H:%M:%S").to_string();
        let room = w.saturating_sub(stamp.len() + 3);
        let line = Line::from(vec![
            Span::styled(format!(" {stamp} "), Style::default().fg(t.ink_dim)),
            Span::styled(truncate_cells(msg, room), Style::default().fg(t.ink)),
        ]);
        buf.set_line(inner.x, y, &line, inner.width);
    }
}

/// Pantalla breve de RECARGANDO… mientras el bucle reejecuta el binario.
pub fn render_reloading(buf: &mut Buffer, area: Rect, ctx: &Ctx) {
    let area = area.intersection(buf.area);
    if area.width < 10 || area.height < 5 {
        return;
    }
    let w = area.width.min(60);
    let h = 7.min(area.height);
    let r = Rect {
        x: area.x + (area.width - w) / 2,
        y: area.y + (area.height - h) / 2,
        width: w,
        height: h,
    };
    for y in r.top()..r.bottom() {
        for x in r.left()..r.right() {
            if let Some(c) = buf.cell_mut((x, y)) {
                c.reset();
                if ctx.paint_bg {
                    c.set_bg(ctx.theme.panel);
                }
            }
        }
    }
    let inner = HudFrame::new(ctx.i18n.reloading_title())
        .code("SYS.RLD")
        .variant(FrameVariant::Plate)
        .active(true)
        .render(buf, r, ctx);
    if inner.height == 0 {
        return;
    }
    let mut spans = StatusLamp::new(LampState::Busy)
        .word(ctx.i18n.cfg_reexecuting())
        .spans(ctx);
    spans.push(Span::raw(" "));
    spans.extend(Scanner::new(ctx.frame).line(ctx).spans);
    buf.set_line(
        inner.x + 1,
        inner.y,
        &Line::from(spans),
        inner.width.saturating_sub(1),
    );
    if inner.height >= 3 {
        buf.set_stringn(
            inner.x + 1,
            inner.y + 2,
            truncate_cells(ctx.i18n.reloading_body(), inner.width as usize - 1),
            inner.width as usize - 1,
            Style::default().fg(ctx.theme.ink_muted),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::ViewMode;
    use crate::i18n::I18n;
    use crate::ui::components::header::test_support::{self as ts, row, text, Fixture};
    use crate::ui::theme::Theme;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    const SIZES: [(u16, u16); 4] = [(80, 24), (120, 40), (170, 48), (227, 54)];

    fn config_app() -> App {
        let mut app = ts::app();
        app.view_mode = ViewMode::Config;
        app.config.theme = "sec9".into();
        app.config.brightness.enabled = true;
        app.config.addons.enabled = false;
        app.config_draft = app.config.clone();
        app
    }

    fn draw(app: &App, ascii: bool, w: u16, h: u16) -> Buffer {
        let fx = Fixture::new(ascii);
        ts::render(w, h, |f| {
            let area = f.area();
            render_config_ctx(f.buffer_mut(), area, app, &fx.ctx());
        })
    }

    fn line_of<'a>(s: &'a str, needle: &str) -> &'a str {
        s.lines()
            .find(|l| l.contains(needle))
            .unwrap_or_else(|| panic!("falta {needle}\n{s}"))
    }

    fn key(app: &mut App, code: KeyCode) {
        app.handle_key_event(KeyEvent::new(code, KeyModifiers::NONE));
    }

    #[test]
    fn plate_rows_switches_and_lists() {
        let app = config_app();
        for (w, h) in SIZES {
            let s = text(&draw(&app, false, w, h));
            assert!(
                s.contains("CONFIGURACIÓN") && s.contains("SYS.CFG"),
                "{w}x{h}\n{s}"
            );
            assert!(s.contains('╱'), "chaflán de la chapa\n{s}");
            assert!(line_of(&s, "SIN CAMBIOS").contains("SIN CAMBIOS"));
            if h >= 40 {
                assert!(line_of(&s, "TEMA VISUAL").contains("‹ sec9 ›"), "{s}");
                assert!(line_of(&s, "IDIOMA").contains("‹ es ›"));
                assert!(line_of(&s, "CONTROL DE BRILLO").contains("[ OFF │ ON ]"));
                assert!(line_of(&s, "EJECUTAR SCRIPTS").contains("[ OFF │ ON ]"));
                assert!(
                    line_of(&s, "BRILLO EN MODO ACTIVO").contains("‹ 080 % ›"),
                    "{s}"
                );
                assert!(
                    s.contains("GUARDAR Y APLICAR")
                        && s.contains("DESCARTAR")
                        && s.contains("RELEER CONFIG.YAML")
                        && s.contains("REINICIAR (CTRL+R"),
                    "{s}"
                );
                assert!(line_of(&s, "TEMA VISUAL").contains("VIVO"), "{s}");
                assert!(
                    line_of(&s, "CONTROL DE BRILLO").contains("AL GUARDAR"),
                    "{s}"
                );
            }
            assert!(s.contains("ESC") && s.contains("VOLVER"), "pie\n{s}");
        }
    }

    #[test]
    fn values_are_right_aligned_and_selected_row_marked() {
        let mut app = config_app();
        app.config_selected_idx = 1;
        let fx = Fixture::new(false);
        let buf = draw(&app, false, 120, 40);
        let s = text(&buf);
        let lines: Vec<&str> = s.lines().collect();
        let y = lines
            .iter()
            .position(|l| l.contains("TEMA VISUAL"))
            .unwrap() as u16;
        let r = row(&buf, y);
        assert!(r.contains('▸'), "{r}");
        // El borde derecho, un espacio y el valor
        let trimmed: String = r.trim_end().chars().rev().skip(2).collect();
        assert!(trimmed.starts_with('›'), "{r}");
        let mx = r.chars().position(|c| c == '▸').unwrap() as u16;
        assert_eq!(buf[(mx, y)].fg, fx.theme.signal);
        assert_eq!(buf[(mx + 5, y)].bg, fx.theme.selection);
        let y2 = lines.iter().position(|l| l.contains("IDIOMA")).unwrap() as u16;
        assert!(!row(&buf, y2).contains('▸'));
        assert_ne!(buf[(mx + 5, y2)].bg, fx.theme.selection);
    }

    #[test]
    fn switch_lit_cell_is_inverted_signal() {
        let app = config_app();
        let fx = Fixture::new(false);
        let buf = draw(&app, false, 120, 40);
        let s = text(&buf);
        let y = s
            .lines()
            .position(|l| l.contains("CONTROL DE BRILLO"))
            .unwrap() as u16;
        let r = row(&buf, y);
        let x = r.chars().position(|c| c == '[').unwrap() as u16;
        assert_eq!(buf[(x + 2, y)].fg, fx.theme.ink_dim);
        assert_eq!(buf[(x + 8, y)].bg, fx.theme.signal);
        assert_eq!(buf[(x + 8, y)].fg, fx.theme.on_signal);
        let y = s
            .lines()
            .position(|l| l.contains("EJECUTAR SCRIPTS"))
            .unwrap() as u16;
        let x = row(&buf, y).chars().position(|c| c == '[').unwrap() as u16;
        assert_eq!(
            buf[(x + 2, y)].bg,
            fx.theme.signal,
            "OFF es la posición actual"
        );
    }

    #[test]
    fn theme_swatch_uses_the_draft_theme_colors() {
        let mut app = config_app();
        for name in ["sec9", "bebop", "claro"] {
            app.config_draft.theme = name.into();
            let buf = draw(&app, false, 120, 40);
            let s = text(&buf);
            let y = s.lines().position(|l| l.contains("TEMA VISUAL")).unwrap() as u16;
            let r = row(&buf, y);
            assert!(r.contains("████████████ ‹"), "{r}");
            let x = r.chars().position(|c| c == '█').unwrap() as u16;
            let th = Theme::get(name, false);
            let expect = [th.signal, th.data, th.caution, th.alert, th.nominal, th.ink];
            for (i, c) in expect.iter().enumerate() {
                assert_eq!(buf[(x + 2 * i as u16, y)].fg, *c, "{name} muestra {i}");
            }
        }
    }

    #[test]
    fn changed_fields_are_marked_and_counted() {
        let mut app = config_app();
        app.config_draft.theme = "nord".into();
        app.config_draft.addons.enabled = true;
        let s = text(&draw(&app, false, 120, 40));
        assert!(s.contains("2 CAMBIOS SIN GUARDAR"), "{s}");
        let theme_row = line_of(&s, "TEMA VISUAL");
        assert!(
            theme_row.contains("* ") && theme_row.contains("era sec9"),
            "{theme_row}"
        );
        assert!(line_of(&s, "EJECUTAR SCRIPTS").contains("* "));
        assert!(!line_of(&s, "IDIOMA").contains("* "));
        // A 80 columnas no entra "era", pero sí la marca
        let s = text(&draw(&app, false, 80, 40));
        assert!(
            line_of(&s, "TEMA").contains("* ") && !s.contains("era sec9"),
            "{s}"
        );
    }

    #[test]
    fn invalid_field_blocks_save_and_shows_message() {
        let mut app = config_app();
        app.config_draft.brightness.active_percent = 20;
        app.config_draft.brightness.standby_percent = 40;
        key(&mut app, KeyCode::Char('s'));
        assert_eq!(app.config_state, ConfigState::Failed);
        assert_eq!(
            app.config_selected_idx,
            config_form::field_index("brightness.standby_percent").unwrap()
        );
        let s = text(&draw(&app, false, 120, 40));
        assert!(line_of(&s, "BRILLO EN SALVAPANTALLA").contains('✕'), "{s}");
        assert!(
            s.contains("● ERROR") && s.contains("no puede superar"),
            "{s}"
        );
    }

    #[test]
    fn save_goes_saving_then_applied_with_toast() {
        let d = std::env::temp_dir().join(format!("sentinux-cfgview-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&d);
        let mut app = config_app();
        app.config_path = d.join("config.yaml");
        app.config_draft.theme = "nord".into();
        key(&mut app, KeyCode::Char('s'));
        assert_eq!(app.config_state, ConfigState::Saving);
        assert_eq!(app.config.theme, "sec9", "todavía no se guardó");
        let s = text(&draw(&app, false, 120, 40));
        assert!(s.contains("● GUARDANDO"), "{s}");
        // Tick: se guarda y aplica; el bucle relanza colectores -> APLICADO
        app.check_idle_timeout();
        assert_eq!(app.config.theme, "nord");
        assert_eq!(app.config_state, ConfigState::Applying);
        assert!(app.take_collectors_restart());
        assert!(matches!(app.config_state, ConfigState::Applied(_)));
        assert!(app.assist.toast.as_ref().unwrap().text.contains("APLICADO"));
        let s = text(&draw(&app, false, 120, 40));
        assert!(s.contains("● APLICADO") && s.contains("SIN CAMBIOS"), "{s}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn esc_with_changes_asks_before_discarding() {
        let mut app = config_app();
        app.config_draft.theme = "nord".into();
        key(&mut app, KeyCode::Esc);
        assert_eq!(app.view_mode, ViewMode::Config, "no sale");
        assert!(matches!(app.config_state, ConfigState::ConfirmDiscard(_)));
        let s = text(&draw(&app, false, 120, 40));
        assert!(
            s.contains("● CONFIRMAR") && s.contains("1 cambio(s) sin guardar"),
            "{s}"
        );
        // Otra tecla cancela la confirmación
        key(&mut app, KeyCode::Down);
        assert_eq!(app.config_state, ConfigState::Idle);
        key(&mut app, KeyCode::Esc);
        key(&mut app, KeyCode::Esc);
        assert_eq!(app.view_mode, ViewMode::Dashboard);
        assert_eq!(app.config_draft.theme, "sec9", "descartado");
        // Sin cambios sale directo
        let mut app = config_app();
        key(&mut app, KeyCode::Esc);
        assert_eq!(app.view_mode, ViewMode::Dashboard);
    }

    #[test]
    fn ctrl_r_needs_double_press_and_shows_reloading() {
        let mut app = config_app();
        let ctrl_r = KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL);
        app.handle_key_event(ctrl_r);
        if cfg!(unix) {
            assert!(matches!(app.config_state, ConfigState::ConfirmReexec(_)));
            assert!(!app.take_reexec_request());
            app.handle_key_event(ctrl_r);
            assert_eq!(app.config_state, ConfigState::Reexecuting);
            // Teclas bloqueadas mientras tanto
            key(&mut app, KeyCode::Esc);
            assert_eq!(app.view_mode, ViewMode::Config);
            app.check_idle_timeout();
            assert!(app.take_reexec_request());
        } else {
            assert_eq!(app.config_state, ConfigState::Failed);
            assert!(app
                .config_status_message
                .as_deref()
                .unwrap()
                .contains("Linux"));
        }
        let fx = Fixture::new(false);
        let s = text(&ts::render(80, 24, |f| {
            let a = f.area();
            render_reloading(f.buffer_mut(), a, &fx.ctx())
        }));
        assert!(s.contains("RECARGANDO…") && s.contains("SYS.RLD"), "{s}");
    }

    #[test]
    fn notices_panel_lists_newest_first() {
        let mut app = config_app();
        app.log_notice("primero".into());
        app.log_notice("segundo".into());
        let s = text(&draw(&app, false, 120, 40));
        assert!(s.contains("L REGISTRO (2)"), "{s}");
        app.handle_key_event(KeyEvent::new(KeyCode::Char('L'), KeyModifiers::SHIFT));
        assert!(app.show_notices);
        let s = text(&draw(&app, false, 120, 40));
        assert!(s.contains("REGISTRO DE AVISOS"), "{s}");
        let a = s.find("segundo").unwrap();
        let b = s.find("primero").unwrap();
        assert!(a < b, "más nuevo arriba\n{s}");
        key(&mut app, KeyCode::Esc);
        assert!(!app.show_notices && app.view_mode == ViewMode::Config);
    }

    #[test]
    fn selection_stays_visible_when_scrolling() {
        let mut app = config_app();
        app.config_selected_idx = config_form::rows() - 1;
        let s = text(&draw(&app, false, 80, 12));
        assert!(line_of(&s, "REINICIAR").contains('▸'), "{s}");
        app.config_selected_idx = 0;
        let s = text(&draw(&app, false, 80, 12));
        assert!(line_of(&s, "IDIOMA").contains('▸'), "{s}");
    }

    #[test]
    fn ascii_mode() {
        let mut app = config_app();
        app.config_selected_idx = 1;
        let s = text(&draw(&app, true, 80, 40));
        assert!(s.contains("[ OFF | ON ]"), "{s}");
        assert!(s.contains("< sec9 >") && s.contains("############"), "{s}");
        assert!(line_of(&s, "TEMA").contains('>'), "{s}");
        assert!(s.contains("J/K") && s.contains("H/L"), "{s}");
        assert!(
            !s.contains('│') && !s.contains('█') && !s.contains('▸'),
            "{s}"
        );
    }

    #[test]
    fn english_labels() {
        let mut app = config_app();
        app.config.language = "en".into();
        app.config_draft.language = "en".into();
        let fx = Fixture {
            i18n: I18n::new("en"),
            ..Fixture::new(false)
        };
        let buf = ts::render(80, 40, |f| {
            let area = f.area();
            render_config_ctx(f.buffer_mut(), area, &app, &fx.ctx());
        });
        let s = text(&buf);
        assert!(s.contains("SETTINGS") && s.contains("COLOR THEME"), "{s}");
        assert!(s.contains("NAVIGATE") && s.contains("NO CHANGES"), "{s}");
    }

    #[test]
    fn no_panic_on_tiny_sizes() {
        let mut app = config_app();
        app.config_status_message = Some("✓ ok".into());
        app.config_draft.theme = "nord".into();
        for state in [ConfigState::Idle, ConfigState::Failed, ConfigState::Saving] {
            app.config_state = state;
            for show in [false, true] {
                app.show_notices = show;
                for sel in [0, 6, config_form::rows() - 1] {
                    app.config_selected_idx = sel;
                    for ascii in [false, true] {
                        for (w, h) in [(1, 1), (20, 1), (20, 3), (20, 10), (3, 3), (4, 4), (80, 24)]
                        {
                            draw(&app, ascii, w, h);
                        }
                    }
                }
            }
        }
        let fx = Fixture::new(false);
        for (w, h) in [(0, 0), (5, 5), (12, 6), (80, 24)] {
            ts::render(w, h, |f| {
                let a = f.area();
                render_reloading(f.buffer_mut(), a, &fx.ctx());
                render_config_ctx(f.buffer_mut(), a, &app, &fx.ctx());
            });
        }
    }

    /// Volcado manual: `cargo test dump_config -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn dump_config() {
        let mut app = config_app();
        app.config_selected_idx = 1;
        app.config_draft.theme = "nord".into();
        for (w, h) in [(80, 24), (120, 40), (170, 48)] {
            println!("{}", text(&draw(&app, false, w, h)));
        }
    }
}
