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

/// Everything a view needs to draw: theme, icons, language and borders.
pub struct Ctx<'a> {
    pub theme: &'a Theme,
    pub icons: &'a Icons,
    pub i18n: &'a I18n,
    pub border: BorderType,
    /// Show Japanese echoes (`ui.jp_echo`)
    pub jp: bool,
    /// Animation index: advances by 1 every 250 ms (the redraw tick)
    pub frame: u64,
    /// ASCII characters only (`icon_style: ascii`)
    pub ascii: bool,
    /// Paint theme backgrounds (`ui.paint_background` and the theme has its own background)
    pub paint_bg: bool,
    pub color_mode: ColorMode,
    /// `ui.display: vga_ruidoso` profile: minimal decoration and more contrast
    pub vga: bool,
}

impl<'a> Ctx<'a> {
    /// Builds the full context from the `ui.*` config options.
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

/// 250 ms animation index derived from the clock (App has no tick counter).
pub fn anim_frame() -> u64 {
    (chrono::Local::now().timestamp_millis().max(0) / 250) as u64
}

/// Effective icon style: `use_nerd_fonts` takes precedence over `ui.icon_style`.
pub fn effective_icon_style(app: &App) -> &str {
    if app.config.use_nerd_fonts {
        "nerd_fonts"
    } else {
        &app.config.ui.icon_style
    }
}

/// Width from which the dashboard uses three columns
pub const WIDE_MIN_WIDTH: u16 = 180;

/// Small screens (80x24 and similar) show fewer cards
pub fn is_compact(area: Rect) -> bool {
    area.width < 100 || area.height < 28
}

/// Splits `s` into rows of at most `width` characters at word boundaries
/// (a word longer than a row is cut). Keeps line breaks.
pub fn wrap_text(s: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut out = Vec::new();
    for paragraph in s.split('\n') {
        let mut row = String::new();
        let mut row_len = 0;
        for word in paragraph.split_whitespace() {
            let mut word: Vec<char> = word.chars().collect();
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

/// Hard cut every `width` characters (for text being typed, where trailing
/// spaces matter). Always returns at least one row.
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
    // Config draws with the draft so theme, icons, borders and language preview
    // instantly; Esc reverts them
    let cfg = if app.view_mode == ViewMode::Config {
        &app.config_draft
    } else {
        &app.config
    };
    let color_mode = ColorMode::detect(&cfg.ui.color_mode);
    let night = cfg.ui.night_active(chrono::Local::now().time());
    let registry = app.theme_registry();
    let vga = cfg.ui.is_vga();
    let theme = registry.resolve(&cfg.theme, dim, night, color_mode);
    let theme = if vga { vga_theme(theme) } else { theme };
    let full_area = f.area();
    let paint_bg = cfg.ui.paint_background && theme.paints_background();

    if paint_bg {
        f.render_widget(
            Block::default().style(Style::default().bg(theme.bg).fg(theme.ink)),
            full_area,
        );
    }

    // An unacknowledged critical alert takes the top edge of any view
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
            // Last line reserved for the key bar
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
            // F1 opens help on top of the ask modal too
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

    // The banner keeps normal colors, even over the dimmed screensaver
    if let Some(banner) = banner_area {
        let live = registry.resolve(&cfg.theme, DimLevel::None, night, color_mode);
        let live_ctx = Ctx {
            theme: &live,
            paint_bg: cfg.ui.paint_background && live.paints_background(),
            ..ctx
        };
        components::render_critical_banner(f, banner, app, &live_ctx);
    }

    // Ctrl+R confirmed: brief reloading screen until the loop exits
    if app.config_state == crate::app::ConfigState::Reexecuting {
        views::config_view::render_reloading(f.buffer_mut(), full_area, &ctx);
    }

    // CRT effect: odd rows one step darker (24-bit color only)
    if app.config.ui.scanlines && color_mode == ColorMode::TrueColor {
        apply_scanlines(f.buffer_mut(), full_area);
    }
}

/// `vga_ruidoso` profile: dim text goes up one step (`ink_dim` -> `ink_muted`,
/// `ink_muted` -> `ink`) and fine marks take the old `ink_dim`, so no close color
/// pairs remain for VGA noise to blur together.
pub fn vga_theme(mut t: Theme) -> Theme {
    t.tick = t.ink_dim;
    t.ink_dim = t.ink_muted;
    t.ink_muted = t.ink;
    t.line = t.line_strong;
    t
}

/// Darkens the background of odd rows of `area` by 12% towards black.
/// Cells with the terminal background (`Reset`) are left alone.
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
