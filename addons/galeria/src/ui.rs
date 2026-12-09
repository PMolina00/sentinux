//! Ratatui rendering. Only the 16 ANSI colors (they work on any terminal/kmscon).

use crate::app::{App, Screen, Sort};
use crate::fsx::{human_size, Kind};
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph};
use ratatui::Frame;
use std::time::{SystemTime, UNIX_EPOCH};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

const ACCENT: Color = Color::Cyan;
const DIM: Color = Color::DarkGray;
const ERR: Color = Color::Red;
const WIDE: u16 = 100;

fn sel_style() -> Style {
    Style::default().fg(Color::Black).bg(ACCENT)
}

/// UTC date `YYYY-MM-DD` (Howard Hinnant's civil-from-days algorithm, no dependencies).
pub fn fmt_date(t: SystemTime) -> String {
    let secs = t
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let z = secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

/// Width in terminal cells.
fn wid(s: &str) -> usize {
    UnicodeWidthStr::width(s)
}

/// Truncates to `w` cells (not chars), appending `~` when cut.
fn clip(s: &str, w: usize) -> String {
    if wid(s) <= w {
        return s.to_string();
    }
    let mut o = String::new();
    let mut used = 0;
    for c in s.chars() {
        let cw = UnicodeWidthChar::width(c).unwrap_or(0);
        if used + cw > w.saturating_sub(1) {
            break;
        }
        used += cw;
        o.push(c);
    }
    if w > 0 {
        o.push('~');
    }
    o
}

/// Glyph, label and color per kind (kind is not conveyed by color alone).
fn kind_tag(k: Kind) -> (&'static str, &'static str, Color) {
    if k == Kind::Image {
        ("\u{25A3}", "IMG", Color::Green)
    } else {
        ("\u{25B6}", "VID", Color::Yellow)
    }
}

fn body_rows(area: Rect) -> [Rect; 4] {
    let r = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Min(1),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .split(area);
    [r[0], r[1], r[2], r[3]]
}

fn split_gallery(r: Rect) -> (Rect, Option<Rect>) {
    if r.width >= WIDE {
        let c = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(55), Constraint::Percentage(45)])
            .split(r);
        (c[0], Some(c[1]))
    } else {
        (r, None)
    }
}

/// Inner area where the preview is drawn (to ask chafa for the exact size).
/// Uses exactly the same layout as `draw`.
pub fn preview_area(full: Rect) -> Option<Rect> {
    let body = body_rows(full)[1];
    let (_, right) = split_gallery(body);
    let inner = Block::default().borders(Borders::ALL).inner(right?);
    (inner.width > 0 && inner.height > 0).then_some(inner)
}

pub fn draw(f: &mut Frame, app: &App) {
    let area = f.area();
    let rows = body_rows(area);
    draw_header(f, rows[0], app);
    match app.screen {
        Screen::Browser => draw_browser(f, rows[1], app),
        Screen::Gallery => draw_gallery(f, rows[1], app),
    }
    draw_status(f, rows[2], app);
    draw_footer(f, rows[3], app);
    if app.help {
        draw_help(f, area);
    }
}

fn draw_header(f: &mut Frame, r: Rect, app: &App) {
    let title = match app.screen {
        Screen::Browser => "GALLERY / browse",
        Screen::Gallery => "GALLERY",
    };
    let used = title.chars().count() + 3;
    let path = clip(
        &app.cwd.to_string_lossy(),
        (r.width as usize).saturating_sub(used + 1),
    );
    let line = Line::from(vec![
        Span::styled(
            format!(" {title} "),
            Style::default()
                .fg(Color::Black)
                .bg(ACCENT)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(format!(" {path}"), Style::default().fg(ACCENT)),
    ]);
    f.render_widget(Paragraph::new(line), r);
}

fn block(title: &str) -> Block<'_> {
    Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(DIM))
        .title(Span::styled(
            format!(" {title} "),
            Style::default().fg(ACCENT),
        ))
}

