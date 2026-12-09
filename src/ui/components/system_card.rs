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
// Helpers shared by the dashboard cards
// ---------------------------------------------------------------------------

/// `Ctx` for the legacy signatures that take theme/icons/language/border
/// separately. No access to the config: no jp echoes, ASCII if the icons are
/// ASCII, and painted background if the theme has its own (the default of
/// `ui.paint_background`). Views with a `Ctx` should use the `_ctx` variants.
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

/// Ruler under the header only if there is spare height: ≥ 8 inner rows.
pub(crate) fn wants_ruler(area: Rect) -> bool {
    area.height >= 10
}

/// Cuts to `w` cells and pads with spaces up to `w` (CJK and emoji are 2 wide).
pub(crate) fn pad_cells(s: &str, w: usize) -> String {
    let mut out = truncate_cells(s, w);
    let used = cell_width(&out);
    out.extend(std::iter::repeat_n(' ', w.saturating_sub(used)));
    out
}

/// Tone by threshold (fraction 0..1): ≥ crit is alert, ≥ warn is caution.
pub(crate) fn level_tone(frac: f64, warn: f64, crit: f64) -> Tone {
    if frac >= crit {
        Tone::Alert
    } else if frac >= warn {
        Tone::Caution
    } else {
        Tone::Ink
    }
}

/// Level word in the tone's colour (never colour alone).
fn word_span(word: &str, tone: Tone, ctx: &Ctx) -> Span<'static> {
    // Level glyph: ✕ critical, ▲ high; ASCII X and ^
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

/// `CPU 42 %` with tone and a high/limit word for the 0.75/0.9 thresholds.
pub(crate) fn pct_spans(label: &str, pct: f32, ctx: &Ctx) -> Vec<Span<'static>> {
    let meter = SegmentMeter::new(pct as f64 / 100.0);
    let tone = level_tone(meter.value, meter.warn, meter.crit);
    let mut spans = Readout::new(label, format!("{pct:.0}"))
        .unit("%")
        .tone(tone)
        .spans(ctx);
    if let Some(w) = meter.level_word(ctx) {
        spans.push(word_span(w, tone, ctx));
    }
    spans
}

/// `TEMP 61.0 °C` in caution from `warn` and alert from `crit` (°C), with a word.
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
    let mut spans = Readout::new(label, format!("{celsius:.1}"))
        .unit("°C")
        .tone(tone)
        .spans(ctx);
    if let Some(w) = word {
        spans.push(word_span(w, tone, ctx));
    }
    spans
}

/// Well (process list, containers): `panel2` background if backgrounds are painted.
pub(crate) fn fill_well(f: &mut Frame, area: Rect, ctx: &Ctx) {
    if ctx.paint_bg && area.width > 0 && area.height > 0 {
        f.render_widget(
            Block::default().style(Style::default().bg(ctx.theme.panel2)),
            area,
        );
    }
}

/// Row `y` (relative) of `area`, or `None` if it does not fit.
pub(crate) fn row(area: Rect, y: u16) -> Option<Rect> {
    (y < area.height && area.width > 0).then_some(Rect {
        x: area.x,
        y: area.y + y,
        width: area.width,
        height: 1,
    })
}

/// Separator between groups on one line.
pub(crate) fn gap() -> Span<'static> {
    Span::raw("  ")
}

// ---------------------------------------------------------------------------
// SYS.01 card
// ---------------------------------------------------------------------------

/// Visual width of the process name column (in cells).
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

/// Optional card histories: with enough height (`HISTORY_MIN_ROWS` inner
/// rows) they are drawn as a braille area under the CPU and RAM meters.
/// Without history the card is the classic one.
#[derive(Clone, Copy, Default)]
pub struct SystemHistory<'a> {
    pub cpu: Option<&'a History>,
    pub ram: Option<&'a History>,
}

/// Inner rows from which the card draws the braille history.
pub(crate) const HISTORY_MIN_ROWS: u16 = 14;

/// Height (in rows) of each history area for an inner area of `rows`.
fn history_rows(rows: u16) -> u16 {
    match rows {
        r if r < HISTORY_MIN_ROWS => 0,
        r if r < 20 => 2,
        _ => 3,
    }
}

/// CPU, RAM, Docker and top processes in a `SYS.01` `HudFrame`.
pub fn render_system_card_ctx(f: &mut Frame, area: Rect, system: &SystemMetrics, ctx: &Ctx) {
    render_system_card_hist(f, area, system, SystemHistory::default(), ctx);
}

