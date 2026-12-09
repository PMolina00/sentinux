//! Widgets HUD del sistema DENNŌ traducidos a celdas de terminal.
//!
//! Todos son sin estado: se construyen, se dibujan y se tiran. Las animaciones
//! (lámpara con parpadeo, escáner) dependen solo de `Ctx::frame` (250 ms).

use crate::i18n::Language;
use crate::ui::Ctx;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::Frame;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

// ---------------------------------------------------------------------------
// Texto
// ---------------------------------------------------------------------------

/// Ancho de `s` en celdas de terminal (CJK y emoji ocupan 2).
pub fn cell_width(s: &str) -> usize {
    UnicodeWidthStr::width(s)
}

/// Total width in terminal cells of a row of spans.
pub fn spans_width(spans: &[Span]) -> usize {
    spans.iter().map(|s| cell_width(&s.content)).sum()
}

/// Corta `s` para que ocupe como máximo `max` celdas, sin partir grafemas.
/// Si corta, termina en `…` (que cuenta 1 celda).
pub fn truncate_cells(s: &str, max: usize) -> String {
    if cell_width(s) <= max {
        return s.to_string();
    }
    if max == 0 {
        return String::new();
    }
    let budget = max - 1;
    let mut out = String::new();
    let mut used = 0;
    for g in s.graphemes(true) {
        let w = cell_width(g);
        if used + w > budget {
            break;
        }
        out.push_str(g);
        used += w;
    }
    out.push('…');
    out
}

fn is_lang_en(ctx: &Ctx) -> bool {
    ctx.i18n.lang == Language::En
}

fn put(buf: &mut Buffer, x: u16, y: u16, s: &str, style: Style) {
    if let Some(cell) = buf.cell_mut((x, y)) {
        cell.set_symbol(s);
        cell.set_style(style);
    }
}

// ---------------------------------------------------------------------------
// HudFrame
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum FrameVariant {
    /// Borde fino con esquineros gruesos.
    #[default]
    Bracket,
    /// Como `Bracket` con chaflán `╱` arriba-izquierda y abajo-derecha.
    Plate,
    /// Sin borde: solo la cabecera en una fila.
    Bare,
}

/// Marco de tarjeta: label + eco japonés + código + regla opcional.
#[derive(Clone, Debug, Default)]
pub struct HudFrame<'a> {
    pub label: &'a str,
    pub jp: Option<&'a str>,
    pub code: Option<&'a str>,
    pub active: bool,
    pub variant: FrameVariant,
    pub ruler: bool,
}

impl<'a> HudFrame<'a> {
    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            ..Default::default()
        }
    }
    pub fn jp(mut self, jp: &'a str) -> Self {
        self.jp = Some(jp);
        self
    }
    pub fn code(mut self, code: &'a str) -> Self {
        self.code = Some(code);
        self
    }
    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }
    pub fn variant(mut self, variant: FrameVariant) -> Self {
        self.variant = variant;
        self
    }
    pub fn ruler(mut self, ruler: bool) -> Self {
        self.ruler = ruler;
        self
    }

    /// Atajo para dibujar sobre el `Frame`.
    pub fn render_frame(self, f: &mut Frame, area: Rect, ctx: &Ctx) -> Rect {
        self.render(f.buffer_mut(), area, ctx)
    }

    /// Dibuja el marco y devuelve el interior utilizable. Con un área menor a
    /// 3x3 no dibuja nada y devuelve un `Rect` vacío.
    pub fn render(self, buf: &mut Buffer, area: Rect, ctx: &Ctx) -> Rect {
        let area = area.intersection(buf.area);
        if area.width < 3 || area.height < 3 {
            return Rect::default();
        }
        let t = ctx.theme;
        if ctx.paint_bg {
            buf.set_style(area, Style::default().bg(t.panel));
        }

        let mut interior = if self.variant == FrameVariant::Bare {
            self.draw_header(buf, area.x, area.y, area.width, ctx);
            Rect {
                x: area.x,
                y: area.y + 1,
                width: area.width,
                height: area.height - 1,
            }
        } else {
            self.draw_border(buf, area, ctx);
            self.draw_header(buf, area.x + 2, area.y, area.width.saturating_sub(4), ctx);
            Rect {
                x: area.x + 1,
                y: area.y + 1,
                width: area.width - 2,
                height: area.height - 2,
            }
        };

        if self.ruler && !ctx.vga && interior.height > 0 && interior.width > 0 {
            let style = Style::default().fg(t.tick);
            let (dash, mark) = if ctx.ascii {
                ("-", "+")
            } else {
                ("┄", "┊")
            };
            for i in 0..interior.width {
                let sym = if i % 8 == 7 { mark } else { dash };
                put(buf, interior.x + i, interior.y, sym, style);
            }
            interior.y += 1;
            interior.height -= 1;
        }
        interior
    }

    fn draw_border(&self, buf: &mut Buffer, area: Rect, ctx: &Ctx) {
        let t = ctx.theme;
        let line = t.line_style();
        let corner = t.frame_style(self.active);
        let (l, r, top, bottom) = (area.left(), area.right() - 1, area.top(), area.bottom() - 1);
        let plate = self.variant == FrameVariant::Plate;

        let (h, v, c) = if ctx.ascii {
            ("-", "|", ["+", "+", "+", "+"])
        } else {
            ("─", "│", ["┌", "┐", "└", "┘"])
        };
        for x in l..=r {
            put(buf, x, top, h, line);
            put(buf, x, bottom, h, line);
        }
        for y in top..=bottom {
            put(buf, l, y, v, line);
            put(buf, r, y, v, line);
        }
        put(buf, l, top, c[0], line);
        put(buf, r, top, c[1], line);
        put(buf, l, bottom, c[2], line);
        put(buf, r, bottom, c[3], line);
        // Perfil VGA ruidoso: borde fino sin esquineros gruesos (el foco se marca
        // con el color de las cuatro esquinas)
        if ctx.vga {
            for (x, y, sym) in [
                (l, top, c[0]),
                (r, top, c[1]),
                (l, bottom, c[2]),
                (r, bottom, c[3]),
            ] {
                put(buf, x, y, sym, corner);
            }
            return;
        }

        // Esquineros de 2 celdas
        let (hh, vv, k, chamfer) = if ctx.ascii {
            ("-", "|", ["+", "+", "+", "+"], "/")
        } else {
            ("━", "┃", ["┏", "┓", "┗", "┛"], "╱")
        };
        let tl = if plate { chamfer } else { k[0] };
        let br = if plate { chamfer } else { k[3] };
        put(buf, l, top, tl, corner);
        put(buf, l + 1, top, hh, corner);
        put(buf, r - 1, top, hh, corner);
        put(buf, r, top, k[1], corner);
        put(buf, l, bottom, k[2], corner);
        put(buf, l + 1, bottom, hh, corner);
        put(buf, r - 1, bottom, hh, corner);
        put(buf, r, bottom, br, corner);
        if top + 1 < bottom {
            put(buf, l, top + 1, vv, corner);
            put(buf, r, top + 1, vv, corner);
        }
    }

    /// Cabecera en `width` celdas desde `x`: ` LABEL ` + eco jp + código a la derecha.
    fn draw_header(&self, buf: &mut Buffer, x: u16, y: u16, width: u16, ctx: &Ctx) {
        let t = ctx.theme;
        let avail = width as usize;
        if avail == 0 {
            return;
        }
        let label_style = Style::default()
            .fg(if self.active { t.signal } else { t.ink })
            .add_modifier(Modifier::BOLD);
        let dim = Style::default().fg(t.ink_dim);

        let label = if self.label.is_empty() {
            String::new()
        } else {
            format!(" {} ", self.label.to_uppercase())
        };
        let label = truncate_cells(&label, avail);
        let used = cell_width(&label);

        let code = self
            .code
            .map(|c| format!(" {c} "))
            .filter(|c| used + cell_width(c) <= avail);
        let code_w = code.as_deref().map_or(0, cell_width);

        buf.set_stringn(x, y, &label, avail, label_style);

        if ctx.jp {
            if let Some(jp) = self.jp {
                let jp = format!("{jp} ");
                let jw = cell_width(&jp);
                if used + jw + code_w <= avail {
                    buf.set_stringn(x + used as u16, y, &jp, jw, dim);
                }
            }
        }

        if let Some(code) = code {
            let cx = x + (avail - code_w) as u16;
            buf.set_stringn(cx, y, &code, code_w, dim);
        }
    }
}

