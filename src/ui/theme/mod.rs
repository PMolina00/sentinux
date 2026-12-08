//! Temas de color con los slots semánticos del sistema DENNŌ.
//!
//! Reglas de uso: `signal` = lo local y lo activo; `data` = referencias y lo
//! remoto; `caution` = atención/confirmación; `alert` = fallo/crítico;
//! `nominal` = bien. Todo estado lleva palabra, nunca solo color.
//!
//! Los temas son datos (`builtin.yaml` y `themes/*.yaml` de usuario, ver
//! [`def`]); [`ThemeRegistry`] los resuelve una vez por combinación de
//! (tema, atenuado, noche, modo de color) y los guarda en caché. Este es el
//! único archivo de la UI que nombra `Color::` (más `def.rs`).

pub mod contrast_rules;
pub mod def;
pub mod registry;

pub use registry::{ThemeRegistry, ThemeStore};

use ratatui::style::{Color, Modifier, Style};

/// Nombres de los temas incluidos (el primero es el de por defecto).
pub const THEME_NAMES: [&str; 10] = [
    "sec9",
    "neotokyo",
    "wired",
    "bebop",
    "valkyrie",
    "claro",
    "mocha",
    "nord",
    "cyberpunk",
    "monochrome",
];

/// Color "el del terminal" (sin pintar): para comparar en tests y vistas sin
/// nombrar `Color::` fuera de este módulo.
pub const TERMINAL_DEFAULT: Color = Color::Reset;

/// Profundidad de color que se le pide a la terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ColorMode {
    /// Hex de 24 bits tal cual.
    TrueColor,
    /// Paleta xterm de 256 colores (cubo 6x6x6 + rampa de grises).
    Ansi256,
    /// Los 16 colores ANSI con nombre.
    Ansi16,
    /// Sin color: tema `monochrome` (BOLD/REVERSED).
    Mono,
}

impl ColorMode {
    /// Decide el modo a partir de `ui.color_mode` y del entorno
    /// (`NO_COLOR`, `COLORTERM`, `TERM`).
    pub fn detect(config_value: &str) -> ColorMode {
        // Las variables de entorno no cambian durante la ejecución: se leen una vez
        static ENV: std::sync::OnceLock<(Option<String>, Option<String>, Option<String>)> =
            std::sync::OnceLock::new();
        let (no_color, colorterm, term) = ENV.get_or_init(|| {
            (
                std::env::var("NO_COLOR").ok(),
                std::env::var("COLORTERM").ok(),
                std::env::var("TERM").ok(),
            )
        });
        Self::detect_with(
            config_value,
            no_color.as_deref(),
            colorterm.as_deref(),
            term.as_deref(),
        )
    }

    /// Igual que [`ColorMode::detect`] pero con las variables inyectadas (para tests).
    pub fn detect_with(
        config_value: &str,
        no_color: Option<&str>,
        colorterm: Option<&str>,
        term: Option<&str>,
    ) -> ColorMode {
        // Un valor explícito en la configuración gana incluso sobre NO_COLOR
        match config_value.trim().to_lowercase().as_str() {
            "truecolor" | "24bit" => return ColorMode::TrueColor,
            "256" => return ColorMode::Ansi256,
            "16" => return ColorMode::Ansi16,
            "mono" | "monochrome" | "none" => return ColorMode::Mono,
            _ => {}
        }
        if no_color.is_some_and(|v| !v.is_empty()) {
            return ColorMode::Mono;
        }
        let colorterm = colorterm.unwrap_or("").to_lowercase();
        if colorterm.contains("truecolor") || colorterm.contains("24bit") {
            return ColorMode::TrueColor;
        }
        let term = term.unwrap_or("").to_lowercase();
        if term.contains("256color") {
            return ColorMode::Ansi256;
        }
        if term == "linux" {
            return ColorMode::Ansi16;
        }
        ColorMode::TrueColor
    }
}

/// Nivel de atenuado del tema.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DimLevel {
    /// Uso normal
    #[default]
    None,
    /// Salvapantallas ambiental: se mezcla hacia el fondo, con contraste mínimo
    Standby,
}

