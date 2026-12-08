use crate::i18n::I18n;
use crate::models::{History, SystemMetrics};
use crate::ui::theme::{ColorMode, Theme};
use crate::ui::widgets::braille;
use crate::ui::widgets::{
    cell_width, truncate_cells, HudFrame, Icons, LampState, Readout, SegmentMeter, StatusLamp, Tone,
};
use crate::ui::{anim_frame, Ctx};
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Paragraph};
use ratatui::Frame;

// ---------------------------------------------------------------------------
// Utilidades compartidas por las tarjetas del dashboard
// ---------------------------------------------------------------------------

/// `Ctx` para las firmas viejas que reciben tema/iconos/idioma/borde sueltos.
/// Sin acceso a la configuración: sin ecos jp, ASCII si los iconos son ASCII
/// y fondo pintado si el tema tiene fondo propio (valor por defecto de
/// `ui.paint_background`). Las vistas con `Ctx` deben usar las variantes `_ctx`.
pub(crate) fn legacy_ctx<'a>(
    theme: &'a Theme,
    icons: &'a Icons,
    i18n: &'a I18n,
    border: BorderType,
) -> Ctx<'a> {
    Ctx {
        theme,
        icons,
        i18n,
        border,
        jp: false,
        frame: anim_frame(),
        ascii: icons.online == "[ON] ",
        paint_bg: theme.paints_background(),
        color_mode: ColorMode::TrueColor,
        vga: false,
    }
}

/// La regla bajo la cabecera solo si sobra alto: ≥ 8 filas interiores.
pub(crate) fn wants_ruler(area: Rect) -> bool {
    area.height >= 10
}

/// Corta a `w` celdas y rellena con espacios hasta `w` (CJK y emoji miden 2).
pub(crate) fn pad_cells(s: &str, w: usize) -> String {
    let mut out = truncate_cells(s, w);
    let used = cell_width(&out);
    out.extend(std::iter::repeat_n(' ', w.saturating_sub(used)));
    out
}

/// Tono por umbral (fracción 0..1): ≥ crit alerta, ≥ warn precaución.
pub(crate) fn level_tone(frac: f64, warn: f64, crit: f64) -> Tone {
    if frac >= crit {
        Tone::Alert
    } else if frac >= warn {
        Tone::Caution
    } else {
        Tone::Ink
    }
}

/// Palabra de nivel en el color del tono (nunca solo color).
fn word_span(word: &str, tone: Tone, ctx: &Ctx) -> Span<'static> {
    // Glifo de nivel (U7): ✕ crítico, ▲ alto; ASCII X y ^
    let glyph = match (tone, ctx.ascii) {
        (Tone::Alert, false) => "✕ ",
        (Tone::Alert, true) => "X ",
        (Tone::Caution, false) => "▲ ",
        (Tone::Caution, true) => "^ ",
        _ => "",
    };
    Span::styled(
        format!(" {glyph}{word}"),
        Style::default()
            .fg(tone.color(ctx))
            .add_modifier(Modifier::BOLD),
    )
}

/// `CPU 42 %` con tono y palabra ALTO/LÍMITE según los umbrales 0.75/0.9.
pub(crate) fn pct_spans(label: &str, pct: f32, ctx: &Ctx) -> Vec<Span<'static>> {
    let meter = SegmentMeter::new(pct as f64 / 100.0);
    let tone = level_tone(meter.value, meter.warn, meter.crit);
    let mut spans = Readout::new(label, format!("{:.0}", pct))
        .unit("%")
        .tone(tone)
        .spans(ctx);
    if let Some(w) = meter.level_word(ctx) {
        spans.push(word_span(w, tone, ctx));
    }
    spans
}

/// `TEMP 61.0 °C` en precaución desde `warn` y alerta desde `crit` (°C), con palabra.
pub(crate) fn temp_spans(
    label: &str,
    celsius: f32,
    warn: f32,
    crit: f32,
    ctx: &Ctx,
) -> Vec<Span<'static>> {
    let (tone, word) = if celsius >= crit {
        (Tone::Alert, Some(ctx.i18n.label_temp_critical()))
    } else if celsius >= warn {
        (Tone::Caution, Some(ctx.i18n.label_temp_high()))
    } else {
        (Tone::Ink, None)
    };
    let mut spans = Readout::new(label, format!("{:.1}", celsius))
        .unit("°C")
        .tone(tone)
        .spans(ctx);
    if let Some(w) = word {
        spans.push(word_span(w, tone, ctx));
    }
    spans
}

