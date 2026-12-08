use crate::app::{App, Tab};
use crate::ui::widgets::hud::{cell_width, kbd, truncate_cells, LampState, StatusLamp};
use crate::ui::Ctx;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;
use std::time::Instant;

/// Prioridad de cada tecla cuando no entran todas (menor = más importante):
/// ayuda, preguntar y config siempre visibles; las secundarias caen primero.
fn rank(key: &str) -> u8 {
    match key {
        "?" => 0,
        "p" => 1,
        "c" => 2,
        "q" => 3,
        "↑↓" => 4,
        "Enter/a" | "Enter/x" => 5,
        "Tab/1-9" | "Tab" => 6,
        "n" => 7,
        "w" => 8,
        "L" => 9,
        "s" => 10,
        "+/-" => 11,
        _ => 12,
    }
}

/// Aviso fijo que reemplaza las teclas mientras espera una respuesta del
/// teclado: confirmar la salida o completar el salto `n`.
fn prompt_text(app: &App, ctx: &Ctx) -> Option<String> {
    let live = |at: Option<Instant>| at.is_some_and(|u| Instant::now() < u);
    if live(app.quit_pending) {
        Some(ctx.i18n.quit_prompt().to_string())
    } else if live(app.jump_pending) {
        Some(ctx.i18n.jump_prompt().to_string())
    } else {
        None
    }
}

/// Fichas `[TECLA] ACCIÓN` de la barra inferior (también las usa el cuadro de
/// preguntas): chip `kbd` + acción en MAYÚSCULAS en `ink_muted`.
pub fn key_chips(keys: &[(&str, &str)], ctx: &Ctx) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    for (key, action) in keys {
        if !spans.is_empty() {
            spans.push(Span::raw("  "));
        }
        spans.push(kbd(key, ctx));
        spans.push(Span::styled(
            format!(" {}", action.to_uppercase()),
            Style::default().fg(ctx.theme.ink_muted),
        ));
    }
    spans
}

/// Ancho en celdas que ocupa una ficha con su separador.
fn chip_width(key: &str, action: &str) -> usize {
    // " K " + " ACCIÓN" + separador de 2
    cell_width(&key.to_uppercase()) + cell_width(&action.to_uppercase()) + 5
}

/// `(tecla, nombre)` de los addons de vista registrados (pie y ayuda).
pub fn addon_view_keys(app: &App) -> Vec<(String, String)> {
    app.addon_views
        .iter()
        .filter_map(|v| v.key.map(|k| (k.label(), v.name.clone())))
        .collect()
}