#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub id: &'static str,
    pub is_dimmed: bool,
    /// Paleta nocturna ámbar aplicada (`ui.night_mode`)
    pub is_night: bool,

    // Superficies
    pub bg: Color,
    pub panel: Color,
    pub panel2: Color,
    // Líneas
    pub line: Color,
    pub line_strong: Color,
    pub tick: Color,
    // Texto
    pub ink: Color,
    pub ink_muted: Color,
    pub ink_dim: Color,
    // Acentos
    pub signal: Color,
    pub signal_soft: Color,
    pub on_signal: Color,
    pub data: Color,
    pub data_soft: Color,
    pub caution: Color,
    pub caution_soft: Color,
    pub on_caution: Color,
    pub alert: Color,
    pub alert_soft: Color,
    pub on_alert: Color,
    pub nominal: Color,
    pub focus: Color,
    pub selection: Color,
    /// Dato obsoleto o desconectado
    pub stale: Color,
    /// Series de gráficos con asignación fija: CPU, RAM, RX, TX, disco, extra
    pub series: [Color; 6],
    /// Rampa bajo -> normal -> alto -> límite -> crítico
    pub ramp: [Color; 5],
}

/// Índices de `Theme::series`.
pub mod series {
    pub const CPU: usize = 0;
    pub const RAM: usize = 1;
    pub const RX: usize = 2;
    pub const TX: usize = 3;
    pub const DISK: usize = 4;
    pub const EXTRA: usize = 5;
}

pub(crate) const BLACK_RGB: Color = Color::Rgb(0, 0, 0);

/// Mezcla `a` hacia `b` en proporción `t` (0 = `a`, 1 = `b`). Solo opera sobre
/// `Rgb`; cualquier otro color devuelve `a` sin cambios.
pub fn mix(a: Color, b: Color, t: f32) -> Color {
    match (a, b) {
        (Color::Rgb(r1, g1, b1), Color::Rgb(r2, g2, b2)) => {
            let t = t.clamp(0.0, 1.0);
            let ch = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
            Color::Rgb(ch(r1, r2), ch(g1, g2), ch(b1, b2))
        }
        _ => a,
    }
}

/// Fondo de una fila de scanlines: 12% más oscuro. Solo para `Rgb`.
pub fn scanline_shade(c: Color) -> Option<Color> {
    matches!(c, Color::Rgb(..)).then(|| mix(c, BLACK_RGB, 0.12))
}

/// Luminancia relativa WCAG 2.x de un color `Rgb` (otros colores → `None`).
pub fn relative_luminance(c: Color) -> Option<f64> {
    let Color::Rgb(r, g, b) = c else {
        return None;
    };
    let lin = |v: u8| {
        let s = v as f64 / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    Some(0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b))
}

/// Ratio de contraste WCAG entre dos colores `Rgb`.
pub fn contrast_ratio(a: Color, b: Color) -> Option<f64> {
    let la = relative_luminance(a)?;
    let lb = relative_luminance(b)?;
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    Some((hi + 0.05) / (lo + 0.05))
}

/// Acerca `fg` a `toward` en pasos de 4% hasta que tenga contraste `min`
/// contra `bg`. Si no llega, devuelve lo mejor que encontró.
pub fn ensure_contrast(fg: Color, bg: Color, min: f64, toward: Color) -> Color {
    let Some(start) = contrast_ratio(fg, bg) else {
        return fg;
    };
    if start >= min {
        return fg;
    }
    let mut best = fg;
    for step in 1..=25 {
        let c = mix(fg, toward, step as f32 * 0.04);
        best = c;
        if contrast_ratio(c, bg).is_some_and(|r| r >= min) {
            break;
        }
    }
    best
}

fn dist2(a: (u8, u8, u8), b: (u8, u8, u8)) -> u32 {
    let d = |x: u8, y: u8| (x as i32 - y as i32).pow(2) as u32;
    d(a.0, b.0) + d(a.1, b.1) + d(a.2, b.2)
}