/// Pozo (lista de procesos, contenedores): fondo `panel2` si se pintan fondos.
pub(crate) fn fill_well(f: &mut Frame, area: Rect, ctx: &Ctx) {
    if ctx.paint_bg && area.width > 0 && area.height > 0 {
        f.render_widget(
            Block::default().style(Style::default().bg(ctx.theme.panel2)),
            area,
        );
    }
}

/// Fila `y` (relativa) de `area`, o `None` si no entra.
pub(crate) fn row(area: Rect, y: u16) -> Option<Rect> {
    (y < area.height && area.width > 0).then_some(Rect {
        x: area.x,
        y: area.y + y,
        width: area.width,
        height: 1,
    })
}

/// Separador entre grupos de una línea.
pub(crate) fn gap() -> Span<'static> {
    Span::raw("  ")
}

// ---------------------------------------------------------------------------
// Tarjeta SYS.01
// ---------------------------------------------------------------------------

/// Ancho visual de la columna de nombre de proceso (en celdas)
const PROC_NAME_CELLS: usize = 18;

pub fn render_system_card(
    f: &mut Frame,
    area: Rect,
    system: &SystemMetrics,
    theme: &Theme,
    icons: &Icons,
    i18n: &I18n,
    border_type: BorderType,
) {
    let ctx = legacy_ctx(theme, icons, i18n, border_type);
    render_system_card_ctx(f, area, system, &ctx);
}

/// Historiales opcionales de la tarjeta: con alto suficiente
/// (`HISTORY_MIN_ROWS` filas interiores) se dibujan como área braille bajo
/// el medidor de CPU y el de RAM. Sin historial la tarjeta es la de siempre.
#[derive(Clone, Copy, Default)]
pub struct SystemHistory<'a> {
    pub cpu: Option<&'a History>,
    pub ram: Option<&'a History>,
}

/// Filas interiores desde las que la tarjeta dibuja el historial braille.
pub(crate) const HISTORY_MIN_ROWS: u16 = 14;

/// Alto (en filas) de cada área de historial para un interior de `rows`.
fn history_rows(rows: u16) -> u16 {
    match rows {
        r if r < HISTORY_MIN_ROWS => 0,
        r if r < 20 => 2,
        _ => 3,
    }
}

/// CPU, RAM, Docker y top de procesos en un `HudFrame` `SYS.01`.
pub fn render_system_card_ctx(f: &mut Frame, area: Rect, system: &SystemMetrics, ctx: &Ctx) {
    render_system_card_hist(f, area, system, SystemHistory::default(), ctx);
}