// ---------------------------------------------------------------------------
// SegmentMeter
// ---------------------------------------------------------------------------

/// Medidor segmentado `▰▰▰▱▱▱ 42%` con umbrales de precaución y límite.
#[derive(Clone, Debug)]
pub struct SegmentMeter {
    /// Fracción 0..1 (se recorta; NaN cuenta como 0).
    pub value: f64,
    /// Cantidad fija de segmentos; `None` = según el ancho (8..24).
    pub segments: Option<u16>,
    /// Texto tras la barra; `None` = porcentaje.
    pub readout: Option<String>,
    pub warn: f64,
    pub crit: f64,
}

impl SegmentMeter {
    pub fn new(value: f64) -> Self {
        Self {
            value,
            segments: None,
            readout: None,
            warn: 0.75,
            crit: 0.9,
        }
    }
    pub fn segments(mut self, n: u16) -> Self {
        self.segments = Some(n);
        self
    }
    pub fn readout(mut self, s: impl Into<String>) -> Self {
        self.readout = Some(s.into());
        self
    }
    pub fn thresholds(mut self, warn: f64, crit: f64) -> Self {
        self.warn = warn;
        self.crit = crit;
        self
    }

    fn clamped(&self) -> f64 {
        if self.value.is_nan() {
            0.0
        } else {
            self.value.clamp(0.0, 1.0)
        }
    }

    /// Palabra de nivel: `ALTO`/`HIGH` (≥ warn) o `LÍMITE`/`LIMIT` (≥ crit).
    pub fn level_word(&self, ctx: &Ctx) -> Option<&'static str> {
        let v = self.clamped();
        let en = is_lang_en(ctx);
        if v >= self.crit {
            Some(if en { "LIMIT" } else { "LÍMITE" })
        } else if v >= self.warn {
            Some(if en { "HIGH" } else { "ALTO" })
        } else {
            None
        }
    }

    /// La línea completa para un ancho de `width` celdas (para usar en `Paragraph`).
    pub fn line(&self, width: u16, ctx: &Ctx) -> Line<'static> {
        let t = ctx.theme;
        let v = self.clamped();
        let readout = self
            .readout
            .clone()
            .unwrap_or_else(|| format!("{}%", (v * 100.0).round() as u32));
        // Palabra de nivel con glifo: ▲ ALTO / ✕ LÍMITE (el color nunca va solo)
        let word = self.level_word(ctx).map(|w| {
            let g = match (v >= self.crit, ctx.ascii) {
                (true, false) => "✕",
                (false, false) => "▲",
                (true, true) => "X",
                (false, true) => "^",
            };
            format!("{g} {w}")
        });
        let text = format!(
            " {}{}",
            readout,
            word.as_ref().map(|w| format!(" {w}")).unwrap_or_default()
        );
        let segs = self.segments.unwrap_or_else(|| {
            (width as usize)
                .saturating_sub(cell_width(&text))
                .clamp(8, 24) as u16
        });
        let lit = ((v * segs as f64).round() as u16).min(segs);
        let level = if v >= self.crit {
            t.alert
        } else if v >= self.warn {
            t.caution
        } else {
            t.signal
        };
        let (on, off) = if ctx.ascii {
            ("#", "-")
        } else {
            ("▰", "▱")
        };

        let mut spans = vec![
            Span::styled(on.repeat(lit as usize), Style::default().fg(level)),
            Span::styled(
                off.repeat((segs - lit) as usize),
                Style::default().fg(t.tick),
            ),
            Span::styled(
                format!(" {readout}"),
                Style::default().fg(t.ink).add_modifier(Modifier::BOLD),
            ),
        ];
        if let Some(w) = word {
            spans.push(Span::styled(
                format!(" {w}"),
                Style::default().fg(level).add_modifier(Modifier::BOLD),
            ));
        }
        Line::from(spans)
    }

    pub fn render(&self, buf: &mut Buffer, area: Rect, ctx: &Ctx) {
        let area = area.intersection(buf.area);
        if area.width == 0 || area.height == 0 {
            return;
        }
        let line = self.line(area.width, ctx);
        buf.set_line(area.x, area.y, &line, area.width);
    }
}