fn draw_browser(f: &mut Frame, r: Rect, app: &App) {
    let mut items: Vec<ListItem> = Vec::new();
    if app.has_parent_row() {
        items.push(ListItem::new(Line::from(Span::styled(
            "  ..",
            Style::default().fg(DIM),
        ))));
    }
    let w = r.width.saturating_sub(2) as usize;
    for d in &app.dirs {
        let counts = format!("{} img  {} vid", d.images, d.videos);
        let name = clip(&d.name, w.saturating_sub(wid(&counts) + 5));
        let pad = w.saturating_sub(wid(&name) + wid(&counts) + 3);
        items.push(ListItem::new(Line::from(vec![
            Span::styled(" / ", Style::default().fg(ACCENT)),
            Span::raw(name),
            Span::raw(" ".repeat(pad)),
            Span::styled(counts, Style::default().fg(DIM)),
        ])));
    }
    for m in &app.files {
        let (glyph, tag, color) = kind_tag(m.kind);
        let size = human_size(m.size);
        let prefix = format!(" {glyph} {tag} ");
        let fixed = wid(&prefix) + wid(&size) + 1;
        let name = clip(&m.name, w.saturating_sub(fixed));
        let pad = w.saturating_sub(wid(&name) + fixed - 1);
        items.push(ListItem::new(Line::from(vec![
            Span::styled(prefix, Style::default().fg(color)),
            Span::raw(name),
            Span::raw(" ".repeat(pad)),
            Span::styled(size, Style::default().fg(DIM)),
        ])));
    }
    if app.dirs.is_empty() && app.files.is_empty() {
        items.push(ListItem::new(Span::styled(
            "  (empty folder) \u{2014} Bksp goes up, Tab switches root",
            Style::default().fg(DIM),
        )));
    }
    let (mut i, mut v) = (0, 0);
    for m in &app.files {
        if m.kind == Kind::Image {
            i += 1;
        } else {
            v += 1;
        }
    }
    let title = format!("{} folders  -  here: {i} img, {v} vid", app.dirs.len());
    let list = List::new(items)
        .block(block(&title))
        .highlight_style(sel_style());
    let mut st = ListState::default().with_selected(Some(app.sel));
    f.render_stateful_widget(list, r, &mut st);
}

fn draw_gallery(f: &mut Frame, r: Rect, app: &App) {
    let (lr, rr) = split_gallery(r);
    draw_file_list(f, lr, app);
    if let Some(rr) = rr {
        draw_detail(f, rr, app);
    }
}

fn draw_file_list(f: &mut Frame, r: Rect, app: &App) {
    let w = r.width.saturating_sub(2) as usize;
    let items: Vec<ListItem> = app
        .files
        .iter()
        .map(|m| {
            let (glyph, tag, color) = kind_tag(m.kind);
            let size = human_size(m.size);
            let date = fmt_date(m.mtime);
            let prefix = format!(" {glyph} {tag} ");
            let fixed = wid(&prefix) + 12 + 9;
            let name = clip(&m.name, w.saturating_sub(fixed));
            let pad = w.saturating_sub(wid(&name) + fixed);
            ListItem::new(Line::from(vec![
                Span::styled(prefix, Style::default().fg(color)),
                Span::raw(name),
                Span::raw(" ".repeat(pad)),
                Span::styled(format!(" {date} "), Style::default().fg(DIM)),
                Span::styled(format!("{size:>9}"), Style::default().fg(DIM)),
            ]))
        })
        .collect();
    let sort = if app.sort == Sort::Name {
        "name"
    } else {
        "date"
    };
    let title = format!("{} files  -  sort: {sort}", app.files.len());
    let list = if items.is_empty() {
        List::new(vec![ListItem::new(Span::styled(
            "  (no media in this folder)",
            Style::default().fg(DIM),
        ))])
    } else {
        List::new(items)
    }
    .block(block(&title))
    .highlight_style(sel_style());
    let mut st = ListState::default().with_selected(if app.files.is_empty() {
        None
    } else {
        Some(app.sel)
    });
    f.render_stateful_widget(list, r, &mut st);
}

fn draw_detail(f: &mut Frame, r: Rect, app: &App) {
    let blk = block("preview");
    let inner = blk.inner(r);
    f.render_widget(blk, r);
    let Some(m) = app.selected_file() else {
        return;
    };
    // chafa preview if it matches the current file and size
    if let Some(p) = &app.preview {
        if p.key == (m.path.clone(), inner.width, inner.height) {
            f.render_widget(Paragraph::new(p.lines.clone()), inner);
            return;
        }
    }
    let kind = if m.kind == Kind::Image {
        "image"
    } else {
        "video"
    };
    let mut lines = vec![
        Line::from(Span::styled(
            clip(&m.name, inner.width as usize),
            Style::default().add_modifier(Modifier::BOLD),
        )),
        Line::raw(""),
        Line::from(format!("Type      {kind}")),
        Line::from(format!("Size      {}", human_size(m.size))),
        Line::from(format!("Date      {}", fmt_date(m.mtime))),
    ];
    if let Some(Some(d)) = app.durations.get(&m.path) {
        lines.push(Line::from(format!("Duration  {d}")));
    }
    lines.push(Line::raw(""));
    let hint = if m.kind == Kind::Video {
        "Videos have no preview."
    } else if !app.have_chafa {
        "Install chafa for previews (apt install chafa)."
    } else if !app.cfg.preview {
        "Preview disabled (preview: false)."
    } else {
        "Generating preview..."
    };
    lines.push(Line::from(Span::styled(hint, Style::default().fg(DIM))));
    f.render_widget(Paragraph::new(lines), inner);
}