/// Color de la paleta xterm-256 más cercano (cubo 6x6x6 o rampa de grises).
fn to_ansi256(c: Color) -> Color {
    let Color::Rgb(r, g, b) = c else {
        return c;
    };
    const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    let nearest = |v: u8| {
        LEVELS
            .iter()
            .enumerate()
            .min_by_key(|(_, l)| (v as i32 - **l as i32).abs())
            .map(|(i, _)| i as u8)
            .unwrap_or(0)
    };
    let (ri, gi, bi) = (nearest(r), nearest(g), nearest(b));
    let cube = (
        LEVELS[ri as usize],
        LEVELS[gi as usize],
        LEVELS[bi as usize],
    );
    let cube_idx = 16 + 36 * ri + 6 * gi + bi;

    let avg = (r as u32 + g as u32 + b as u32) / 3;
    let gi_ramp = ((avg.saturating_sub(8) + 5) / 10).min(23) as u8;
    let gv = 8 + 10 * gi_ramp;
    let gray = (gv, gv, gv);

    if dist2((r, g, b), gray) < dist2((r, g, b), cube) {
        Color::Indexed(232 + gi_ramp)
    } else {
        Color::Indexed(cube_idx)
    }
}

/// Los 16 colores ANSI con nombre y su valor xterm.
const ANSI16: [(Color, (u8, u8, u8)); 16] = [
    (Color::Black, (0, 0, 0)),
    (Color::Red, (205, 0, 0)),
    (Color::Green, (0, 205, 0)),
    (Color::Yellow, (205, 205, 0)),
    (Color::Blue, (0, 0, 238)),
    (Color::Magenta, (205, 0, 205)),
    (Color::Cyan, (0, 205, 205)),
    (Color::Gray, (229, 229, 229)),
    (Color::DarkGray, (127, 127, 127)),
    (Color::LightRed, (255, 0, 0)),
    (Color::LightGreen, (0, 255, 0)),
    (Color::LightYellow, (255, 255, 0)),
    (Color::LightBlue, (92, 92, 255)),
    (Color::LightMagenta, (255, 0, 255)),
    (Color::LightCyan, (0, 255, 255)),
    (Color::White, (255, 255, 255)),
];

/// Color ANSI con nombre más cercano (valores xterm).
fn to_ansi16(c: Color) -> Color {
    let Color::Rgb(r, g, b) = c else {
        return c;
    };
    ANSI16
        .iter()
        .min_by_key(|(_, v)| dist2((r, g, b), *v))
        .map(|(c, _)| *c)
        .unwrap_or(Color::Reset)
}

/// Mezcla `c` hacia `reference` en `t`, reduciendo la mezcla de a 5% mientras
/// el contraste quede por debajo de `min` (nunca aclara más que el original).
fn dim_with_floor(c: Color, reference: Color, t: f32, min: f64) -> Color {
    let mut t = t;
    loop {
        let out = mix(c, reference, t);
        if t <= 0.0 || contrast_ratio(out, reference).is_none_or(|r| r >= min) {
            return out;
        }
        t = (t - 0.05).max(0.0);
    }
}

/// Color ANSI con nombre para un acento de estado: entre los 12 cromáticos si
/// el color está saturado (un rosa no debe caer en gris), sin repetir `taken`.
fn to_ansi16_accent(c: Color, taken: &[Color]) -> Color {
    let Color::Rgb(r, g, b) = c else {
        return c;
    };
    let max = r.max(g).max(b) as f32;
    let min = r.min(g).min(b) as f32;
    let saturated = max > 0.0 && (max - min) / max > 0.25;
    let neutral = |c: &Color| {
        matches!(
            c,
            Color::Black | Color::Gray | Color::DarkGray | Color::White
        )
    };
    ANSI16
        .iter()
        .filter(|(n, _)| !taken.contains(n) && !(saturated && neutral(n)))
        .min_by_key(|(_, v)| dist2((r, g, b), *v))
        .map(|(n, _)| *n)
        .unwrap_or_else(|| to_ansi16(c))
}

/// Versión apagada de un color con nombre (para atenuar `monochrome`).
fn dim_named(c: Color) -> Color {
    match c {
        Color::White => Color::Gray,
        Color::Gray => Color::DarkGray,
        other => other,
    }
}

impl Theme {
    /// Todos los colores del tema (para convertir de modo o atenuar en bloque).
    fn colors_mut(&mut self) -> impl Iterator<Item = &mut Color> {
        [
            &mut self.bg,
            &mut self.panel,
            &mut self.panel2,
            &mut self.line,
            &mut self.line_strong,
            &mut self.tick,
            &mut self.ink,
            &mut self.ink_muted,
            &mut self.ink_dim,
            &mut self.signal,
            &mut self.signal_soft,
            &mut self.on_signal,
            &mut self.data,
            &mut self.data_soft,
            &mut self.caution,
            &mut self.caution_soft,
            &mut self.on_caution,
            &mut self.alert,
            &mut self.alert_soft,
            &mut self.on_alert,
            &mut self.nominal,
            &mut self.focus,
            &mut self.selection,
            &mut self.stale,
        ]
        .into_iter()
        .chain(self.series.iter_mut())
        .chain(self.ramp.iter_mut())
    }