// ---------------------------------------------------------------------------
// StatusLamp
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LampState {
    Nominal,
    Active,
    Busy,
    Caution,
    Alert,
    Idle,
}

impl LampState {
    /// Palabra fija del estado (siempre se muestra: el color nunca va solo).
    pub fn word(self, lang: Language) -> &'static str {
        let (es, en) = match self {
            LampState::Nominal => ("EN LÍNEA", "ONLINE"),
            LampState::Active => ("ACTIVO", "ACTIVE"),
            LampState::Busy => ("PROCESANDO", "BUSY"),
            LampState::Caution => ("PRECAUCIÓN", "CAUTION"),
            LampState::Alert => ("FALLO", "FAULT"),
            LampState::Idle => ("EN ESPERA", "STANDBY"),
        };
        if lang == Language::En {
            en
        } else {
            es
        }
    }

    pub fn color(self, ctx: &Ctx) -> Color {
        let t = ctx.theme;
        match self {
            LampState::Nominal => t.nominal,
            LampState::Active => t.signal,
            LampState::Busy => t.data,
            LampState::Caution => t.caution,
            LampState::Alert => t.alert,
            LampState::Idle => t.ink_dim,
        }
    }
}

/// Lámpara de estado: `● PALABRA [label]`.
#[derive(Clone, Debug)]
pub struct StatusLamp {
    pub state: LampState,
    pub label: Option<String>,
    pub blink: bool,
    /// Reemplaza la palabra fija del estado cuando hay una más precisa (GUARDADO).
    pub word: Option<String>,
}

impl StatusLamp {
    pub fn new(state: LampState) -> Self {
        Self {
            state,
            label: None,
            blink: false,
            word: None,
        }
    }
    pub fn word(mut self, word: impl Into<String>) -> Self {
        self.word = Some(word.into().to_uppercase());
        self
    }
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
    pub fn blink(mut self, blink: bool) -> Self {
        self.blink = blink;
        self
    }

    /// Con `blink`, el LED se apaga la mitad de cada segundo (2 ticks on, 2 off).
    pub fn led_on(&self, frame: u64) -> bool {
        !self.blink || frame % 4 < 2
    }

    pub fn spans(&self, ctx: &Ctx) -> Vec<Span<'static>> {
        let t = ctx.theme;
        let color = self.state.color(ctx);
        let led = if self.led_on(ctx.frame) {
            Span::styled(
                if ctx.ascii { "*" } else { "●" },
                Style::default().fg(color),
            )
        } else {
            Span::styled(
                if ctx.ascii { "o" } else { "○" },
                Style::default().fg(t.ink_dim),
            )
        };
        let mut out = vec![
            led,
            Span::raw(" "),
            Span::styled(
                self.word
                    .clone()
                    .unwrap_or_else(|| self.state.word(ctx.i18n.lang).to_string()),
                Style::default().fg(color).add_modifier(Modifier::BOLD),
            ),
        ];
        if let Some(label) = &self.label {
            out.push(Span::styled(
                format!(" {label}"),
                Style::default().fg(t.ink),
            ));
        }
        out
    }

    pub fn line(&self, ctx: &Ctx) -> Line<'static> {
        Line::from(self.spans(ctx))
    }
}

// ---------------------------------------------------------------------------
// Readout
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tone {
    #[default]
    Ink,
    Signal,
    Data,
    Caution,
    Alert,
}

impl Tone {
    pub fn color(self, ctx: &Ctx) -> Color {
        let t = ctx.theme;
        match self {
            Tone::Ink => t.ink,
            Tone::Signal => t.signal,
            Tone::Data => t.data,
            Tone::Caution => t.caution,
            Tone::Alert => t.alert,
        }
    }
}

/// Lectura numérica: `LABEL 0014 ms`.
#[derive(Clone, Debug)]
pub struct Readout<'a> {
    pub label: &'a str,
    pub value: String,
    pub unit: Option<&'a str>,
    pub tone: Tone,
}

impl<'a> Readout<'a> {
    pub fn new(label: &'a str, value: impl Into<String>) -> Self {
        Self {
            label,
            value: value.into(),
            unit: None,
            tone: Tone::Ink,
        }
    }
    pub fn unit(mut self, unit: &'a str) -> Self {
        self.unit = Some(unit);
        self
    }
    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }

    pub fn spans(&self, ctx: &Ctx) -> Vec<Span<'static>> {
        let t = ctx.theme;
        let mut out = Vec::with_capacity(3);
        if !self.label.is_empty() {
            out.push(Span::styled(
                format!("{} ", self.label.to_uppercase()),
                t.label_style(),
            ));
        }
        out.push(Span::styled(
            self.value.clone(),
            Style::default()
                .fg(self.tone.color(ctx))
                .add_modifier(Modifier::BOLD),
        ));
        if let Some(unit) = self.unit {
            out.push(Span::styled(
                format!(" {unit}"),
                Style::default().fg(t.ink_muted),
            ));
        }
        out
    }

    pub fn line(&self, ctx: &Ctx) -> Line<'static> {
        Line::from(self.spans(ctx))
    }
}

/// Número con ceros a la izquierda: `pad_num(14, 4)` → `"0014"`.
pub fn pad_num(v: u64, width: usize) -> String {
    format!("{v:0width$}")
}

// ---------------------------------------------------------------------------
// HazardBanner
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HazardTone {
    Caution,
    Alert,
}

/// Franja de peligro: `╱╱╱` + chapa invertida `CAUTION`/`WARNING` + título + cuerpo.
#[derive(Clone, Debug)]
pub struct HazardBanner<'a> {
    pub tone: HazardTone,
    pub title: String,
    pub body: Vec<Line<'a>>,
}

impl<'a> HazardBanner<'a> {
    pub fn new(tone: HazardTone, title: impl Into<String>) -> Self {
        Self {
            tone,
            title: title.into(),
            body: Vec::new(),
        }
    }
    pub fn body(mut self, body: Vec<Line<'a>>) -> Self {
        self.body = body;
        self
    }

    /// Alto ideal: franja + título + cuerpo + franja.
    pub fn height(&self) -> u16 {
        (self.body.len() as u16).saturating_add(3)
    }

    pub fn render_frame(&self, f: &mut Frame, area: Rect, ctx: &Ctx) {
        self.render(f.buffer_mut(), area, ctx);
    }