/// Like `render_system_card_ctx`, with a braille CPU/RAM history if the inner
/// area has at least `HISTORY_MIN_ROWS` rows.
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

    // 1. CPU: segmented meter
    let meter_w = inner.width.saturating_sub(4);
    let mut cpu = vec![Span::styled("CPU ", label)];
    cpu.extend(
        SegmentMeter::new(system.cpu_global_usage as f64 / 100.0)
            .readout(format!("{:.1}%", system.cpu_global_usage))
            .line(meter_w, ctx)
            .spans,
    );

    // 2. Load and temperature
    let mut load = Readout::new(
        i18n.label_load(),
        format!(
            "{:.2} {:.2} {:.2}",
            system.load_avg_one, system.load_avg_five, system.load_avg_fifteen
        ),
    )
    .spans(ctx);
    // 1-min load relative to the cores: `1.68` alone does not say if it is a lot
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

    // 3. Cores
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

    // 4. RAM: segmented meter
    let mut ram = vec![Span::styled("RAM ", label)];
    ram.extend(
        SegmentMeter::new(system.ram_used_percent as f64 / 100.0)
            .readout(format!("{:.1}%", system.ram_used_percent))
            .line(meter_w, ctx)
            .spans,
    );

    // 5. RAM details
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

    // History under each meter (only with spare height)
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

    // 7. Top processes in the well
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
                Span::styled(format!("{mem_mb:>6.1}"), value),
                Span::styled(" MB", muted),
            ]));
        }
        f.render_widget(Paragraph::new(lines), well);
    }
}

/// Summary row: text or (if there is height) a history area.
enum Item<'a> {
    Text(Line<'static>),
    Chart(Option<&'a History>),
}

/// Braille area of `history` (0..100 %) of `h` rows from row `y` of `inner`,
/// aligned with the meter (skips the `CPU ` label column).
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

/// Docker/Compose lamp with the active count and up to 3 projects or names.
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

    /// Theme, icons and language to build a test `Ctx`.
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

    /// Draws `draw` on a `w`x`h` terminal and returns the buffer.
    pub(crate) fn render_buf(w: u16, h: u16, draw: impl FnOnce(&mut Frame)) -> Buffer {
        let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
        term.draw(draw).unwrap();
        term.backend().buffer().clone()
    }

    /// Text of row `y`, skipping continuation cells of double-width chars.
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

    /// Degenerate sizes that must not panic.
    pub(crate) const TINY: [(u16, u16); 6] = [(0, 0), (1, 1), (20, 1), (20, 3), (20, 5), (3, 20)];

    const CJK: &str = "数据库服务进程名称很长";
    const EMOJI: &str = "🦀🔥rust-service-with-emoji";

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
        assert!(s.contains("CRÍTICA"), "high temperature with a word");
        assert!(s.contains("ACTIVO") && s.contains("DOCKER"));
        assert!(s.contains("sshd"));
        // Well painted in panel2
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
        // The CPU column starts at the same cell for all three processes
        let mut cols = Vec::new();
        for y in 0..20 {
            let r = row_text(&buf, y);
            if r.contains("% CPU") {
                // Position in cells: the buffer stores one cell per column
                let x = (0..90).find(|&x| buf[(x, y)].symbol() == "%").unwrap();
                cols.push(x);
                // The name does not spill into the PID or CPU column
                assert!(buf[(1 + 7 + PROC_NAME_CELLS as u16, y)].symbol() == " ");
            }
        }
        assert_eq!(cols.len(), 3);
        assert!(cols.iter().all(|&c| c == cols[0]), "{cols:?}");
        let s = screen(&buf);
        assert!(s.contains("数据库服务进程名"), "CJK cut by cells");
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
        // Legacy signature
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
        // 13 inner rows: no history, same as the classic card
        let s = draw(16, hist);
        assert!(!has_braille(&s), "{s}");
        let plain = screen(&render_buf(90, 16, |f| {
            render_system_card_ctx(f, f.area(), &sys, &ctx)
        }));
        assert_eq!(s, plain);
        // 14 rows: CPU, 2 area rows, ..., RAM, 2 area rows
        let s = draw(17, hist);
        let lines: Vec<&str> = s.lines().collect();
        assert!(lines[2].contains("CPU") && lines[2].contains("93.0%"));
        assert!(has_braille(lines[3]) && has_braille(lines[4]), "{s}");
        assert!(lines[7].contains("RAM"), "{s}");
        assert!(has_braille(lines[8]) && has_braille(lines[9]), "{s}");
        // The other rows and the process well are still there
        assert!(lines[5].contains(fx.i18n.label_load()), "{s}");
        assert!(s.contains("DOCKER") && s.contains("sshd"), "{s}");
        // No history: even with spare height nothing new is drawn
        let s = draw(17, SystemHistory::default());
        assert!(!has_braille(&s), "{s}");
        // Large height: 3 rows per area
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
        // RAM at 60 %: bottom row of the area filled from the meter column
        let y = 9;
        let first = (0..90)
            .find(|&x| has_braille(buf[(x, y)].symbol()))
            .unwrap();
        assert_eq!(first, 1 + 4, "{}", row_text(&buf, y));
        assert_eq!(buf[(first, y)].fg, fx.theme.signal);
        // ASCII: no braille, 5-character scale
        let ascii = fx.ctx(true);
        let buf = render_buf(90, 17, |f| {
            render_system_card_hist(f, f.area(), &sys, hist, &ascii)
        });
        let s = screen(&buf);
        assert!(!has_braille(&s));
        assert!(row_text(&buf, 9).chars().nth(5) == Some('#'), "{s}");
        // Small sizes with history: no panic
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
        // Without known cores no percentage is made up
        sys.cpu_cores.clear();
        let buf = render_buf(80, 12, |f| render_system_card_ctx(f, f.area(), &sys, &ctx));
        assert!(!screen(&buf).contains("% de"));
    }
}
