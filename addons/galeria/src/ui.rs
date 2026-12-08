//! Render con Ratatui. Solo colores ANSI de 16 (funcionan en cualquier terminal/kmscon).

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

/// Fecha UTC `YYYY-MM-DD` (algoritmo civil de Howard Hinnant, sin dependencias).
pub fn fmt_date(t: SystemTime) -> String {
    let secs = t
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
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

/// Ancho en celdas de terminal.
fn wid(s: &str) -> usize {
    UnicodeWidthStr::width(s)
}

/// Recorta a `w` celdas (no caracteres) anadiendo `~` si se corta.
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

/// Glifo, etiqueta y color por tipo (el tipo no depende solo del color).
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

/// Zona interior donde se dibuja la vista previa (para pedir a chafa el tamano exacto).
/// Usa exactamente el mismo layout que `draw`.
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
        Screen::Browser => "GALERIA / explorar",
        Screen::Gallery => "GALERIA",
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
            "  (carpeta vac\u{ed}a) \u{2014} Bksp sube, Tab cambia de ra\u{ed}z",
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
    let title = format!("{} carpetas  -  aqui: {i} img, {v} vid", app.dirs.len());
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
        "nombre"
    } else {
        "fecha"
    };
    let title = format!("{} archivos  -  orden: {sort}", app.files.len());
    let list = if items.is_empty() {
        List::new(vec![ListItem::new(Span::styled(
            "  (sin medios en esta carpeta)",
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
    let blk = block("vista previa");
    let inner = blk.inner(r);
    f.render_widget(blk, r);
    let Some(m) = app.selected_file() else {
        return;
    };
    // vista previa de chafa si coincide con el archivo y tamano actuales
    if let Some(p) = &app.preview {
        if p.key == (m.path.clone(), inner.width, inner.height) {
            f.render_widget(Paragraph::new(p.lines.clone()), inner);
            return;
        }
    }
    let kind = if m.kind == Kind::Image {
        "imagen"
    } else {
        "video"
    };
    let mut lines = vec![
        Line::from(Span::styled(
            clip(&m.name, inner.width as usize),
            Style::default().add_modifier(Modifier::BOLD),
        )),
        Line::raw(""),
        Line::from(format!("Tipo      {kind}")),
        Line::from(format!("Tamano    {}", human_size(m.size))),
        Line::from(format!("Fecha     {}", fmt_date(m.mtime))),
    ];
    if let Some(Some(d)) = app.durations.get(&m.path) {
        lines.push(Line::from(format!("Duracion  {d}")));
    }
    lines.push(Line::raw(""));
    let hint = if m.kind == Kind::Video {
        "Los videos no tienen vista previa."
    } else if !app.have_chafa {
        "Instala chafa para ver vista previa (apt install chafa)."
    } else if !app.cfg.preview {
        "Vista previa desactivada (preview: false)."
    } else {
        "Generando vista previa..."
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
            clip(
                " mpv: q salir  espacio pausa  </> +-5s  f pantalla completa",
                w,
            ),
            Style::default().fg(DIM),
        ))
    } else {
        Paragraph::new("")
    };
    f.render_widget(p, r);
}

/// Teclas del pie con prioridad: 0 = nunca se descarta, mayor = se descarta antes.
fn footer_keys(screen: Screen) -> &'static [(&'static str, &'static str, u8)] {
    match screen {
        Screen::Browser => &[
            ("Enter", "entrar/reproducir", 1),
            ("o", "solo medios", 1),
            ("?", "ayuda", 0),
            ("q", "salir", 0),
            ("Bksp", "subir", 1),
            ("Tab", "ra\u{ed}z", 2),
            (".", "ocultos", 2),
        ],
        Screen::Gallery => &[
            ("Enter", "reproducir", 1),
            ("p", "presentaci\u{f3}n", 1),
            ("?", "ayuda", 0),
            ("Esc", "carpetas", 1),
            ("q", "salir", 0),
            ("l", "bucle", 2),
            ("r", "aleatorio", 2),
            ("s", "orden", 2),
            (".", "ocultos", 2),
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
    // descartar primero las menos importantes (y, a igual prioridad, las ultimas)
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
    // si ni las esenciales caben con descripcion, mostrar solo las teclas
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
        ("", "NAVEGADOR"),
        ("Enter/Der/l", "entrar a carpeta o reproducir archivo"),
        ("Bksp/Izq/h", "subir de carpeta"),
        ("o / Espacio", "abrir galeria (solo medios)"),
        ("Tab", "cambiar de raiz"),
        ("", "GALERIA"),
        ("Enter", "reproducir seleccionado"),
        ("p", "presentacion"),
        ("l / r", "bucle / aleatorio"),
        ("s", "orden nombre/fecha"),
        ("Esc/b/Bksp", "volver a carpetas"),
        ("", "AMBAS"),
        ("Arriba/Abajo j k", "mover; PgUp/PgDn/Home/End"),
        (".", "mostrar/ocultar ocultos"),
        ("? / F1 / q", "ayuda / salir"),
        ("", "MPV (reproduciendo)"),
        ("q", "salir y volver"),
        ("espacio", "pausa"),
        ("Izq/Der", "buscar -/+5 s"),
        ("m", "mute (silenciar)"),
        ("9 / 0", "bajar / subir volumen"),
        ("f", "pantalla completa"),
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
        Paragraph::new(lines).block(block("ayuda - cualquier tecla cierra")),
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
    fn galeria_80x24_y_170x48() {
        let app = App::for_test(Screen::Gallery);
        let s = render(&app, 80, 24);
        assert!(s.contains("GALERIA"));
        assert!(s.contains("foto_00.jpg"));
        assert!(s.contains("Enter"));
        assert!(s.contains("mpv: q salir"));
        let s = render(&app, 170, 48);
        assert!(s.contains("vista previa"));
        assert!(s.contains("Tipo"));
        assert!(s.contains("foto_00.jpg"));
    }

    #[test]
    fn navegador_80x24_y_170x48() {
        let mut app = App::for_test(Screen::Browser);
        app.cwd = "/srv/pantalla/sub".into();
        for (w, h) in [(80, 24), (170, 48)] {
            let s = render(&app, w, h);
            assert!(s.contains("explorar"));
            assert!(s.contains("carpeta_3"));
            assert!(s.contains("9 img  3 vid"));
            assert!(s.contains(".."));
            assert!(
                s.contains("foto_00.jpg"),
                "el navegador debe listar archivos"
            );
            assert!(s.contains("VID"));
        }
    }

    #[test]
    fn pie_conserva_ayuda_y_salir() {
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
        assert!(s.contains("solo medios"));
        assert!(!s.contains("abrir galeria"));
    }

    #[test]
    fn ayuda_overlay() {
        let mut app = App::for_test(Screen::Gallery);
        app.help = true;
        let s = render(&app, 80, 24);
        assert!(s.contains("mute"));
        assert!(s.contains("pantalla completa"));
        assert!(s.contains("NAVEGADOR") && s.contains("MPV"));
        app.screen = Screen::Browser;
        assert!(render(&app, 80, 24).contains("mute"));
    }

    #[test]
    fn glifos_por_tipo_y_ancho_de_celda() {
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
    fn carpeta_vacia_guiada() {
        let mut app = App::for_test(Screen::Browser);
        app.dirs.clear();
        app.files.clear();
        let s = render(&app, 80, 24);
        assert!(s.contains("carpeta vac\u{ed}a"));
        assert!(s.contains("Bksp sube, Tab cambia de ra\u{ed}z"));
    }

    #[test]
    fn barra_de_error_y_tamanos_minimos() {
        let mut app = App::for_test(Screen::Gallery);
        app.error = Some("no se encontro 'mpv': instalar con  apt install mpv".into());
        let s = render(&app, 80, 24);
        assert!(s.contains("apt install mpv"));
        // terminales diminutas no deben entrar en panico
        let _ = render(&app, 20, 5);
        let _ = render(&app, 1, 1);
    }

    #[test]
    fn fechas() {
        assert_eq!(fmt_date(UNIX_EPOCH), "1970-01-01");
        assert_eq!(
            fmt_date(UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000)),
            "2023-11-14"
        );
    }

    #[test]
    fn area_de_vista_previa() {
        assert!(preview_area(Rect::new(0, 0, 80, 24)).is_none());
        let a = preview_area(Rect::new(0, 0, 170, 48)).unwrap();
        assert!(a.width > 60 && a.height > 30);
    }
}