    pub fn render(&self, buf: &mut Buffer, area: Rect, ctx: &Ctx) {
        let area = area.intersection(buf.area);
        if area.width == 0 || area.height == 0 {
            return;
        }
        let t = ctx.theme;
        let (tone, soft, on) = match self.tone {
            HazardTone::Caution => (t.caution, t.caution_soft, t.on_caution),
            HazardTone::Alert => (t.alert, t.alert_soft, t.on_alert),
        };
        let stripes = area.height >= 3;
        let mut y = area.y;
        let last = area.bottom() - 1;

        let stripe = |buf: &mut Buffer, y: u16| {
            let sym = if ctx.ascii { "/" } else { "╱" };
            let style = Style::default().fg(tone).add_modifier(Modifier::BOLD);
            for x in area.left()..area.right() {
                put(buf, x, y, sym, style);
            }
        };

        if stripes {
            stripe(buf, y);
            y += 1;
        }
        let content_bottom = if stripes { last } else { area.bottom() };
        let content = Rect {
            x: area.x,
            y,
            width: area.width,
            height: content_bottom - y,
        };
        buf.set_style(content, Style::default().bg(soft).fg(t.ink));

        // Fila de título: chapa invertida + título
        let word = match (self.tone, ctx.jp) {
            (HazardTone::Caution, false) => " CAUTION ",
            (HazardTone::Caution, true) => " CAUTION 注意 ",
            (HazardTone::Alert, false) => " WARNING ",
            (HazardTone::Alert, true) => " WARNING 警告 ",
        };
        let plate_style = Style::default()
            .fg(on)
            .bg(tone)
            .add_modifier(Modifier::BOLD);
        let w = area.width as usize;
        let (px, _) = buf.set_stringn(area.x, y, word, w, plate_style);
        let rest = w.saturating_sub((px - area.x) as usize);
        if rest > 1 {
            let title = truncate_cells(&self.title, rest - 1);
            buf.set_stringn(
                px + 1,
                y,
                &title,
                rest - 1,
                Style::default().fg(tone).add_modifier(Modifier::BOLD),
            );
        }
        y += 1;

        for line in &self.body {
            if y >= content_bottom {
                break;
            }
            buf.set_line(area.x + 1, y, line, area.width.saturating_sub(1));
            y += 1;
        }

        if stripes {
            stripe(buf, last);
        }
    }
}

// ---------------------------------------------------------------------------
// Scanner
// ---------------------------------------------------------------------------

/// Barrido de 16 celdas que va y vuelve, un paso por tick.
#[derive(Clone, Copy, Debug)]
pub struct Scanner {
    pub frame: u64,
}

impl Scanner {
    pub const WIDTH: usize = 16;

    pub fn new(frame: u64) -> Self {
        Self { frame }
    }

    /// Posición de la cabeza (0..16) en un vaivén de período 30.
    pub fn head(&self) -> usize {
        let period = (Self::WIDTH as u64 - 1) * 2;
        let p = (self.frame % period) as usize;
        if p < Self::WIDTH {
            p
        } else {
            period as usize - p
        }
    }

    pub fn line(&self, ctx: &Ctx) -> Line<'static> {
        let t = ctx.theme;
        let head = self.head();
        let ramp: [&str; 5] = if ctx.ascii {
            ["#", "=", "-", "-", "."]
        } else {
            ["█", "▇", "▅", "▃", "▂"]
        };
        let rest = if ctx.ascii { "." } else { "·" };
        let spans: Vec<Span<'static>> = (0..Self::WIDTH)
            .map(|i| {
                let d = i.abs_diff(head);
                if d == 0 {
                    Span::styled(ramp[0], t.signal_style())
                } else if d < ramp.len() {
                    Span::styled(ramp[d], Style::default().fg(t.signal))
                } else {
                    Span::styled(rest, Style::default().fg(t.tick))
                }
            })
            .collect();
        Line::from(spans)
    }
}

// ---------------------------------------------------------------------------
// kbd
// ---------------------------------------------------------------------------

/// Chip de tecla invertido: ` Q `.
pub fn kbd(key: &str, ctx: &Ctx) -> Span<'static> {
    Span::styled(format!(" {} ", key.to_uppercase()), ctx.theme.chip_style())
}

// ---------------------------------------------------------------------------
// TitleCard
// ---------------------------------------------------------------------------

/// Tarjeta de título al estilo de los rótulos de episodio: número enorme en
/// dígitos de bloque (`signal`), a la derecha el título en MAYÚSCULAS BOLD
/// (`ink`) y debajo `meta` (`ink_dim`). El eco japonés va vertical, un carácter
/// por fila, pegado al borde derecho y solo con `ctx.jp`.
///
/// Con menos de 3 filas o sin ancho para los dígitos se reduce a una línea:
/// `304 TÍTULO · meta`. No se anima.
#[derive(Clone, Debug, Default)]
pub struct TitleCard<'a> {
    pub number: String,
    pub title: String,
    pub jp: Option<&'a str>,
    pub meta: Option<String>,
}

