//! sentinux-galeria: addon de vista de Sentinux (kind: view).
//! Explorador de medios en consola + reproduccion con mpv (--vo=drm).

mod app;
mod config;
mod fsx;
mod player;
mod preview;
mod ui;

use app::{Action, App, Preview};
use crossterm::event::{self, Event, KeyEventKind};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;
use std::io::{self, Write};
use std::time::Duration;

type Term = Terminal<CrosstermBackend<io::Stdout>>;

fn enter_screen() -> io::Result<Term> {
    enable_raw_mode()?;
    execute!(io::stdout(), EnterAlternateScreen)?;
    Terminal::new(CrosstermBackend::new(io::stdout()))
}

fn leave_screen() {
    let _ = disable_raw_mode();
    let _ = execute!(io::stdout(), LeaveAlternateScreen, crossterm::cursor::Show);
}

fn main() {
    // Un panic nunca debe dejar la terminal rota (el nucleo recupera la suya al salir).
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        leave_screen();
        prev(info);
    }));

    let (cfg, warn) = config::Config::load();
    let state_path = config::state_path();
    let state = state_path
        .as_deref()
        .map(config::State::load_from)
        .unwrap_or_default();
    let mut app = App::new(cfg, state, state_path, warn);

    let result = enter_screen().and_then(|mut t| {
        let r = run(&mut t, &mut app);
        leave_screen();
        r
    });
    if let Err(e) = result {
        leave_screen();
        eprintln!("sentinux-galeria: {e}");
        std::process::exit(1);
    }
}

fn run(term: &mut Term, app: &mut App) -> io::Result<()> {
    loop {
        term.draw(|f| ui::draw(f, app))?;
        if event::poll(Duration::from_millis(200))? {
            match event::read()? {
                Event::Key(k) if k.kind != KeyEventKind::Release => match app.key(k) {
                    Action::Quit => return Ok(()),
                    Action::Play(mode) => play(term, app, mode)?,
                    Action::None => {}
                },
                Event::Resize(..) => {
                    app.preview = None;
                    term.clear()?;
                }
                _ => {}
            }
        } else {
            app.poll_changes();
            idle_tasks(term, app);
        }
    }
}

/// Trabajo diferido cuando el usuario no pulsa teclas: vista previa y duracion.
fn idle_tasks(term: &Term, app: &mut App) {
    let Some(m) = app.selected_file().cloned() else {
        return;
    };
    if m.kind == fsx::Kind::Video && app.have_ffprobe && !app.durations.contains_key(&m.path) {
        let d = preview::ffprobe_duration(&m.path);
        app.durations.insert(m.path.clone(), d);
        return;
    }
    if m.kind != fsx::Kind::Image || !app.have_chafa || !app.cfg.preview {
        return;
    }
    let Ok(size) = term.size() else { return };
    let Some(a) = ui::preview_area(ratatui::layout::Rect::new(0, 0, size.width, size.height))
    else {
        return;
    };
    let key = (m.path.clone(), a.width, a.height);
    if app.preview.as_ref().is_some_and(|p| p.key == key) {
        return;
    }
    let lines = match preview::chafa(&m.path, a.width, a.height) {
        Ok(s) => preview::ansi_to_lines(&s),
        Err(e) => {
            app.error = Some(e);
            Vec::new()
        }
    };
    app.preview = Some(Preview { key, lines });
}

/// Aviso de rendimiento para lo que se va a reproducir (solo con ffprobe y
/// `sw_decode_max_height` en la config). Se miran como mucho 8 videos; devuelve el primero que avisa.
fn playback_warning(app: &App, files: &[std::path::PathBuf]) -> Option<String> {
    if !app.have_ffprobe || app.cfg.sw_decode_max_height.is_none() {
        return None;
    }
    let videos: Vec<_> = files
        .iter()
        .filter(|p| {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            fsx::classify(name, &app.cfg.extensions) == Some(fsx::Kind::Video)
        })
        .take(8)
        .collect();
    videos
        .iter()
        .find_map(|p| preview::playback_warning(&app.cfg, &preview::ffprobe_video(p)?))
}

fn play(term: &mut Term, app: &mut App, mode: player::Mode) -> io::Result<()> {
    if let Err(e) = player::check_deps(&app.cfg) {
        app.error = Some(e);
        return Ok(());
    }
    let files = match player::select_files(
        mode,
        &app.files,
        app.selected_file().map(|_| app.sel),
        &app.roots,
    ) {
        Ok(f) => f,
        Err(e) => {
            app.error = Some(e);
            return Ok(());
        }
    };
    let log = player::log_path();
    let cmd = player::build_cmd_logged(&app.cfg, mode, &files, log.as_deref());
    let warning = playback_warning(app, &files);
    // Salir de raw/alternate screen antes de ceder la pantalla a mpv.
    leave_screen();
    println!(
        "Reproduciendo {} archivo(s) con mpv.  q = salir, espacio = pausa, </> = +-5 s",
        files.len()
    );
    if let Some(w) = &warning {
        // Se avisa y se reproduce igual (una pausa breve para poder leerlo)
        println!("Aviso: {w}");
        let _ = io::stdout().flush();
        std::thread::sleep(Duration::from_millis(1500));
    }
    let _ = io::stdout().flush();
    let res = player::run(&app.cfg, &cmd, log.as_deref());
    *term = enter_screen()?;
    term.clear()?;
    match res {
        Err(e) => app.error = Some(e),
        // Sin error de mpv, el aviso queda en la barra de estado
        Ok(()) => app.notice = warning,
    }
    app.refresh();
    Ok(())
}
