pub mod components;
pub mod config_form;
pub mod theme;
pub mod views;
pub mod widgets;

use crate::app::{App, Tab, ViewMode};
use crate::i18n::I18n;
use crate::ui::widgets::Icons;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::Style;
use ratatui::widgets::{Block, BorderType};
use ratatui::Frame;
use theme::{ColorMode, DimLevel, Theme};

/// Lo que todas las vistas necesitan para dibujar: tema, iconos, idioma y bordes.
pub struct Ctx<'a> {
    pub theme: &'a Theme,
    pub icons: &'a Icons,
    pub i18n: &'a I18n,
    pub border: BorderType,
    /// Mostrar ecos japoneses (`ui.jp_echo`)
    pub jp: bool,
    /// Índice de animación: avanza 1 cada 250 ms (el tick de redibujado)
    pub frame: u64,
    /// Solo caracteres ASCII (`icon_style: ascii`)
    pub ascii: bool,
    /// Pintar fondos de tema (`ui.paint_background` y el tema tiene fondo propio)
    pub paint_bg: bool,
    pub color_mode: ColorMode,
    /// Perfil `ui.display: vga_ruidoso`: decoración mínima y más contraste
    pub vga: bool,
}

impl<'a> Ctx<'a> {
    /// Arma el contexto completo leyendo las opciones `ui.*` de la configuración.
    pub fn from_app(
        theme: &'a Theme,
        icons: &'a Icons,
        i18n: &'a I18n,
        border: BorderType,
        app: &App,
    ) -> Self {
        Self {
            theme,
            icons,
            i18n,
            border,
            jp: app.config.ui.jp_echo,
            frame: anim_frame(),
            ascii: effective_icon_style(app) == "ascii",
            paint_bg: app.config.ui.paint_background && theme.paints_background(),
            color_mode: ColorMode::detect(&app.config.ui.color_mode),
            vga: app.config.ui.is_vga(),
        }
    }
}

/// Índice de animación de 250 ms derivado del reloj (no hay contador de ticks en App).
pub fn anim_frame() -> u64 {
    (chrono::Local::now().timestamp_millis().max(0) / 250) as u64
}

/// Estilo de iconos efectivo: `use_nerd_fonts` tiene prioridad sobre `ui.icon_style`.
pub fn effective_icon_style(app: &App) -> &str {
    if app.config.use_nerd_fonts {
        "nerd_fonts"
    } else {
        &app.config.ui.icon_style
    }
}

/// Ancho a partir del cual el dashboard usa tres columnas
pub const WIDE_MIN_WIDTH: u16 = 180;

/// Pantallas chicas (80x24 y similares): se muestran menos tarjetas
pub fn is_compact(area: Rect) -> bool {
    area.width < 100 || area.height < 28
}

/// Parte `s` en filas de hasta `width` caracteres, cortando por palabras
/// (una palabra más larga que la fila se corta). Respeta los saltos de línea.
pub fn wrap_text(s: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut out = Vec::new();
    for paragraph in s.split('\n') {
        let mut row = String::new();
        let mut row_len = 0;
        for word in paragraph.split_whitespace() {
            let mut word: Vec<char> = word.chars().collect();
            // Palabra más larga que la fila: se corta en pedazos
            while word.len() > width {
                if row_len > 0 {
                    out.push(std::mem::take(&mut row));
                    row_len = 0;
                }
                out.push(word.drain(..width).collect());
            }
            let wlen = word.len();
            if row_len > 0 && row_len + 1 + wlen > width {
                out.push(std::mem::take(&mut row));
                row_len = 0;
            }
            if row_len > 0 {
                row.push(' ');
                row_len += 1;
            }
            row.extend(word);
            row_len += wlen;
        }
        out.push(row);
    }
    out
}

/// Corte duro cada `width` caracteres (para el texto que se está escribiendo,
/// donde los espacios finales importan). Siempre devuelve al menos una fila.
pub fn hard_wrap(s: &str, width: usize) -> Vec<String> {
    let chars: Vec<char> = s.chars().collect();
    if chars.is_empty() {
        return vec![String::new()];
    }
    chars
        .chunks(width.max(1))
        .map(|c| c.iter().collect())
        .collect()
}