impl<'a> TitleCard<'a> {
    pub fn new(number: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            number: number.into(),
            title: title.into(),
            ..Default::default()
        }
    }
    pub fn jp(mut self, jp: &'a str) -> Self {
        self.jp = Some(jp);
        self
    }
    pub fn meta(mut self, meta: impl Into<String>) -> Self {
        self.meta = Some(meta.into());
        self
    }

    /// Alto ideal (los dígitos de bloque).
    pub fn height(&self) -> u16 {
        crate::ui::widgets::big_clock::DIGIT_ROWS
    }

    /// Ancho ideal en celdas: dígitos + separación + el texto más largo + eco.
    pub fn width(&self, ctx: &Ctx) -> u16 {
        let num = crate::ui::widgets::BigClock::width(&self.number) as usize;
        let text = cell_width(&self.title).max(self.meta.as_deref().map_or(0, cell_width));
        let jp = if ctx.jp && self.jp.is_some() { 3 } else { 0 };
        (num + 2 + text + jp).min(u16::MAX as usize) as u16
    }

    pub fn render(&self, buf: &mut Buffer, area: Rect, ctx: &Ctx) {
        use crate::ui::widgets::BigClock;
        let area = area.intersection(buf.area);
        if area.width == 0 || area.height == 0 {
            return;
        }
        let t = ctx.theme;
        let num_style = Style::default().fg(t.signal).add_modifier(Modifier::BOLD);
        let title_style = Style::default().fg(t.ink).add_modifier(Modifier::BOLD);
        let meta_style = Style::default().fg(t.ink_dim);
        let title = self.title.to_uppercase();

        // Eco vertical: una columna de 2 celdas a la derecha
        let jp_chars: Vec<String> = match (ctx.jp, self.jp) {
            (true, Some(jp)) => jp.graphemes(true).map(str::to_string).collect(),
            _ => Vec::new(),
        };
        let jp_w = jp_chars.iter().map(|g| cell_width(g)).max().unwrap_or(0) as u16;
        let jp_cols = if jp_w > 0 && area.width > jp_w + 4 {
            jp_w + 1
        } else {
            0
        };
        let body_w = area.width - jp_cols;

        let num_w = BigClock::width(&self.number);
        let big = area.height >= self.height() && num_w + 3 <= body_w;
        if big {
            for (i, line) in BigClock::lines(&self.number, num_style, true, ctx.ascii)
                .iter()
                .enumerate()
            {
                buf.set_line(area.x, area.y + i as u16, line, num_w);
            }
            let tx = area.x + num_w + 2;
            let tw = (body_w - num_w - 2) as usize;
            // Título en la fila del medio de los dígitos, meta debajo
            let ty = area.y + 1;
            buf.set_stringn(tx, ty, truncate_cells(&title, tw), tw, title_style);
            if let Some(meta) = &self.meta {
                if ty + 1 < area.bottom() {
                    buf.set_stringn(tx, ty + 1, truncate_cells(meta, tw), tw, meta_style);
                }
            }
        } else {
            // Una línea: número normal + título + meta
            let w = body_w as usize;
            let mut spans = vec![
                Span::styled(self.number.clone(), num_style),
                Span::raw(" "),
                Span::styled(title, title_style),
            ];
            if let Some(meta) = &self.meta {
                let sep = if ctx.ascii { " - " } else { " · " };
                spans.push(Span::styled(format!("{sep}{meta}"), meta_style));
            }
            let text: String = spans.iter().map(|s| s.content.as_ref()).collect();
            if cell_width(&text) <= w {
                buf.set_line(area.x, area.y, &Line::from(spans), body_w);
            } else {
                let cut = truncate_cells(&text, w);
                let n = cell_width(&self.number).min(w);
                buf.set_stringn(area.x, area.y, &cut, w, title_style);
                buf.set_style(
                    Rect {
                        x: area.x,
                        y: area.y,
                        width: n as u16,
                        height: 1,
                    },
                    num_style,
                );
            }
        }

        if jp_cols > 0 {
            let x = area.right() - jp_w;
            for (i, g) in jp_chars.iter().take(area.height as usize).enumerate() {
                buf.set_stringn(x, area.y + i as u16, g, jp_w as usize, meta_style);
            }
        }
    }
}

#[cfg(test)]
mod title_card_tests {
    use super::*;
    use crate::i18n::I18n;
    use crate::ui::theme::{ColorMode, Theme};
    use crate::ui::widgets::Icons;
    use ratatui::widgets::BorderType;