    fn map_colors(&mut self, f: impl Fn(Color) -> Color) {
        for c in self.colors_mut() {
            *c = f(*c);
        }
    }

    /// Color de referencia del fondo (negro si se usa el del terminal).
    fn reference_bg(&self) -> Color {
        match self.bg {
            c @ Color::Rgb(..) => c,
            _ => BLACK_RGB,
        }
    }

    /// Atenuado del salvapantallas: cada slot se mezcla hacia el fondo (negro
    /// si es el del terminal), pero sin bajar de un contraste mínimo para que
    /// a 2-3 m se sigan leyendo hora, fecha y rótulos. Antes era 55% para todo
    /// (dejaba `ink_dim` en 2,2:1 en sec9).
    ///
    /// | slots | mezcla | contraste mínimo sobre el fondo |
    /// |---|---|---|
    /// | ink, ink_muted | 40% | 5,0 / 4,0 |
    /// | ink_dim, stale | 45% | 3,0 |
    /// | acentos, series, rampa | 50% | 3,0 |
    /// | line_strong | 55% | - (decorativo) |
    fn apply_dim(&mut self) {
        self.is_dimmed = true;
        let reference = self.reference_bg();
        let dim = |c: &mut Color, t: f32, min: f64| {
            *c = match *c {
                rgb @ Color::Rgb(..) => dim_with_floor(rgb, reference, t, min),
                named => dim_named(named),
            }
        };
        dim(&mut self.ink, 0.40, 5.0);
        dim(&mut self.ink_muted, 0.40, 4.0);
        dim(&mut self.ink_dim, 0.45, 3.0);
        dim(&mut self.stale, 0.45, 3.0);
        dim(&mut self.line_strong, 0.55, 0.0);
        for c in [
            &mut self.signal,
            &mut self.data,
            &mut self.caution,
            &mut self.alert,
            &mut self.nominal,
            &mut self.focus,
        ] {
            dim(c, 0.50, 3.0);
        }
        for c in self.series.iter_mut().chain(self.ramp.iter_mut()) {
            dim(c, 0.50, 3.0);
        }
    }