/// Como `render_system_card_ctx`, con historial de CPU/RAM en braille si
/// el interior tiene al menos `HISTORY_MIN_ROWS` filas.
pub fn render_system_card_hist(
    f: &mut Frame,
    area: Rect,
    system: &SystemMetrics,
    history: SystemHistory<'_>,
    ctx: &Ctx,
) {
    let t = ctx.theme;
    let i18n = ctx.i18n;
    let inner = HudFrame::new(i18n.hud_label_system())
        .jp("処理")
        .code("SYS.01")
        .ruler(wants_ruler(area))
        .render_frame(f, area, ctx);

    if inner.height < 5 || inner.width == 0 {
        return;
    }
    let has_processes = !system.top_processes.is_empty() && inner.height >= 12;
    let label = t.label_style();
    let muted = Style::default().fg(t.ink_muted);

    // 1. CPU: medidor segmentado
    let meter_w = inner.width.saturating_sub(4);
    let mut cpu = vec![Span::styled("CPU ", label)];
    cpu.extend(
        SegmentMeter::new(system.cpu_global_usage as f64 / 100.0)
            .readout(format!("{:.1}%", system.cpu_global_usage))
            .line(meter_w, ctx)
            .spans,
    );

    // 2. Carga y temperatura
    let mut load = Readout::new(
        i18n.label_load(),
        format!(
            "{:.2} {:.2} {:.2}",
            system.load_avg_one, system.load_avg_five, system.load_avg_fifteen
        ),
    )
    .spans(ctx);
    // Carga de 1 min relativa a los núcleos: `1.68` solo no dice si es mucho
    if !system.cpu_cores.is_empty() {
        let n = system.cpu_cores.len();
        let pct = (system.load_avg_one / n as f64 * 100.0).round().max(0.0) as u32;
        load.push(Span::styled(
            format!(" ({})", i18n.load_of_cores(pct, n)),
            muted,
        ));
    }
    if let Some(temp) = system.cpu_temp_celsius {
        load.push(gap());
        load.extend(temp_spans(i18n.label_temp(), temp, 75.0, 85.0, ctx));
    }

    // 3. Núcleos
    let mut cores = Readout::new(i18n.label_cores(), system.cpu_cores.len().to_string()).spans(ctx);
    for (i, core) in system.cpu_cores.iter().take(4).enumerate() {
        cores.push(gap());
        cores.push(Span::styled(format!("C{i} "), label));
        let tone = level_tone(core.usage_percent as f64 / 100.0, 0.75, 0.9);
        cores.push(Span::styled(
            format!("{:.0}%", core.usage_percent),
            Style::default()
                .fg(tone.color(ctx))
                .add_modifier(Modifier::BOLD),
        ));
    }

    // 4. RAM: medidor segmentado
    let mut ram = vec![Span::styled("RAM ", label)];
    ram.extend(
        SegmentMeter::new(system.ram_used_percent as f64 / 100.0)
            .readout(format!("{:.1}%", system.ram_used_percent))
            .line(meter_w, ctx)
            .spans,
    );

    // 5. Detalle de RAM
    let gb = |b: u64| b as f64 / (1024.0 * 1024.0 * 1024.0);
    let mut ram_detail = Readout::new(
        i18n.label_used(),
        format!(
            "{:.2} / {:.2}",
            gb(system.ram_used_bytes),
            gb(system.ram_total_bytes)
        ),
    )
    .unit("GB")
    .spans(ctx);
    ram_detail.push(gap());
    ram_detail.extend(
        Readout::new(
            i18n.label_cache(),
            format!("{:.2}", gb(system.ram_cached_bytes)),
        )
        .unit("GB")
        .spans(ctx),
    );

    // 6. Docker / Compose
    let docker = docker_line(system, ctx);

    // Historial bajo cada medidor (solo con alto de sobra)
    let chart_h = history_rows(inner.height);
    let items = [
        Item::Text(Line::from(cpu)),
        Item::Chart(history.cpu.filter(|_| chart_h > 0)),
        Item::Text(Line::from(load)),
        Item::Text(Line::from(cores)),
        Item::Text(Line::from(ram)),
        Item::Chart(history.ram.filter(|_| chart_h > 0)),
        Item::Text(Line::from(ram_detail)),
        Item::Text(docker),
    ];
    let mut y = 0u16;
    for item in items {
        match item {
            Item::Text(line) => {
                if let Some(r) = row(inner, y) {
                    f.render_widget(Paragraph::new(line), r);
                }
                y += 1;
            }
            Item::Chart(Some(h)) => {
                render_history(f, inner, y, chart_h, h, ctx);
                y += chart_h;
            }
            Item::Chart(None) => {}
        }
    }

    // 7. Top procesos en el pozo
    if has_processes && y < inner.height {
        let well = Rect {
            x: inner.x,
            y: inner.y + y,
            width: inner.width,
            height: inner.height - y,
        };
        fill_well(f, well, ctx);
        let mut lines = vec![Line::from(Span::styled(i18n.title_processes(), label))];
        for proc in &system.top_processes {
            let mem_mb = proc.memory_bytes as f64 / (1024.0 * 1024.0);
            let value = Style::default().fg(t.ink).add_modifier(Modifier::BOLD);
            lines.push(Line::from(vec![
                Span::styled(format!("{:>6} ", proc.pid), Style::default().fg(t.ink_dim)),
                Span::styled(
                    format!("{} ", pad_cells(&proc.name, PROC_NAME_CELLS)),
                    Style::default().fg(t.ink),
                ),
                Span::styled(format!("{:>5.1}", proc.cpu_usage), value),
                Span::styled("% CPU ", muted),
                Span::styled(format!("{:>6.1}", mem_mb), value),
                Span::styled(" MB", muted),
            ]));
        }
        f.render_widget(Paragraph::new(lines), well);
    }
}