    fn ctx<'a>(
        theme: &'a Theme,
        icons: &'a Icons,
        i18n: &'a I18n,
        jp: bool,
        ascii: bool,
    ) -> Ctx<'a> {
        Ctx {
            theme,
            icons,
            i18n,
            border: BorderType::Plain,
            jp,
            frame: 0,
            ascii,
            paint_bg: false,
            color_mode: ColorMode::TrueColor,
            vga: false,
        }
    }

    fn rows(buf: &Buffer) -> Vec<String> {
        (0..buf.area.height)
            .map(|y| {
                (0..buf.area.width)
                    .map(|x| buf[(x, y)].symbol().to_string())
                    .collect()
            })
            .collect()
    }

    fn card() -> TitleCard<'static> {
        TitleCard::new("304", "sesión de prueba")
            .jp("電脳")
            .meta("SÁBADO 31 OCT")
    }

    #[test]
    fn big_number_title_and_meta() {
        let (theme, icons, i18n) = (
            Theme::get("sec9", false),
            Icons::from_style("unicode"),
            I18n::new("es"),
        );
        let c = ctx(&theme, &icons, &i18n, false, false);
        let mut buf = Buffer::empty(Rect::new(0, 0, 60, 3));
        {
            let a = buf.area;
            card().render(&mut buf, a, &c);
        }
        let r = rows(&buf);
        assert!(r[0].starts_with("▀▀█ █▀█ █ █"), "{r:?}");
        assert!(r[1].contains("SESIÓN DE PRUEBA"), "{r:?}");
        assert!(r[2].contains("SÁBADO 31 OCT"), "{r:?}");
        assert!(!r.concat().contains('電'), "sin eco con jp=false");
        assert_eq!(buf[(0, 0)].fg, theme.signal);
        assert!(buf[(0, 0)].modifier.contains(Modifier::BOLD));
        let x = r[1].find("SES").unwrap();
        let x = r[1][..x].chars().count() as u16;
        assert_eq!(buf[(x, 1)].fg, theme.ink);
        assert_eq!(buf[(x, 2)].fg, theme.ink_dim);
    }

    #[test]
    fn vertical_jp_echo_only_with_ctx_jp() {
        let (theme, icons, i18n) = (
            Theme::get("sec9", false),
            Icons::from_style("unicode"),
            I18n::new("es"),
        );
        let c = ctx(&theme, &icons, &i18n, true, false);
        let mut buf = Buffer::empty(Rect::new(0, 0, 40, 3));
        {
            let a = buf.area;
            card().render(&mut buf, a, &c);
        }
        assert_eq!(buf[(38, 0)].symbol(), "電");
        assert_eq!(buf[(38, 1)].symbol(), "脳");
        assert_eq!(buf[(38, 0)].fg, theme.ink_dim);
        assert!(card().width(&c) > card().width(&ctx(&theme, &icons, &i18n, false, false)));
    }

    #[test]
    fn falls_back_to_one_line_and_never_panics() {
        let (theme, icons, i18n) = (
            Theme::get("sec9", false),
            Icons::from_style("ascii"),
            I18n::new("es"),
        );
        for jp in [false, true] {
            let c = ctx(&theme, &icons, &i18n, jp, true);
            for (w, h) in [(0, 0), (1, 1), (20, 1), (20, 3), (8, 2), (80, 24)] {
                let mut buf = Buffer::empty(Rect::new(0, 0, w, h));
                card().render(&mut buf, Rect::new(0, 0, 500, 500), &c);
            }
            let mut buf = Buffer::empty(Rect::new(0, 0, 40, 1));
            {
                let a = buf.area;
                card().render(&mut buf, a, &c);
            }
            let r = rows(&buf);
            assert!(r[0].starts_with("304 SESIÓN DE PRUEBA - SÁBADO"), "{r:?}");
            // ASCII: dígitos con '#'
            let mut buf = Buffer::empty(Rect::new(0, 0, 60, 3));
            {
                let a = buf.area;
                card().render(&mut buf, a, &c);
            }
            assert!(rows(&buf)[0].starts_with("### ### # #"), "{:?}", rows(&buf));
        }
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::I18n;
    use crate::ui::theme::{ColorMode, Theme, THEME_NAMES};
    use crate::ui::widgets::Icons;
    use ratatui::backend::TestBackend;
    use ratatui::widgets::BorderType;
    use ratatui::Terminal;

    struct Fixture {
        theme: Theme,
        icons: Icons,
        i18n: I18n,
    }

    impl Fixture {
        fn new(theme: &str, lang: &str) -> Self {
            Self {
                theme: Theme::get(theme, false),
                icons: Icons::from_style("unicode"),
                i18n: I18n::new(lang),
            }
        }
        fn ctx(&self) -> Ctx<'_> {
            Ctx {
                theme: &self.theme,
                icons: &self.icons,
                i18n: &self.i18n,
                border: BorderType::Plain,
                jp: false,
                frame: 0,
                ascii: false,
                paint_bg: true,
                color_mode: ColorMode::TrueColor,
                vga: false,
            }
        }
    }

    /// Área "todo": los widgets la recortan contra el buffer.
    const ALL: Rect = Rect {
        x: 0,
        y: 0,
        width: 500,
        height: 500,
    };

    fn row(buf: &Buffer, y: u16) -> String {
        (0..buf.area.width)
            .map(|x| buf[(x, y)].symbol().to_string())
            .collect()
    }

    fn line_text(line: &Line) -> String {
        line.spans.iter().map(|s| s.content.as_ref()).collect()
    }

    // --- truncate ---

    #[test]
    fn truncate_ascii_and_accents() {
        assert_eq!(truncate_cells("Proceso-ñandú", 20), "Proceso-ñandú");
        assert_eq!(truncate_cells("Proceso-ñandú", 13), "Proceso-ñandú");
        assert_eq!(truncate_cells("Proceso-ñandú", 12), "Proceso-ñan…");
        assert_eq!(cell_width(&truncate_cells("Proceso-ñandú", 12)), 12);
        assert_eq!(truncate_cells("Proceso-ñandú", 1), "…");
        assert_eq!(truncate_cells("Proceso-ñandú", 0), "");
        // Grafema combinado (n + tilde combinante) no se parte
        let comb = "man\u{0303}ana";
        assert_eq!(truncate_cells(comb, 4), "man\u{0303}…");
    }

    #[test]
    fn truncate_cjk() {
        let s = "数据库服务进程名称很长";
        assert_eq!(cell_width(s), 22);
        let t = truncate_cells(s, 10);
        // 4 ideogramas (8 celdas) + … ; no cabe un 5º en 9 celdas
        assert_eq!(t, "数据库服…");
        assert!(cell_width(&t) <= 10);
        let t = truncate_cells(s, 2);
        assert_eq!(t, "…");
    }

    #[test]
    fn truncate_emoji_zwj() {
        let s = "👨‍👩‍👧 familia";
        let fam = "👨‍👩‍👧";
        for max in 0..=cell_width(s) + 1 {
            let t = truncate_cells(s, max);
            assert!(cell_width(&t) <= max, "max={max} -> {t:?}");
            // Nunca se parte la familia: o está entera o no está
            let has_part = t.contains('👨') || t.contains('👧');
            assert_eq!(has_part, t.starts_with(fam), "max={max} -> {t:?}");
        }
    }

    // --- HudFrame ---

    fn render_frame(frame: HudFrame, w: u16, h: u16, fx: &Fixture) -> (Buffer, Rect) {
        let mut buf = Buffer::empty(Rect::new(0, 0, w, h));
        let inner = frame.render(&mut buf, ALL, &fx.ctx());
        (buf, inner)
    }

    #[test]
    fn frame_tiny_areas_are_noop() {
        let fx = Fixture::new("sec9", "es");
        for (w, h) in [(0, 0), (2, 2), (2, 10), (10, 2)] {
            for v in [
                FrameVariant::Bracket,
                FrameVariant::Plate,
                FrameVariant::Bare,
            ] {
                let (buf, inner) = render_frame(HudFrame::new("cpu").variant(v), w, h, &fx);
                assert_eq!(inner, Rect::default());
                assert_eq!(buf, Buffer::empty(Rect::new(0, 0, w, h)));
            }
        }
    }

    #[test]
    fn frame_bracket_80x24() {
        let fx = Fixture::new("sec9", "es");
        let f = HudFrame::new("sistema")
            .code("SYS.01")
            .active(true)
            .ruler(true);
        let (buf, inner) = render_frame(f, 80, 24, &fx);
        assert_eq!(inner, Rect::new(1, 2, 78, 21));
        let top = row(&buf, 0);
        assert!(top.starts_with("┏━ SISTEMA ─"), "{top}");
        assert!(top.ends_with("─ SYS.01 ━┓"), "{top}");
        assert!(row(&buf, 1).starts_with("┃┄┄┄┄┄┄┄┊"));
        assert!(row(&buf, 2).starts_with("│ "));
        assert!(row(&buf, 23).starts_with("┗━──"));
        assert!(row(&buf, 23).ends_with("──━┛"));
        assert_eq!(buf[(0, 0)].fg, fx.theme.signal);
        assert_eq!(buf[(5, 0)].fg, fx.theme.signal); // label activo
        assert_eq!(buf[(10, 5)].bg, fx.theme.panel);
    }

    #[test]
    fn frame_plate_and_ascii() {
        let fx = Fixture::new("sec9", "es");
        let (buf, _) = render_frame(
            HudFrame::new("red").variant(FrameVariant::Plate),
            20,
            5,
            &fx,
        );
        assert_eq!(buf[(0, 0)].symbol(), "╱");
        assert_eq!(buf[(19, 4)].symbol(), "╱");
        assert_eq!(buf[(19, 0)].symbol(), "┓");
        assert_eq!(buf[(0, 0)].fg, fx.theme.line_strong);

        let mut buf = Buffer::empty(Rect::new(0, 0, 20, 5));
        let ctx = Ctx {
            ascii: true,
            ..fx.ctx()
        };
        HudFrame::new("red").ruler(true).render(&mut buf, ALL, &ctx);
        assert!(row(&buf, 0).starts_with("+- RED -"));
        assert_eq!(row(&buf, 1), "|-------+-------+--|");
        assert!(row(&buf, 0).is_ascii());
    }

    #[test]
    fn frame_bare_and_jp() {
        let fx = Fixture::new("sec9", "es");
        let mut buf = Buffer::empty(Rect::new(0, 0, 30, 4));
        let ctx = Ctx {
            jp: true,
            ..fx.ctx()
        };
        let inner = HudFrame::new("nodos")
            .jp("節点")
            .code("NOD")
            .variant(FrameVariant::Bare)
            .render(&mut buf, ALL, &ctx);
        assert_eq!(inner, Rect::new(0, 1, 30, 3));
        let top = row(&buf, 0);
        assert!(top.starts_with(" NODOS 節"), "{top}");
        assert!(top.trim_end().ends_with("NOD"), "{top}");
        // Sin jp no aparece el eco
        let mut buf = Buffer::empty(Rect::new(0, 0, 30, 4));
        HudFrame::new("nodos")
            .jp("節点")
            .variant(FrameVariant::Bare)
            .render(&mut buf, ALL, &fx.ctx());
        assert!(!row(&buf, 0).contains('節'));
    }

    #[test]
    fn frame_narrow_header_never_overflows() {
        let fx = Fixture::new("wired", "es");
        for w in 3..20 {
            let (buf, _) = render_frame(HudFrame::new("almacenamiento").code("STO"), w, 3, &fx);
            assert_eq!(buf[(w - 1, 0)].symbol(), "┓", "w={w}");
        }
    }

    #[test]
    fn frame_with_terminal_draw() {
        let fx = Fixture::new("neotokyo", "es");
        let mut term = Terminal::new(TestBackend::new(80, 24)).unwrap();
        term.draw(|f| {
            let inner = HudFrame::new("x").render_frame(f, f.area(), &fx.ctx());
            assert_eq!(inner.width, 78);
        })
        .unwrap();
    }

    // --- SegmentMeter ---

    #[test]
    fn meter_levels_and_words() {
        let fx = Fixture::new("sec9", "es");
        let ctx = fx.ctx();
        let l = SegmentMeter::new(0.42).segments(10).line(40, &ctx);
        assert_eq!(line_text(&l), "▰▰▰▰▱▱▱▱▱▱ 42%");
        assert_eq!(l.spans[0].style.fg, Some(fx.theme.signal));
        assert_eq!(l.spans[1].style.fg, Some(fx.theme.tick));

        let l = SegmentMeter::new(0.8).segments(10).line(40, &ctx);
        assert_eq!(line_text(&l), "▰▰▰▰▰▰▰▰▱▱ 80% ▲ ALTO");
        assert_eq!(l.spans[0].style.fg, Some(fx.theme.caution));

        let l = SegmentMeter::new(0.95).segments(10).line(40, &ctx);
        assert!(line_text(&l).ends_with("95% ✕ LÍMITE"));
        assert_eq!(l.spans[0].style.fg, Some(fx.theme.alert));

        let fx_en = Fixture::new("sec9", "en");
        let l = SegmentMeter::new(0.95).segments(4).line(40, &fx_en.ctx());
        assert!(line_text(&l).ends_with("LIMIT"));
    }

    #[test]
    fn meter_auto_segments_and_edge_values() {
        let fx = Fixture::new("sec9", "es");
        let ctx = fx.ctx();
        let count = |l: &Line| {
            line_text(l)
                .chars()
                .filter(|c| *c == '▰' || *c == '▱')
                .count()
        };
        assert_eq!(count(&SegmentMeter::new(0.5).line(0, &ctx)), 8);
        assert_eq!(count(&SegmentMeter::new(0.5).line(20, &ctx)), 16); // 20 - " 50%"
        assert_eq!(count(&SegmentMeter::new(0.5).line(200, &ctx)), 24);
        assert!(line_text(&SegmentMeter::new(f64::NAN).line(20, &ctx)).contains(" 0%"));
        assert!(line_text(&SegmentMeter::new(7.0).line(20, &ctx)).contains("100%"));
        let l = SegmentMeter::new(0.3)
            .readout("3.1/8G")
            .segments(8)
            .line(30, &ctx);
        assert_eq!(line_text(&l), "▰▰▱▱▱▱▱▱ 3.1/8G");

        let ascii = Ctx {
            ascii: true,
            ..fx.ctx()
        };
        let l = SegmentMeter::new(0.5).segments(8).line(30, &ascii);
        assert_eq!(line_text(&l), "####---- 50%");

        for (w, h) in [(0, 0), (2, 2), (80, 24)] {
            let mut buf = Buffer::empty(Rect::new(0, 0, w, h));
            SegmentMeter::new(0.5).render(&mut buf, ALL, &ctx);
        }
    }

    // --- StatusLamp ---

    #[test]
    fn lamp_words_colors_and_blink() {
        let fx = Fixture::new("sec9", "es");
        let ctx = fx.ctx();
        let l = StatusLamp::new(LampState::Nominal)
            .label("nodo1")
            .line(&ctx);
        assert_eq!(line_text(&l), "● EN LÍNEA nodo1");
        assert_eq!(l.spans[0].style.fg, Some(fx.theme.nominal));
        assert_eq!(
            line_text(&StatusLamp::new(LampState::Alert).line(&ctx)),
            "● FALLO"
        );
        let fx_en = Fixture::new("sec9", "en");
        assert_eq!(
            line_text(&StatusLamp::new(LampState::Idle).line(&fx_en.ctx())),
            "● STANDBY"
        );
        let lamp = StatusLamp::new(LampState::Busy).blink(true);
        let on: Vec<bool> = (0..8).map(|f| lamp.led_on(f)).collect();
        assert_eq!(on, [true, true, false, false, true, true, false, false]);
        let off_ctx = Ctx {
            frame: 2,
            ..fx.ctx()
        };
        let l = lamp.line(&off_ctx);
        assert_eq!(l.spans[0].content, "○");
        assert_eq!(l.spans[2].style.fg, Some(fx.theme.data));
        assert!(StatusLamp::new(LampState::Busy).led_on(3)); // sin blink, siempre on
        let ascii = Ctx {
            ascii: true,
            ..fx.ctx()
        };
        assert_eq!(
            StatusLamp::new(LampState::Active).spans(&ascii)[0].content,
            "*"
        );
    }

    // --- Readout ---

    #[test]
    fn readout_and_pad() {
        let fx = Fixture::new("bebop", "es");
        let ctx = fx.ctx();
        assert_eq!(pad_num(14, 4), "0014");
        assert_eq!(pad_num(12345, 4), "12345");
        let r = Readout::new("ping", pad_num(14, 4))
            .unit("ms")
            .tone(Tone::Data);
        let l = r.line(&ctx);
        assert_eq!(line_text(&l), "PING 0014 ms");
        assert_eq!(l.spans[0].style.fg, Some(fx.theme.ink_dim));
        assert_eq!(l.spans[1].style.fg, Some(fx.theme.data));
        assert_eq!(l.spans[2].style.fg, Some(fx.theme.ink_muted));
        assert_eq!(line_text(&Readout::new("", "42").line(&ctx)), "42");
    }

    // --- HazardBanner ---

    #[test]
    fn hazard_banner_layout() {
        let fx = Fixture::new("sec9", "es");
        let ctx = fx.ctx();
        let b = HazardBanner::new(HazardTone::Caution, "Confirmar reinicio")
            .body(vec![Line::from("¿Reiniciar nodo1?")]);
        assert_eq!(b.height(), 4);
        let mut buf = Buffer::empty(Rect::new(0, 0, 40, 4));
        b.render(&mut buf, ALL, &ctx);
        assert_eq!(row(&buf, 0), "╱".repeat(40));
        assert!(row(&buf, 1).starts_with(" CAUTION  Confirmar reinicio"));
        assert!(row(&buf, 2).starts_with(" ¿Reiniciar nodo1?"));
        assert_eq!(row(&buf, 3), "╱".repeat(40));
        assert_eq!(buf[(1, 1)].bg, fx.theme.caution);
        assert_eq!(buf[(1, 1)].fg, fx.theme.on_caution);
        assert_eq!(buf[(30, 2)].bg, fx.theme.caution_soft);

        let jp = Ctx {
            jp: true,
            ascii: true,
            ..fx.ctx()
        };
        let mut buf = Buffer::empty(Rect::new(0, 0, 40, 3));
        HazardBanner::new(HazardTone::Alert, "Disco lleno").render(&mut buf, ALL, &jp);
        assert_eq!(row(&buf, 0), "/".repeat(40));
        assert!(row(&buf, 1).contains("WARNING 警"));
        assert_eq!(buf[(1, 1)].bg, fx.theme.alert);

        for (w, h) in [(0, 0), (2, 2), (80, 24), (5, 1)] {
            let mut buf = Buffer::empty(Rect::new(0, 0, w, h));
            b.render(&mut buf, ALL, &ctx);
        }
    }

    // --- Scanner ---

    #[test]
    fn scanner_sweeps_back_and_forth() {
        let fx = Fixture::new("sec9", "es");
        let ctx = fx.ctx();
        let heads: Vec<usize> = (0..32).map(|f| Scanner::new(f).head()).collect();
        assert_eq!(heads[0], 0);
        assert_eq!(heads[15], 15);
        assert_eq!(heads[16], 14);
        assert_eq!(heads[29], 1);
        assert_eq!(heads[30], 0);
        for f in 0..40 {
            let l = Scanner::new(f).line(&ctx);
            assert_eq!(l.spans.len(), Scanner::WIDTH);
            assert_eq!(l.width(), Scanner::WIDTH);
            assert_eq!(line_text(&l).matches('█').count(), 1);
        }
        assert!(line_text(&Scanner::new(0).line(&ctx)).starts_with("█▇▅▃▂·"));
    }

    // --- kbd ---

    #[test]
    fn kbd_chip() {
        let fx = Fixture::new("valkyrie", "es");
        let s = kbd("q", &fx.ctx());
        assert_eq!(s.content, " Q ");
        assert_eq!(s.style.fg, Some(fx.theme.on_signal));
        assert_eq!(s.style.bg, Some(fx.theme.signal));
    }

    // --- Todos los temas y modos ---

    #[test]
    fn all_widgets_all_themes_no_panic() {
        let modes = [
            ColorMode::TrueColor,
            ColorMode::Ansi256,
            ColorMode::Ansi16,
            ColorMode::Mono,
        ];
        for name in THEME_NAMES {
            for mode in modes {
                let theme = Theme::resolve(name, false, mode);
                let icons = Icons::from_style("ascii");
                let i18n = I18n::new("es");
                let ctx = Ctx {
                    theme: &theme,
                    icons: &icons,
                    i18n: &i18n,
                    border: BorderType::Plain,
                    jp: true,
                    frame: 3,
                    ascii: false,
                    paint_bg: theme.paints_background(),
                    color_mode: mode,
                    vga: false,
                };
                for (w, h) in [(0, 0), (2, 2), (80, 24)] {
                    let mut buf = Buffer::empty(Rect::new(0, 0, w, h));
                    let a = buf.area;
                    HudFrame::new("x").ruler(true).render(&mut buf, a, &ctx);
                    SegmentMeter::new(0.9).render(&mut buf, a, &ctx);
                    HazardBanner::new(HazardTone::Alert, "t").render(&mut buf, a, &ctx);
                }
                let _ = StatusLamp::new(LampState::Caution).blink(true).line(&ctx);
                let _ = Readout::new("a", "1").line(&ctx);
                let _ = Scanner::new(7).line(&ctx);
                let _ = kbd("esc", &ctx);
            }
        }
    }
}