    /// Variante final a partir del tema base (24 bits, sin atenuar).
    /// Paleta nocturna: todo pasa a ámbar/rojo (menos luz azul-verde a oscuras,
    /// `docs/dev/ui-temas-propuesta.md` §3.2). Las superficies solo se tocan si
    /// el tema pinta fondo; el texto se ajusta a contraste AA sobre el panel.
    /// No aplica a temas de colores con nombre (`monochrome`).
    fn apply_night(&mut self) {
        if !matches!(self.ink, Color::Rgb(..)) {
            return;
        }
        self.is_night = true;
        let h = |v: u32| Color::Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8);
        if self.paints_background() {
            self.bg = h(0x080400);
            self.panel = h(0x120a02);
            self.panel2 = h(0x050200);
        }
        let reference = self.reference_bg();
        let panel = match self.panel {
            c @ Color::Rgb(..) => c,
            _ => reference,
        };
        self.line = h(0x2e1c0a);
        self.line_strong = h(0x8a5622);
        self.tick = h(0x4a2e12);
        let light = h(0xffd9a0);
        let text = |c: u32| {
            let c = ensure_contrast(h(c), panel, 4.5, light);
            ensure_contrast(c, reference, 4.5, light)
        };
        self.ink = text(0xe8a35a);
        self.ink_muted = text(0xc08040);
        self.ink_dim = text(0xa06a30);
        self.signal = h(0xff9a3c);
        self.data = h(0xe0b878);
        self.caution = h(0xffc040);
        self.alert = h(0xff5a3c);
        self.nominal = h(0xd9a066);
        let soft = |c: Color| mix(c, reference, 0.82);
        self.signal_soft = soft(self.signal);
        self.data_soft = soft(self.data);
        self.caution_soft = soft(self.caution);
        self.alert_soft = soft(self.alert);
        let on = h(0x1a0c00);
        self.on_signal = on;
        self.on_caution = on;
        self.on_alert = on;
        self.focus = self.caution;
        self.selection = h(0x3a2008);
        self.stale = self.ink_dim;
        self.series = [
            self.signal,
            self.caution,
            self.data,
            self.nominal,
            self.ink_muted,
            self.alert,
        ];
        self.ramp = [
            self.ink_dim,
            self.nominal,
            self.caution,
            h(0xff7a3c),
            self.alert,
        ];
    }

    pub(crate) fn derive(mut self, dim: DimLevel, night: bool, mode: ColorMode) -> Theme {
        if night {
            self.apply_night();
        }
        if dim == DimLevel::Standby {
            self.apply_dim();
        }
        match mode {
            ColorMode::Ansi256 => self.map_colors(to_ansi256),
            ColorMode::Ansi16 => {
                let (sig, cau, ale) = (self.signal, self.caution, self.alert);
                self.map_colors(to_ansi16);
                // Si dos estados caen en el mismo color con nombre, se reasignan
                // con exclusión (fallo primero, luego precaución, luego señal)
                if self.signal == self.caution
                    || self.signal == self.alert
                    || self.caution == self.alert
                {
                    self.alert = to_ansi16_accent(ale, &[]);
                    self.caution = to_ansi16_accent(cau, &[self.alert]);
                    self.signal = to_ansi16_accent(sig, &[self.alert, self.caution]);
                }
            }
            ColorMode::TrueColor | ColorMode::Mono => {}
        }
        self
    }

    /// Tema incluido por nombre, en 24 bits (para tests y vistas previas).
    pub fn get(name: &str, dimmed: bool) -> Self {
        Self::resolve(name, dimmed, ColorMode::TrueColor)
    }

    /// Tema incluido resuelto (usa el registro compartido con caché). Para
    /// temas de usuario usar [`ThemeRegistry::resolve`].
    pub fn resolve(name: &str, dimmed: bool, color_mode: ColorMode) -> Self {
        let dim = if dimmed {
            DimLevel::Standby
        } else {
            DimLevel::None
        };
        ThemeRegistry::shared_builtin().resolve(name, dim, false, color_mode)
    }

    /// `true` si el tema define un fondo propio (no el del terminal).
    pub fn paints_background(&self) -> bool {
        matches!(self.bg, Color::Rgb(..) | Color::Indexed(_))
    }

    /// Color de texto oscuro para usar sobre fondos de acento (pestaña activa,
    /// teclas de la barra inferior).
    pub fn bg_contrast(&self) -> Color {
        self.on_signal
    }

    /// Estilo para datos viejos: se atenúan para que se note que no son actuales.
    pub fn stale_style(&self) -> Style {
        Style::default()
            .fg(self.stale)
            .add_modifier(Modifier::ITALIC)
    }

    /// Rótulos (LABEL de lecturas, cabeceras secundarias).
    pub fn label_style(&self) -> Style {
        Style::default()
            .fg(self.ink_dim)
            .add_modifier(Modifier::BOLD)
    }

    /// Lo local y lo activo.
    pub fn signal_style(&self) -> Style {
        Style::default()
            .fg(self.signal)
            .add_modifier(Modifier::BOLD)
    }

    pub fn ink_style(&self) -> Style {
        Style::default().fg(self.ink)
    }

    pub fn dim_style(&self) -> Style {
        Style::default().fg(self.ink_dim)
    }

    /// Borde fino de un marco.
    pub fn line_style(&self) -> Style {
        Style::default().fg(self.line)
    }

    /// Esquineros de un marco: `signal` si está activo, `line_strong` si no.
    pub fn frame_style(&self, active: bool) -> Style {
        Style::default().fg(if active {
            self.signal
        } else {
            self.line_strong
        })
    }

    /// Chapa invertida sobre `signal` (teclas, pestaña activa).
    pub fn chip_style(&self) -> Style {
        Style::default()
            .fg(self.on_signal)
            .bg(self.signal)
            .add_modifier(Modifier::BOLD)
    }

    pub fn border_type(&self, style_name: &str) -> ratatui::widgets::BorderType {
        match style_name.to_lowercase().as_str() {
            "rounded" => ratatui::widgets::BorderType::Rounded,
            "double" => ratatui::widgets::BorderType::Double,
            "thick" => ratatui::widgets::BorderType::Thick,
            _ => ratatui::widgets::BorderType::Plain,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DENNO: [&str; 5] = ["sec9", "neotokyo", "wired", "bebop", "valkyrie"];
    const MODES: [ColorMode; 4] = [
        ColorMode::TrueColor,
        ColorMode::Ansi256,
        ColorMode::Ansi16,
        ColorMode::Mono,
    ];

    #[test]
    fn unknown_name_falls_back_to_sec9() {
        assert_eq!(Theme::get("no-existe", false).id, "sec9");
        assert_eq!(Theme::get("MOCHA", false).id, "mocha");
        assert_eq!(Theme::get("sec9", false).bg, Color::Rgb(5, 12, 11));
    }

    #[test]
    fn all_themes_resolve_in_all_modes() {
        for name in THEME_NAMES {
            for mode in MODES {
                for dimmed in [false, true] {
                    let t = Theme::resolve(name, dimmed, mode);
                    assert_eq!(t.is_dimmed, dimmed);
                    assert_eq!(t.bg_contrast(), t.on_signal);
                    match mode {
                        ColorMode::Mono => assert_eq!(t.id, "monochrome"),
                        ColorMode::Ansi256 => {
                            assert!(!matches!(t.ink, Color::Rgb(..)), "{name}")
                        }
                        ColorMode::Ansi16 => assert!(
                            !matches!(t.ink, Color::Rgb(..) | Color::Indexed(_)),
                            "{name}"
                        ),
                        ColorMode::TrueColor => {}
                    }
                }
            }
        }
    }

    #[test]
    fn legacy_themes_keep_terminal_background() {
        for name in ["mocha", "nord", "cyberpunk", "monochrome"] {
            let t = Theme::get(name, false);
            assert_eq!(t.bg, Color::Reset);
            assert!(!t.paints_background());
        }
        assert!(Theme::get("sec9", false).paints_background());
    }

    #[test]
    fn monochrome_uses_only_named_colors() {
        let t = Theme::get("monochrome", false);
        for c in [t.ink, t.signal, t.caution, t.alert, t.line, t.on_signal] {
            assert!(matches!(
                c,
                Color::White | Color::Gray | Color::DarkGray | Color::Black | Color::Reset
            ));
        }
    }

    #[test]
    fn dim_mixes_toward_background() {
        let live = Theme::get("sec9", false);
        let dim = Theme::get("sec9", true);
        assert_eq!(dim.ink, mix(live.ink, live.bg, 0.40));
        assert_eq!(dim.bg, live.bg);
        let l_live = relative_luminance(live.signal).unwrap();
        let l_dim = relative_luminance(dim.signal).unwrap();
        assert!(l_dim < l_live);
        // Fondo del terminal: referencia negra
        let mocha = Theme::get("mocha", true);
        assert_eq!(
            mocha.ink,
            mix(Theme::get("mocha", false).ink, BLACK_RGB, 0.40)
        );
    }

    #[test]
    fn standby_stays_readable() {
        for name in DENNO.iter().chain(&["claro"]) {
            let t = Theme::get(name, true);
            let live = Theme::get(name, false);
            for (slot, c, orig, min) in [
                ("ink", t.ink, live.ink, 5.0_f64),
                ("ink_muted", t.ink_muted, live.ink_muted, 4.0),
                ("ink_dim", t.ink_dim, live.ink_dim, 3.0),
                ("signal", t.signal, live.signal, 3.0),
                ("alert", t.alert, live.alert, 3.0),
            ] {
                let r = contrast_ratio(c, t.bg).unwrap();
                let r0 = contrast_ratio(orig, t.bg).unwrap();
                assert!(r >= min.min(r0) - 0.01, "{name} standby {slot} = {r:.2}");
                assert!(r <= r0 + 0.01, "{name} {slot}: atenuar no aclara");
            }
        }
    }

    #[test]
    fn state_colors_stay_distinct_in_256_and_16() {
        let mut fails = Vec::new();
        for name in THEME_NAMES.iter().filter(|n| **n != "monochrome") {
            for mode in [ColorMode::Ansi256, ColorMode::Ansi16] {
                let t = Theme::resolve(name, false, mode);
                for (a, ca, b, cb) in [
                    ("signal", t.signal, "caution", t.caution),
                    ("signal", t.signal, "alert", t.alert),
                    ("caution", t.caution, "alert", t.alert),
                ] {
                    if ca == cb {
                        fails.push(format!("{name} {mode:?}: {a} == {b} ({ca:?})"));
                    }
                }
            }
        }
        assert!(fails.is_empty(), "{fails:#?}");
    }

    #[test]
    fn mix_endpoints() {
        let a = Color::Rgb(10, 20, 30);
        let b = Color::Rgb(110, 220, 130);
        assert_eq!(mix(a, b, 0.0), a);
        assert_eq!(mix(a, b, 1.0), b);
        assert_eq!(mix(a, b, 0.5), Color::Rgb(60, 120, 80));
        assert_eq!(mix(Color::Reset, b, 0.5), Color::Reset);
    }

    #[test]
    fn ansi_conversions() {
        assert_eq!(to_ansi256(Color::Rgb(0, 0, 0)), Color::Indexed(16));
        assert_eq!(to_ansi256(Color::Rgb(255, 255, 255)), Color::Indexed(231));
        assert_eq!(to_ansi256(Color::Rgb(128, 128, 128)), Color::Indexed(244));
        assert_eq!(to_ansi256(Color::Rgb(255, 0, 0)), Color::Indexed(196));
        assert_eq!(to_ansi16(Color::Rgb(250, 10, 5)), Color::LightRed);
        assert_eq!(to_ansi16(Color::Rgb(5, 12, 11)), Color::Black);
        assert_eq!(to_ansi16(Color::Reset), Color::Reset);
    }

    #[test]
    fn detect_color_mode() {
        use ColorMode::*;
        let d = ColorMode::detect_with;
        assert_eq!(d("auto", Some("1"), Some("truecolor"), Some("xterm")), Mono);
        assert_eq!(d("auto", Some(""), Some("truecolor"), None), TrueColor);
        assert_eq!(d("truecolor", Some("1"), None, None), TrueColor);
        assert_eq!(d("256", Some("1"), None, None), Ansi256);
        assert_eq!(d("16", Some("1"), None, None), Ansi16);
        assert_eq!(d("auto", None, Some("24bit"), Some("linux")), TrueColor);
        assert_eq!(d("auto", None, None, Some("xterm-256color")), Ansi256);
        assert_eq!(d("auto", None, None, Some("linux")), Ansi16);
        assert_eq!(d("auto", None, None, None), TrueColor);
        assert_eq!(d("cualquiera", None, None, Some("screen")), TrueColor);
    }

    /// Pares que hoy no cumplen la tabla de reglas en los temas incluidos
    /// (medidos; se corrigen en el paso de ajustes de contraste).
    const KNOWN_FAILURES: &[&str] = &[];

    #[test]
    fn contrast_rules_hold_for_builtin_themes() {
        let mut failures = Vec::new();
        for name in DENNO.iter().chain(&["claro"]) {
            for f in contrast_rules::check(&Theme::get(name, false)) {
                failures.push(format!("{name}: {f}"));
            }
        }
        let unexpected: Vec<_> = failures
            .iter()
            .filter(|f| !KNOWN_FAILURES.iter().any(|k| f.starts_with(k)))
            .collect();
        assert!(unexpected.is_empty(), "contraste: {unexpected:#?}");
    }

    #[test]
    fn registry_caches_and_matches_direct_build() {
        let reg = ThemeRegistry::builtin();
        assert_eq!(reg.names().count(), THEME_NAMES.len());
        let a = reg.resolve("bebop", DimLevel::None, false, ColorMode::Ansi256);
        let b = reg.resolve("BEBOP", DimLevel::None, false, ColorMode::Ansi256);
        assert_eq!(reg.cached_len(), 1, "misma clave, una sola resolución");
        assert_eq!(format!("{a:?}"), format!("{b:?}"));
        reg.resolve("bebop", DimLevel::Standby, false, ColorMode::Ansi256);
        assert_eq!(reg.cached_len(), 2);
        assert_eq!(reg.cycle("monochrome", true), "sec9");
        assert_eq!(reg.cycle("sec9", false), "monochrome");
        assert!(reg.contains("Nord") && !reg.contains("nope"));
    }

    #[test]
    fn denno_ink_contrast_aa() {
        // WCAG AA (4.5:1) para los tres niveles de texto sobre las tres superficies.
        // Si algún par falla no se tocan los hex: se reporta el par.
        let mut failures = Vec::new();
        for name in DENNO {
            let t = Theme::get(name, false);
            for (iname, ink) in [
                ("ink", t.ink),
                ("ink_muted", t.ink_muted),
                ("ink_dim", t.ink_dim),
            ] {
                for (sname, surf) in [("bg", t.bg), ("panel", t.panel), ("panel2", t.panel2)] {
                    let r = contrast_ratio(ink, surf).unwrap();
                    if r < 4.5 {
                        failures.push(format!("{name}: {iname}/{sname} = {r:.2}"));
                    }
                }
            }
        }
        assert!(failures.is_empty(), "contraste < 4.5: {failures:?}");
    }

    /// Volcado estable de los 23 slots (para el golden de equivalencia).
    fn golden_line(t: &Theme) -> String {
        format!(
            "{} dim={} bg={:?} panel={:?} panel2={:?} line={:?} line_strong={:?} tick={:?} ink={:?} ink_muted={:?} ink_dim={:?} signal={:?} signal_soft={:?} on_signal={:?} data={:?} data_soft={:?} caution={:?} caution_soft={:?} on_caution={:?} alert={:?} alert_soft={:?} on_alert={:?} nominal={:?} focus={:?} selection={:?}",
            t.id, t.is_dimmed, t.bg, t.panel, t.panel2, t.line, t.line_strong, t.tick, t.ink,
            t.ink_muted, t.ink_dim, t.signal, t.signal_soft, t.on_signal, t.data, t.data_soft,
            t.caution, t.caution_soft, t.on_caution, t.alert, t.alert_soft, t.on_alert,
            t.nominal, t.focus, t.selection
        )
    }

    fn golden_dump() -> String {
        let mut out = String::new();
        for name in THEME_NAMES {
            for mode in MODES {
                for dimmed in [false, true] {
                    let t = Theme::resolve(name, dimmed, mode);
                    out.push_str(&format!("{name} {mode:?} {}\n", golden_line(&t)));
                }
            }
        }
        out
    }

    /// Los 9 temas en los 4 modos y con/sin atenuar deben resolver a los
    /// mismos colores que el golden (`golden.txt`). Para regenerarlo a
    /// propósito: `SENTINUX_BLESS=1 cargo test golden`.
    #[test]
    fn golden_equivalence() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/ui/theme/golden.txt");
        let now = golden_dump();
        if std::env::var("SENTINUX_BLESS").is_ok() {
            std::fs::write(path, &now).unwrap();
        }
        let want = std::fs::read_to_string(path).unwrap().replace("\r\n", "\n");
        for (a, b) in want.lines().zip(now.lines()) {
            assert_eq!(a, b);
        }
        assert_eq!(want.lines().count(), now.lines().count());
    }

    #[test]
    fn night_palette_is_amber_readable_and_cached_separately() {
        let reg = ThemeRegistry::builtin();
        for name in DENNO {
            let day = reg.resolve(name, DimLevel::None, false, ColorMode::TrueColor);
            let t = reg.resolve(name, DimLevel::None, true, ColorMode::TrueColor);
            assert!(t.is_night && !day.is_night);
            let fails = contrast_rules::check(&t);
            assert!(fails.is_empty(), "{name} noche: {fails:?}");
            // Sin canal azul dominante en ningún slot de texto/acento
            for c in [
                t.ink,
                t.ink_muted,
                t.ink_dim,
                t.signal,
                t.data,
                t.caution,
                t.alert,
            ] {
                let Color::Rgb(r, g, b) = c else { panic!() };
                assert!(r >= g && g >= b, "{name}: {c:?} no es ámbar");
            }
        }
        // Temas con fondo del terminal: no se pinta fondo de noche
        let mocha = reg.resolve("mocha", DimLevel::None, true, ColorMode::TrueColor);
        assert!(!mocha.paints_background() && mocha.is_night);
        // monochrome (colores con nombre) no cambia
        let mono = reg.resolve("monochrome", DimLevel::None, true, ColorMode::TrueColor);
        assert!(!mono.is_night);
        // Noche + salvapantallas y en 16 colores también resuelven
        let t = reg.resolve("sec9", DimLevel::Standby, true, ColorMode::Ansi16);
        assert!(t.is_dimmed && t.is_night && !matches!(t.ink, Color::Rgb(..)));
    }
}