pub fn render(f: &mut Frame, app: &App) {
    let dim = if app.view_mode == ViewMode::Standby {
        DimLevel::Standby
    } else {
        DimLevel::None
    };
    // En Config se dibuja con el borrador: tema, iconos, bordes e idioma se
    // ven al instante (vista previa) y Esc los revierte
    let cfg = if app.view_mode == ViewMode::Config {
        &app.config_draft
    } else {
        &app.config
    };
    let color_mode = ColorMode::detect(&cfg.ui.color_mode);
    let night = cfg.ui.night_active(chrono::Local::now().time());
    // El registro resuelve cada combinación una sola vez (caché)
    let registry = app.theme_registry();
    let vga = cfg.ui.is_vga();
    let theme = registry.resolve(&cfg.theme, dim, night, color_mode);
    // VGA ruidoso: sube el contraste del texto tenue y de las marcas finas
    let theme = if vga { vga_theme(theme) } else { theme };
    let full_area = f.area();
    let paint_bg = cfg.ui.paint_background && theme.paints_background();

    if paint_bg {
        f.render_widget(
            Block::default().style(Style::default().bg(theme.bg).fg(theme.ink)),
            full_area,
        );
    }

    // Una crítica sin confirmar ocupa el borde superior de cualquier vista
    let banner_h = components::critical_banner_height(app, full_area.height);
    let (banner_area, area) = if banner_h > 0 && banner_h + 4 <= full_area.height {
        let parts = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Length(banner_h), Constraint::Min(1)])
            .split(full_area);
        (Some(parts[0]), parts[1])
    } else {
        (None, full_area)
    };

    let icon_style = if cfg.use_nerd_fonts {
        "nerd_fonts"
    } else {
        cfg.ui.icon_style.as_str()
    };
    let icons = Icons::from_style(icon_style);
    let border_type = if vga {
        BorderType::Plain
    } else {
        theme.border_type(&cfg.ui.border_style)
    };
    let i18n = I18n::new(&cfg.language);
    let ctx = Ctx {
        theme: &theme,
        icons: &icons,
        i18n: &i18n,
        border: border_type,
        jp: app.config.ui.jp_echo && !vga,
        frame: anim_frame(),
        ascii: icon_style == "ascii",
        paint_bg,
        color_mode,
        vga,
    };

    match app.view_mode {
        ViewMode::Dashboard => {
            // Última línea reservada para la barra de teclas
            let rows = Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Min(1), Constraint::Length(1)])
                .split(area);
            let main = rows[0];

            if app.wall {
                views::render_wall_view(f, main, app, &ctx);
            } else {
                match app.current_tab() {
                    Tab::Local => views::render_dashboard(f, main, app, &ctx),
                    Tab::Remote(idx) => match app.remote_nodes.get(idx) {
                        Some(node) => views::render_remote_node_view(f, main, app, node, &ctx),
                        None => views::render_dashboard(f, main, app, &ctx),
                    },
                    Tab::Nodes => views::render_nodes_view(f, main, app, &ctx),
                    Tab::Assistant => views::render_assistant_view(f, main, app, &ctx),
                }
            }
            components::render_footer(f, rows[1], app, &ctx);

            if app.assist.ask.open {
                components::render_ask_modal(f, area, app, &ctx);
            }
            if app.show_notices {
                components::render_history_overlay(f, area, app, &ctx);
            }
            // F1 abre la ayuda también sobre el cuadro de preguntas
            if app.show_help {
                let views = components::footer::addon_view_keys(app);
                components::help_overlay::render_help_overlay_with(f, area, &ctx, &views);
            }
            if let Some(name) = app.opening_view() {
                components::render_opening(f, area, name, &ctx);
            }
        }
        ViewMode::Standby => {
            views::render_standby(f, area, app, &theme, &icons, &i18n, border_type);
        }
        ViewMode::Config => {
            views::render_config_view(f, area, app, &ctx);
        }
    }

    // El banner va con los colores de siempre, también sobre el salvapantallas atenuado
    if let Some(banner) = banner_area {
        let live = registry.resolve(&cfg.theme, DimLevel::None, night, color_mode);
        let live_ctx = Ctx {
            theme: &live,
            paint_bg: cfg.ui.paint_background && live.paints_background(),
            ..ctx
        };
        components::render_critical_banner(f, banner, app, &live_ctx);
    }

    // Ctrl+R confirmado: pantalla breve de RECARGANDO… hasta que el bucle sale
    if app.config_state == crate::app::ConfigState::Reexecuting {
        views::config_view::render_reloading(f.buffer_mut(), full_area, &ctx);
    }

    // Efecto CRT: filas impares un paso más oscuras (solo con color de 24 bits)
    if app.config.ui.scanlines && color_mode == ColorMode::TrueColor {
        apply_scanlines(f.buffer_mut(), full_area);
    }
}

/// Perfil `vga_ruidoso`: el texto tenue sube un escalón (`ink_dim` -> `ink_muted`,
/// `ink_muted` -> `ink`) y las marcas finas toman el antiguo `ink_dim`, para que
/// no queden pares de color cercanos que el ruido de la VGA mezcle.
pub fn vga_theme(mut t: Theme) -> Theme {
    t.tick = t.ink_dim;
    t.ink_dim = t.ink_muted;
    t.ink_muted = t.ink;
    t.line = t.line_strong;
    t
}

/// Oscurece 12% hacia negro el fondo de las filas impares de `area`.
/// Las celdas con el fondo del terminal (`Reset`) no se tocan.
pub fn apply_scanlines(buf: &mut ratatui::buffer::Buffer, area: Rect) {
    let area = area.intersection(buf.area);
    for y in area.top()..area.bottom() {
        if (y - area.top()).is_multiple_of(2) {
            continue;
        }
        for x in area.left()..area.right() {
            if let Some(cell) = buf.cell_mut((x, y)) {
                if let Some(shaded) = theme::scanline_shade(cell.bg) {
                    cell.set_bg(shaded);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