fn draw_status(f: &mut Frame, r: Rect, app: &App) {
    let w = r.width as usize;
    let p = if let Some(e) = &app.error {
        Paragraph::new(Span::styled(
            format!(" ! {}", clip(e, w.saturating_sub(3))),
            Style::default().fg(Color::White).bg(ERR),
        ))
    } else if let Some(n) = &app.notice {
        Paragraph::new(Span::styled(
            format!(" {}", clip(n, w.saturating_sub(2))),
            Style::default().fg(Color::Yellow),
        ))
    } else if app.screen == Screen::Gallery {
        Paragraph::new(Span::styled(
            clip(" mpv: q quit  space pause  </> +-5s  f fullscreen", w),
            Style::default().fg(DIM),
        ))
    } else {
        Paragraph::new("")
    };
    f.render_widget(p, r);
}

/// Footer keys with priority: 0 = never dropped, higher = dropped first.
fn footer_keys(screen: Screen) -> &'static [(&'static str, &'static str, u8)] {
    match screen {
        Screen::Browser => &[
            ("Enter", "enter/play", 1),
            ("o", "media only", 1),
            ("?", "help", 0),
            ("q", "quit", 0),
            ("Bksp", "up", 1),
            ("Tab", "root", 2),
            (".", "hidden", 2),
        ],
        Screen::Gallery => &[
            ("Enter", "play", 1),
            ("p", "slideshow", 1),
            ("?", "help", 0),
            ("Esc", "folders", 1),
            ("q", "quit", 0),
            ("l", "loop", 2),
            ("r", "shuffle", 2),
            ("s", "sort", 2),
            (".", "hidden", 2),
        ],
    }
}

fn footer_len(k: &str, d: &str, compact: bool) -> usize {
    if compact {
        wid(k) + 1
    } else {
        wid(k) + wid(d) + 3
    }
}

fn draw_footer(f: &mut Frame, r: Rect, app: &App) {
    let all = footer_keys(app.screen);
    let width = r.width as usize;
    let mut keep: Vec<bool> = vec![true; all.len()];
    let total = |keep: &[bool], compact: bool| -> usize {
        all.iter()
            .zip(keep)
            .filter(|(_, k)| **k)
            .map(|((k, d, _), _)| footer_len(k, d, compact))
            .sum()
    };
    // drop the least important first (and, at equal priority, the last ones)
    while total(&keep, false) > width {
        let victim = all
            .iter()
            .enumerate()
            .filter(|(i, (_, _, p))| keep[*i] && *p > 0)
            .max_by_key(|(i, (_, _, p))| (*p, *i))
            .map(|(i, _)| i);
        match victim {
            Some(i) => keep[i] = false,
            None => break,
        }
    }
    // if not even the essential ones fit with descriptions, show only the keys
    let compact = total(&keep, false) > width;
    let mut spans = Vec::new();
    for ((k, d, _), kept) in all.iter().zip(&keep) {
        if !kept {
            continue;
        }
        spans.push(Span::styled(
            format!(" {k}"),
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        ));
        if !compact {
            spans.push(Span::styled(format!(" {d} "), Style::default().fg(DIM)));
        }
    }
    f.render_widget(Paragraph::new(Line::from(spans)), r);
}

fn help_lines() -> Vec<(&'static str, &'static str)> {
    vec![
        ("", "BROWSER"),
        ("Enter/Right/l", "enter folder or play file"),
        ("Bksp/Left/h", "go up one folder"),
        ("o / Space", "open gallery (media only)"),
        ("Tab", "switch root"),
        ("", "GALLERY"),
        ("Enter", "play selected"),
        ("p", "slideshow"),
        ("l / r", "loop / shuffle"),
        ("s", "sort by name/date"),
        ("Esc/b/Bksp", "back to folders"),
        ("", "BOTH"),
        ("Up/Down j k", "move; PgUp/PgDn/Home/End"),
        (".", "show/hide hidden files"),
        ("? / F1 / q", "help / quit"),
        ("", "MPV (playing)"),
        ("q", "quit and return"),
        ("space", "pause"),
        ("Left/Right", "seek -/+5 s"),
        ("m", "mute"),
        ("9 / 0", "volume down / up"),
        ("f", "fullscreen"),
    ]
}