/// Barra inferior con las teclas disponibles. En la pestaña Asistente muestra
/// las del asistente según lo resaltado; un aviso transitorio (error al
/// confirmar) la reemplaza unos segundos.
pub fn render_footer(f: &mut Frame, area: Rect, app: &App, ctx: &Ctx) {
    let area = area.intersection(f.area());
    if area.width == 0 || area.height == 0 {
        return;
    }
    if let Some(toast) = app
        .assist
        .toast
        .as_ref()
        .filter(|t| t.until > Instant::now())
    {
        // Error → FALLO en alert; cualquier otro aviso → PRECAUCIÓN en caution
        let state = if toast.is_error {
            LampState::Alert
        } else {
            LampState::Caution
        };
        let mut spans = vec![Span::raw(" ")];
        spans.extend(StatusLamp::new(state).spans(ctx));
        let used: usize = spans.iter().map(|s| cell_width(&s.content)).sum();
        let max = (area.width as usize).saturating_sub(used + 2);
        spans.push(Span::raw("  "));
        spans.push(Span::styled(
            truncate_cells(&toast.text, max),
            ctx.theme.ink_style(),
        ));
        f.render_widget(Paragraph::new(Line::from(spans)), area);
        return;
    }

    if let Some(text) = prompt_text(app, ctx) {
        let mut spans = vec![Span::raw(" ")];
        spans.extend(StatusLamp::new(LampState::Caution).spans(ctx));
        let used: usize = spans.iter().map(|s| cell_width(&s.content)).sum();
        spans.push(Span::raw("  "));
        spans.push(Span::styled(
            truncate_cells(&text, (area.width as usize).saturating_sub(used + 2)),
            ctx.theme
                .ink_style()
                .add_modifier(ratatui::style::Modifier::BOLD),
        ));
        f.render_widget(Paragraph::new(Line::from(spans)), area);
        return;
    }

    let mut keys: Vec<(&str, &str)> = if app.current_tab() == Tab::Assistant {
        let kind = app.selected_item().map(|i| i.kind);
        ctx.i18n.assistant_footer_keys(kind)
    } else {
        ctx.i18n.footer_keys().to_vec()
    };
    // Con `ui.allow_quit: false` la q no sale: no se ofrece
    if !app.config.ui.allow_quit {
        keys.retain(|(k, _)| *k != "q");
    }
    // Sin asistente configurado no hay a quién preguntar
    if !app.config.assistant.enabled {
        keys.retain(|(k, _)| *k != "p");
    }
    // Teclas de los addons de vista (las de menor prioridad)
    let views = addon_view_keys(app);
    keys.extend(views.iter().map(|(k, n)| (k.as_str(), n.as_str())));

    // Elegir qué teclas entran, por prioridad, y mostrarlas en su orden normal
    let mut order: Vec<usize> = (0..keys.len()).collect();
    order.sort_by_key(|&i| rank(keys[i].0));
    let mut shown = vec![false; keys.len()];
    let mut used = 0;
    for i in order {
        let w = chip_width(keys[i].0, keys[i].1);
        if used + w <= area.width as usize {
            used += w;
            shown[i] = true;
        }
    }
    let visible: Vec<(&str, &str)> = keys
        .iter()
        .zip(&shown)
        .filter(|(_, s)| **s)
        .map(|(k, _)| *k)
        .collect();
    f.render_widget(Paragraph::new(Line::from(key_chips(&visible, ctx))), area);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Toast;
    use crate::ui::components::header::test_support::*;
    use std::time::Duration;

    fn footer(app: &App, w: u16, h: u16, ascii: bool) -> ratatui::buffer::Buffer {
        let fx = Fixture::new(ascii);
        render(w, h, |f| {
            let a = f.area();
            let area = Rect {
                y: a.bottom().saturating_sub(1),
                height: a.height.min(1),
                ..a
            };
            render_footer(f, area, app, &fx.ctx());
        })
    }

    #[test]
    fn keys_are_chips_with_uppercase_actions() {
        let app = app();
        let fx = Fixture::new(false);
        for (w, h) in SIZES {
            let buf = footer(&app, w, h, false);
            let last = row(&buf, h - 1);
            // ?, p y c nunca se descartan, ni con 40 columnas
            assert!(last.contains(" ?  AYUDA"), "{w}x{h}: {last}");
            assert!(last.contains(" P  PREGUNTAR"), "{w}x{h}: {last}");
            assert!(last.contains(" C  CONFIG"), "{w}x{h}: {last}");
            if w >= 80 {
                assert!(last.contains(" Q  SALIR"), "{w}x{h}: {last}");
            }
            let idx = last.find(" ? ").unwrap();
            let x = last[..idx].chars().count() as u16;
            assert_eq!(buf[(x + 1, h - 1)].bg, fx.theme.signal);
            assert_eq!(buf[(x + 1, h - 1)].fg, fx.theme.on_signal);
        }
        let wide = row(&footer(&app, 120, 40, false), 39);
        assert!(wide.contains("TAB/1-9  PESTAÑAS") && wide.contains("BRILLO"));
        // En 40 columnas solo entran las prioritarias
        let narrow = row(&footer(&app, 40, 10, false), 9);
        assert!(!narrow.contains("SALVAPANTALLAS"), "{narrow}");
    }

    #[test]
    fn toast_replaces_keys_with_a_lamp_word() {
        let mut app = app();
        app.assist.toast = Some(Toast {
            text: "No se pudo confirmar: HTTP 500".into(),
            is_error: true,
            until: Instant::now() + Duration::from_secs(5),
        });
        let last = row(&footer(&app, 80, 24, false), 23);
        assert!(last.contains("● FALLO  No se pudo confirmar"), "{last}");
        assert!(!last.contains("SALIR"));

        app.assist.toast.as_mut().unwrap().is_error = false;
        let last = row(&footer(&app, 80, 24, true), 23);
        assert!(last.contains("* PRECAUCIÓN  No se pudo"), "{last}");

        // Texto largo: se corta por celdas sin desbordar
        app.assist.toast.as_mut().unwrap().text = "监视".repeat(60);
        let last = row(&footer(&app, 40, 10, false), 9);
        assert!(last.trim_end().ends_with('…'), "{last}");
    }

    #[test]
    fn small_areas_do_not_panic() {
        let mut app = app();
        for (w, h) in SIZES.iter().chain(TINY.iter()) {
            footer(&app, *w, *h, false);
        }
        app.assist.toast = Some(Toast {
            text: "x".repeat(200),
            is_error: true,
            until: Instant::now() + Duration::from_secs(5),
        });
        for (w, h) in TINY {
            footer(&app, w, h, true);
        }
    }

    #[test]
    fn addon_view_keys_appear_when_there_is_room() {
        let mut app = app();
        let mut v = crate::addons::test_support::view_spec();
        v.name = "Galería".into();
        app.addon_views = vec![v];
        let wide = row(&footer(&app, 227, 54, false), 53);
        assert!(wide.contains(" G  GALERÍA"), "{wide}");
        // Sin vistas, el pie es el de siempre
        app.addon_views.clear();
        assert!(!row(&footer(&app, 227, 54, false), 53).contains("GALERÍA"));
    }
}