/// Fila del resumen: texto o (si hay alto) área de historial.
enum Item<'a> {
    Text(Line<'static>),
    Chart(Option<&'a History>),
}

/// Área braille de `history` (0..100 %) de `h` filas desde la fila `y` de
/// `inner`, alineada con el medidor (deja la columna del label `CPU `).
fn render_history(f: &mut Frame, inner: Rect, y: u16, h: u16, history: &History, ctx: &Ctx) {
    const INDENT: u16 = 4;
    let h = h.min(inner.height.saturating_sub(y));
    let w = inner.width.saturating_sub(INDENT);
    if h == 0 || w == 0 {
        return;
    }
    let area = Rect {
        x: inner.x + INDENT,
        y: inner.y + y,
        width: w,
        height: h,
    };
    let points = braille::resample_max(history.iter(), w as usize * 2);
    let lines: Vec<Line> = braille::area_rows(&points, 100.0, w as usize, h as usize, ctx.ascii)
        .into_iter()
        .map(Line::from)
        .collect();
    f.render_widget(
        Paragraph::new(lines).style(Style::default().fg(ctx.theme.signal)),
        area,
    );
}

/// Lámpara de Docker/Compose con la cantidad activa y hasta 3 proyectos o nombres.
fn docker_line(system: &SystemMetrics, ctx: &Ctx) -> Line<'static> {
    let i18n = ctx.i18n;
    let t = ctx.theme;
    if !system.docker_active {
        let mut spans = StatusLamp::new(LampState::Idle).spans(ctx);
        spans.push(Span::styled(" DOCKER ", t.label_style()));
        spans.push(Span::styled(
            i18n.label_docker_inactive(),
            Style::default().fg(t.ink_muted),
        ));
        return Line::from(spans);
    }
    let projects: std::collections::BTreeSet<&str> = system
        .docker_containers
        .iter()
        .map(|c| c.compose_project.as_str())
        .filter(|p| !p.is_empty())
        .collect();
    let (kind, names): (&str, Vec<&str>) = if !projects.is_empty() {
        ("COMPOSE", projects.into_iter().take(3).collect())
    } else {
        (
            "DOCKER",
            system
                .docker_containers
                .iter()
                .take(3)
                .map(|c| c.name.as_str())
                .collect(),
        )
    };
    let mut spans = StatusLamp::new(LampState::Active).spans(ctx);
    spans.push(Span::styled(format!(" {kind} "), t.label_style()));
    spans.extend(
        Readout::new("", system.docker_running_count.to_string())
            .unit(i18n.label_active())
            .spans(ctx),
    );
    if !names.is_empty() {
        spans.push(Span::styled(
            format!(" [{}]", names.join(", ")),
            Style::default().fg(t.ink),
        ));
    }
    Line::from(spans)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::models::ProcessInfo;
    use ratatui::backend::TestBackend;
    use ratatui::buffer::Buffer;
    use ratatui::Terminal;

    /// Tema, iconos e idioma para armar un `Ctx` de prueba.
    pub(crate) struct Fx {
        pub theme: Theme,
        pub icons: Icons,
        pub i18n: I18n,
    }

    impl Fx {
        pub fn new() -> Self {
            Self {
                theme: Theme::get("sec9", false),
                icons: Icons::from_style("unicode"),
                i18n: I18n::new("es"),
            }
        }
        pub fn ctx(&self, ascii: bool) -> Ctx<'_> {
            Ctx {
                theme: &self.theme,
                icons: &self.icons,
                i18n: &self.i18n,
                border: BorderType::Plain,
                jp: true,
                frame: 0,
                ascii,
                paint_bg: true,
                color_mode: ColorMode::TrueColor,
                vga: false,
            }
        }
    }

    /// Dibuja `draw` en un terminal de `w`x`h` y devuelve el buffer.
    pub(crate) fn render_buf(w: u16, h: u16, draw: impl FnOnce(&mut Frame)) -> Buffer {
        let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
        term.draw(draw).unwrap();
        term.backend().buffer().clone()
    }

    /// Texto de la fila `y`, saltando las celdas de continuación de anchos dobles.
    pub(crate) fn row_text(buf: &Buffer, y: u16) -> String {
        let mut out = String::new();
        let mut skip = 0;
        for x in 0..buf.area.width {
            if skip > 0 {
                skip -= 1;
                continue;
            }
            let sym = buf[(x, y)].symbol();
            skip = cell_width(sym).saturating_sub(1);
            out.push_str(sym);
        }
        out
    }

    pub(crate) fn screen(buf: &Buffer) -> String {
        (0..buf.area.height)
            .map(|y| row_text(buf, y))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Tamaños degenerados que no deben entrar en pánico.
    pub(crate) const TINY: [(u16, u16); 6] = [(0, 0), (1, 1), (20, 1), (20, 3), (20, 5), (3, 20)];

    const CJK: &str = "数据库服务进程名称很长";
    const EMOJI: &str = "🦀🔥servicio-rust-con-emoji";

    fn sample() -> SystemMetrics {
        SystemMetrics {
            cpu_global_usage: 93.0,
            ram_used_percent: 80.0,
            ram_total_bytes: 4 << 30,
            ram_used_bytes: 3 << 30,
            cpu_temp_celsius: Some(88.0),
            docker_active: true,
            docker_running_count: 2,
            top_processes: [(11, CJK), (22, EMOJI), (33, "sshd")]
                .into_iter()
                .map(|(pid, name)| ProcessInfo {
                    pid,
                    name: name.into(),
                    cpu_usage: 1.5,
                    memory_bytes: 10 << 20,
                })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn frame_meters_words_and_well() {
        let fx = Fx::new();
        let ctx = fx.ctx(false);
        let sys = sample();
        let buf = render_buf(90, 20, |f| render_system_card_ctx(f, f.area(), &sys, &ctx));
        let s = screen(&buf);
        assert!(s.contains("SISTEMA") && s.contains("SYS.01") && s.contains("処理"));
        assert!(s.contains("▰") && s.contains("93.0%") && s.contains("LÍMITE"));
        assert!(s.contains("80.0%") && s.contains("ALTO"));
        assert!(s.contains("CRÍTICA"), "temperatura alta con palabra");
        assert!(s.contains("ACTIVO") && s.contains("DOCKER"));
        assert!(s.contains("sshd"));
        // Pozo pintado en panel2
        let y = (0..20)
            .find(|&y| row_text(&buf, y).contains("sshd"))
            .unwrap();
        assert_eq!(buf[(5, y)].bg, fx.theme.panel2);
    }

    #[test]
    fn cjk_and_emoji_process_names_stay_in_their_column() {
        let fx = Fx::new();
        let ctx = fx.ctx(false);
        let sys = sample();
        let buf = render_buf(90, 20, |f| render_system_card_ctx(f, f.area(), &sys, &ctx));
        // La columna CPU arranca en la misma celda para los tres procesos
        let mut cols = Vec::new();
        for y in 0..20 {
            let r = row_text(&buf, y);
            if r.contains("% CPU") {
                // Posición en celdas: el buffer guarda una celda por columna
                let x = (0..90).find(|&x| buf[(x, y)].symbol() == "%").unwrap();
                cols.push(x);
                // El nombre no invade la columna del PID ni la del CPU
                assert!(buf[(1 + 7 + PROC_NAME_CELLS as u16, y)].symbol() == " ");
            }
        }
        assert_eq!(cols.len(), 3);
        assert!(cols.iter().all(|&c| c == cols[0]), "{cols:?}");
        let s = screen(&buf);
        assert!(s.contains("数据库服务进程名"), "CJK cortado por celdas");
        assert!(s.contains("…"));
        assert_eq!(
            cell_width(&pad_cells(CJK, PROC_NAME_CELLS)),
            PROC_NAME_CELLS
        );
        assert_eq!(
            cell_width(&pad_cells(EMOJI, PROC_NAME_CELLS)),
            PROC_NAME_CELLS
        );
    }

    #[test]
    fn ascii_and_tiny_areas_do_not_panic() {
        let fx = Fx::new();
        let sys = sample();
        let ascii = fx.ctx(true);
        let buf = render_buf(60, 20, |f| {
            render_system_card_ctx(f, f.area(), &sys, &ascii)
        });
        let s = screen(&buf);
        assert!(s.contains('#') && !s.contains('▰'));
        let empty = SystemMetrics::default();
        for (w, h) in TINY {
            let ctx = fx.ctx(false);
            render_buf(w.max(1), h.max(1), |f| {
                render_system_card_ctx(f, Rect::new(0, 0, w, h), &sys, &ctx);
                render_system_card_ctx(f, Rect::new(0, 0, w, h), &empty, &ctx);
            });
        }
        // Firma vieja
        render_buf(40, 12, |f| {
            render_system_card(
                f,
                f.area(),
                &sys,
                &fx.theme,
                &fx.icons,
                &fx.i18n,
                BorderType::Plain,
            )
        });
    }

    fn histories() -> (History, History) {
        let (mut cpu, mut ram) = (History::new(900), History::new(900));
        for i in 0..300 {
            cpu.push((i % 100) as f32);
            ram.push(60.0);
        }
        (cpu, ram)
    }

    fn has_braille(s: &str) -> bool {
        s.chars().any(|c| ('\u{2801}'..='\u{28FF}').contains(&c))
    }

    #[test]
    fn braille_history_only_from_14_inner_rows() {
        let fx = Fx::new();
        let ctx = fx.ctx(false);
        let sys = sample();
        let (cpu, ram) = histories();
        let hist = SystemHistory {
            cpu: Some(&cpu),
            ram: Some(&ram),
        };
        let draw = |h: u16, hist: SystemHistory| {
            screen(&render_buf(90, h, |f| {
                render_system_card_hist(f, f.area(), &sys, hist, &ctx)
            }))
        };
        // 13 filas interiores: sin historial, igual que la tarjeta clásica
        let s = draw(16, hist);
        assert!(!has_braille(&s), "{s}");
        let plain = screen(&render_buf(90, 16, |f| {
            render_system_card_ctx(f, f.area(), &sys, &ctx)
        }));
        assert_eq!(s, plain);
        // 14 filas: CPU, 2 filas de área, ..., RAM, 2 filas de área
        let s = draw(17, hist);
        let lines: Vec<&str> = s.lines().collect();
        assert!(lines[2].contains("CPU") && lines[2].contains("93.0%"));
        assert!(has_braille(lines[3]) && has_braille(lines[4]), "{s}");
        assert!(lines[7].contains("RAM"), "{s}");
        assert!(has_braille(lines[8]) && has_braille(lines[9]), "{s}");
        // Las demás filas siguen y el pozo de procesos también
        assert!(lines[5].contains(fx.i18n.label_load()), "{s}");
        assert!(s.contains("DOCKER") && s.contains("sshd"), "{s}");
        // Sin historial: aunque sobre alto, no se dibuja nada nuevo
        let s = draw(17, SystemHistory::default());
        assert!(!has_braille(&s), "{s}");
        // Alto grande: 3 filas por área
        let buf = render_buf(90, 24, |f| {
            render_system_card_hist(f, f.area(), &sys, hist, &ctx)
        });
        let rows = (0..24).filter(|&y| has_braille(&row_text(&buf, y))).count();
        assert!((4..=6).contains(&rows), "{}", screen(&buf));
    }

    #[test]
    fn braille_history_color_indent_and_ascii() {
        let fx = Fx::new();
        let sys = sample();
        let (cpu, ram) = histories();
        let hist = SystemHistory {
            cpu: Some(&cpu),
            ram: Some(&ram),
        };
        let ctx = fx.ctx(false);
        let buf = render_buf(90, 17, |f| {
            render_system_card_hist(f, f.area(), &sys, hist, &ctx)
        });
        // RAM a 60 %: fila de abajo del área llena desde la columna del medidor
        let y = 9;
        let first = (0..90)
            .find(|&x| has_braille(buf[(x, y)].symbol()))
            .unwrap();
        assert_eq!(first, 1 + 4, "{}", row_text(&buf, y));
        assert_eq!(buf[(first, y)].fg, fx.theme.signal);
        // ASCII: sin braille, con la escala de 5 caracteres
        let ascii = fx.ctx(true);
        let buf = render_buf(90, 17, |f| {
            render_system_card_hist(f, f.area(), &sys, hist, &ascii)
        });
        let s = screen(&buf);
        assert!(!has_braille(&s));
        assert!(row_text(&buf, 9).chars().nth(5) == Some('#'), "{s}");
        // Tamaños chicos con historial: sin pánico
        for (w, h) in TINY {
            render_buf(w.max(1), h.max(1), |f| {
                render_system_card_hist(f, Rect::new(0, 0, w, h), &sys, hist, &ctx)
            });
        }
    }

    #[test]
    fn load_relative_to_cores() {
        let fx = Fx::new();
        let ctx = fx.ctx(false);
        let mut sys = sample();
        sys.load_avg_one = 1.68;
        sys.cpu_cores = (0..4)
            .map(|i| crate::models::CpuCoreInfo {
                name: format!("cpu{i}"),
                usage_percent: 10.0,
                frequency_mhz: 0,
            })
            .collect();
        let buf = render_buf(80, 12, |f| render_system_card_ctx(f, f.area(), &sys, &ctx));
        assert!(
            screen(&buf).contains("1.68 0.00 0.00 (42% de 4)"),
            "{}",
            screen(&buf)
        );
        // Sin núcleos conocidos no se inventa el porcentaje
        sys.cpu_cores.clear();
        let buf = render_buf(80, 12, |f| render_system_card_ctx(f, f.area(), &sys, &ctx));
        assert!(!screen(&buf).contains("% de"));
    }
}