fn draw_help(f: &mut Frame, area: Rect) {
    let rows = help_lines();
    let h = (rows.len() as u16 + 2).min(area.height);
    let w = 64.min(area.width);
    let r = Rect::new(
        area.x + (area.width - w) / 2,
        area.y + (area.height - h) / 2,
        w,
        h,
    );
    let lines: Vec<Line> = rows
        .iter()
        .map(|(k, d)| {
            if k.is_empty() {
                Line::from(Span::styled(
                    format!(" {d}"),
                    Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
                ))
            } else {
                Line::from(vec![
                    Span::styled(
                        format!("  {k:<18}"),
                        Style::default()
                            .fg(Color::White)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::raw(*d),
                ])
            }
        })
        .collect();
    f.render_widget(Clear, r);
    f.render_widget(
        Paragraph::new(lines).block(block("help - any key closes")),
        r,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;

    fn render(app: &App, w: u16, h: u16) -> String {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| draw(f, app)).unwrap();
        let buf = t.backend().buffer().clone();
        let mut s = String::new();
        for y in 0..h {
            for x in 0..w {
                s.push_str(buf[(x, y)].symbol());
            }
            s.push('\n');
        }
        s
    }

    #[test]
    fn gallery_80x24_and_170x48() {
        let app = App::for_test(Screen::Gallery);
        let s = render(&app, 80, 24);
        assert!(s.contains("GALLERY"));
        assert!(s.contains("photo_00.jpg"));
        assert!(s.contains("Enter"));
        assert!(s.contains("mpv: q quit"));
        let s = render(&app, 170, 48);
        assert!(s.contains("preview"));
        assert!(s.contains("Type"));
        assert!(s.contains("photo_00.jpg"));
    }

    #[test]
    fn browser_80x24_and_170x48() {
        let mut app = App::for_test(Screen::Browser);
        app.cwd = "/srv/media/sub".into();
        for (w, h) in [(80, 24), (170, 48)] {
            let s = render(&app, w, h);
            assert!(s.contains("browse"));
            assert!(s.contains("folder_3"));
            assert!(s.contains("9 img  3 vid"));
            assert!(s.contains(".."));
            assert!(s.contains("photo_00.jpg"), "the browser must list files");
            assert!(s.contains("VID"));
        }
    }

    #[test]
    fn footer_keeps_help_and_quit() {
        for scr in [Screen::Browser, Screen::Gallery] {
            let app = App::for_test(scr);
            for w in [80u16, 60, 40, 24] {
                let s = render(&app, w, 24);
                let foot = s.lines().nth(23).unwrap_or("");
                assert!(foot.contains('?'), "w={w} {scr:?}: {foot:?}");
                assert!(foot.contains('q'), "w={w} {scr:?}: {foot:?}");
            }
        }
        let s = render(&App::for_test(Screen::Browser), 80, 24);
        assert!(s.contains("media only"));
        assert!(!s.contains("open gallery"));
    }

    #[test]
    fn help_overlay() {
        let mut app = App::for_test(Screen::Gallery);
        app.help = true;
        let s = render(&app, 80, 24);
        assert!(s.contains("mute"));
        assert!(s.contains("fullscreen"));
        assert!(s.contains("BROWSER") && s.contains("MPV"));
        app.screen = Screen::Browser;
        assert!(render(&app, 80, 24).contains("mute"));
    }

    #[test]
    fn glyphs_per_kind_and_cell_width() {
        let mut app = App::for_test(Screen::Browser);
        let s = render(&app, 80, 24);
        assert!(s.contains('\u{25A3}') && s.contains('\u{25B6}'));
        app.screen = Screen::Gallery;
        let s = render(&app, 80, 24);
        assert!(s.contains('\u{25A3}') && s.contains('\u{25B6}'));
        let cjk = "\u{65e5}\u{672c}\u{8a9e}\u{30c6}\u{30b9}\u{30c8}";
        assert_eq!(wid(&clip(cjk, 7)), 7);
        assert!(wid(&clip(cjk, 8)) <= 8);
        assert_eq!(clip("canci\u{f3}n.mp4", 20), "canci\u{f3}n.mp4");
    }

    #[test]
    fn empty_folder_shows_guidance() {
        let mut app = App::for_test(Screen::Browser);
        app.dirs.clear();
        app.files.clear();
        let s = render(&app, 80, 24);
        assert!(s.contains("empty folder"));
        assert!(s.contains("Bksp goes up, Tab switches root"));
    }

    #[test]
    fn error_bar_and_tiny_sizes() {
        let mut app = App::for_test(Screen::Gallery);
        app.error = Some("'mpv' not found: install it with  apt install mpv".into());
        let s = render(&app, 80, 24);
        assert!(s.contains("apt install mpv"));
        // tiny terminals must not panic
        let _ = render(&app, 20, 5);
        let _ = render(&app, 1, 1);
    }

    #[test]
    fn dates() {
        assert_eq!(fmt_date(UNIX_EPOCH), "1970-01-01");
        assert_eq!(
            fmt_date(UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000)),
            "2023-11-14"
        );
    }

    #[test]
    fn preview_area_size() {
        assert!(preview_area(Rect::new(0, 0, 80, 24)).is_none());
        let a = preview_area(Rect::new(0, 0, 170, 48)).unwrap();
        assert!(a.width > 60 && a.height > 30);
    }
}
