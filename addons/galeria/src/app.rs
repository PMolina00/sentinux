//! Estado de la aplicacion y manejo de teclas (sin dependencias de terminal real).

use crate::config::{Config, State};
use crate::fsx::{self, DirEntryInfo, MediaFile};
use crate::player::Mode;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::text::Line;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Instant, SystemTime};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Browser,
    Gallery,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    Name,
    Date,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    None,
    Quit,
    Play(Mode),
}

pub struct Preview {
    pub key: (PathBuf, u16, u16),
    pub lines: Vec<Line<'static>>,
}

pub struct App {
    pub cfg: Config,
    pub roots: Vec<PathBuf>,
    pub screen: Screen,
    pub cwd: PathBuf,
    pub hidden: bool,
    pub sort: Sort,
    pub dirs: Vec<DirEntryInfo>,
    pub files: Vec<MediaFile>,
    pub sel: usize,
    pub error: Option<String>,
    pub notice: Option<String>,
    pub last_mtime: Option<SystemTime>,
    pub last_poll: Instant,
    pub have_chafa: bool,
    pub have_ffprobe: bool,
    pub preview: Option<Preview>,
    pub durations: HashMap<PathBuf, Option<String>>,
    pub state_path: Option<PathBuf>,
    pub help: bool,
}

impl App {
    pub fn new(
        cfg: Config,
        state: State,
        state_path: Option<PathBuf>,
        warn: Option<String>,
    ) -> App {
        let roots = fsx::canonical_roots(&cfg.roots);
        let candidates = [state.last_dir.clone(), cfg.default_dir.clone()];
        let mut start = candidates
            .iter()
            .flatten()
            .find_map(|d| fsx::confine(&roots, std::path::Path::new(d)));
        let mut error = warn;
        if start.is_none() {
            start = roots.first().cloned();
        }
        if roots.is_empty() {
            error = Some(format!(
                "ninguna raiz existe ({}): crearla o ajustar 'roots'",
                cfg.roots.join(", ")
            ));
        }
        let mut app = App {
            cwd: start.unwrap_or_default(),
            roots,
            screen: Screen::Browser,
            hidden: false,
            sort: Sort::Name,
            dirs: vec![],
            files: vec![],
            sel: 0,
            error,
            notice: None,
            last_mtime: None,
            last_poll: Instant::now(),
            have_chafa: crate::player::which("chafa").is_some(),
            have_ffprobe: crate::player::which("ffprobe").is_some(),
            preview: None,
            durations: HashMap::new(),
            state_path,
            help: false,
            cfg,
        };
        app.refresh();
        app
    }

    pub fn is_root(&self) -> bool {
        self.roots.contains(&self.cwd)
    }

    /// Filas del navegador: `..` (si se puede subir) + subcarpetas + archivos multimedia.
    pub fn has_parent_row(&self) -> bool {
        !self.is_root()
    }

    pub fn row_count(&self) -> usize {
        match self.screen {
            Screen::Browser => {
                usize::from(self.has_parent_row()) + self.dirs.len() + self.files.len()
            }
            Screen::Gallery => self.files.len(),
        }
    }

    pub fn refresh(&mut self) {
        if self.cwd.as_os_str().is_empty() {
            return;
        }
        self.dirs = fsx::list_dirs(&self.cwd, &self.cfg.extensions, self.hidden, &self.roots);
        self.files = fsx::list_media(&self.cwd, &self.cfg.extensions, self.hidden, &self.roots);
        self.apply_sort();
        self.last_mtime = fsx::dir_mtime(&self.cwd);
        self.last_poll = Instant::now();
        let n = self.row_count();
        if self.sel >= n {
            self.sel = n.saturating_sub(1);
        }
    }

    fn apply_sort(&mut self) {
        match self.sort {
            Sort::Name => self.files.sort_by_key(|f| f.name.to_lowercase()),
            Sort::Date => self
                .files
                .sort_by(|a, b| b.mtime.cmp(&a.mtime).then(a.name.cmp(&b.name))),
        }
    }

    /// Sondeo barato: recarga si cambio el mtime de la carpeta. Devuelve true si recargo.
    pub fn poll_changes(&mut self) -> bool {
        if self.last_poll.elapsed().as_secs() < self.cfg.poll_secs {
            return false;
        }
        self.last_poll = Instant::now();
        let m = fsx::dir_mtime(&self.cwd);
        if m != self.last_mtime {
            let sel_name = self.selected_file().map(|f| f.name.clone());
            self.refresh();
            if let (Screen::Gallery, Some(n)) = (self.screen, sel_name) {
                if let Some(i) = self.files.iter().position(|f| f.name == n) {
                    self.sel = i;
                }
            }
            self.notice = Some("carpeta actualizada".into());
            return true;
        }
        false
    }

    pub fn selected_file(&self) -> Option<&MediaFile> {
        (self.screen == Screen::Gallery)
            .then(|| self.files.get(self.sel))
            .flatten()
    }

    fn selected_dir(&self) -> Option<&DirEntryInfo> {
        let off = usize::from(self.has_parent_row());
        if self.screen != Screen::Browser || self.sel < off {
            return None;
        }
        self.dirs.get(self.sel - off)
    }

    /// Indice (en `files`) del archivo seleccionado en el navegador, si la fila es un archivo.
    pub fn browser_file_index(&self) -> Option<usize> {
        let off = usize::from(self.has_parent_row()) + self.dirs.len();
        if self.screen != Screen::Browser || self.sel < off {
            return None;
        }
        let i = self.sel - off;
        (i < self.files.len()).then_some(i)
    }

    fn go(&mut self, target: &std::path::Path) {
        match fsx::confine(&self.roots, target) {
            Some(real) => {
                self.cwd = real;
                self.sel = 0;
                self.preview = None;
                self.refresh();
            }
            None => self.error = Some("ruta fuera de las raices permitidas".into()),
        }
    }

    fn go_up(&mut self) {
        if self.is_root() {
            self.notice = Some("ya estas en la raiz (Tab cambia de raiz)".into());
            return;
        }
        if let Some(p) = self.cwd.parent().map(|p| p.to_path_buf()) {
            let prev = self.cwd.clone();
            self.go(&p);
            // dejar la seleccion sobre la carpeta de la que venimos
            let off = usize::from(self.has_parent_row());
            if let Some(i) = self.dirs.iter().position(|d| d.path == prev) {
                self.sel = i + off;
            }
        }
    }

    fn cycle_root(&mut self) {
        if self.roots.len() < 2 {
            return;
        }
        let i = self
            .roots
            .iter()
            .position(|r| self.cwd.starts_with(r))
            .unwrap_or(0);
        let next = self.roots[(i + 1) % self.roots.len()].clone();
        self.go(&next);
    }

    fn open_gallery(&mut self) {
        self.screen = Screen::Gallery;
        self.sel = 0;
        self.preview = None;
        self.remember();
    }

    fn remember(&mut self) {
        if let Some(p) = &self.state_path {
            let st = State {
                last_dir: Some(self.cwd.to_string_lossy().into_owned()),
            };
            if let Err(e) = st.save_to(p) {
                self.error = Some(format!("no se pudo guardar la ultima carpeta: {e}"));
            }
        }
    }

    pub fn key(&mut self, k: KeyEvent) -> Action {
        self.error = None;
        self.notice = None;
        if k.modifiers.contains(KeyModifiers::CONTROL) && k.code == KeyCode::Char('c') {
            return Action::Quit;
        }
        if self.help {
            // cualquier tecla cierra la ayuda
            self.help = false;
            return Action::None;
        }
        if matches!(k.code, KeyCode::Char('?') | KeyCode::F(1)) {
            self.help = true;
            return Action::None;
        }
        let n = self.row_count();
        match k.code {
            KeyCode::Char('q') => return Action::Quit,
            KeyCode::Up | KeyCode::Char('k') => self.sel = self.sel.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') if n > 0 => self.sel = (self.sel + 1).min(n - 1),
            KeyCode::PageUp => self.sel = self.sel.saturating_sub(10),
            KeyCode::PageDown if n > 0 => self.sel = (self.sel + 10).min(n - 1),
            KeyCode::Home => self.sel = 0,
            KeyCode::End => self.sel = n.saturating_sub(1),
            KeyCode::Char('.') => {
                self.hidden = !self.hidden;
                self.refresh();
            }
            _ => return self.key_screen(k),
        }
        Action::None
    }

    fn key_screen(&mut self, k: KeyEvent) -> Action {
        match self.screen {
            Screen::Browser => match k.code {
                KeyCode::Esc => return Action::Quit,
                KeyCode::Enter | KeyCode::Right | KeyCode::Char('l') => {
                    if self.has_parent_row() && self.sel == 0 {
                        self.go_up();
                    } else if let Some(d) = self.selected_dir().map(|d| d.path.clone()) {
                        self.go(&d);
                    } else if let Some(i) = self.browser_file_index() {
                        // archivo: pasar a la galeria con ese archivo seleccionado y reproducirlo
                        self.open_gallery();
                        self.sel = i;
                        return Action::Play(Mode::Single);
                    }
                }
                KeyCode::Backspace | KeyCode::Left | KeyCode::Char('h') => self.go_up(),
                KeyCode::Tab => self.cycle_root(),
                KeyCode::Char('o') | KeyCode::Char(' ') => self.open_gallery(),
                _ => {}
            },
            Screen::Gallery => match k.code {
                KeyCode::Esc | KeyCode::Backspace | KeyCode::Char('b') => {
                    self.screen = Screen::Browser;
                    self.sel = 0;
                    self.refresh();
                }
                KeyCode::Enter => return Action::Play(Mode::Single),
                KeyCode::Char('p') => return Action::Play(Mode::Slideshow),
                KeyCode::Char('l') => return Action::Play(Mode::LoopAll),
                KeyCode::Char('r') => return Action::Play(Mode::Shuffle),
                KeyCode::Char('s') => {
                    self.sort = if self.sort == Sort::Name {
                        Sort::Date
                    } else {
                        Sort::Name
                    };
                    let name = self.selected_file().map(|f| f.name.clone());
                    self.apply_sort();
                    if let Some(i) = name.and_then(|n| self.files.iter().position(|f| f.name == n))
                    {
                        self.sel = i;
                    }
                }
                _ => {}
            },
        }
        Action::None
    }

    /// Datos de prueba sin tocar el disco.
    #[cfg(test)]
    pub fn for_test(screen: Screen) -> App {
        use crate::fsx::Kind;
        let mut cfg = Config::default();
        cfg.normalize();
        let files = (0..40)
            .map(|i| MediaFile {
                path: PathBuf::from(format!("/srv/pantalla/f{i}.jpg")),
                name: format!("foto_{i:02}.jpg"),
                size: 1_500_000 + i as u64,
                mtime: SystemTime::UNIX_EPOCH
                    + std::time::Duration::from_secs(1_700_000_000 + i as u64 * 86_400),
                kind: if i % 3 == 0 { Kind::Video } else { Kind::Image },
            })
            .collect();
        let dirs = (0..5)
            .map(|i| DirEntryInfo {
                path: PathBuf::from(format!("/srv/pantalla/d{i}")),
                name: format!("carpeta_{i}"),
                images: i * 3,
                videos: i,
            })
            .collect();
        App {
            roots: vec![PathBuf::from("/srv/pantalla")],
            screen,
            cwd: PathBuf::from("/srv/pantalla"),
            hidden: false,
            sort: Sort::Name,
            dirs,
            files,
            sel: 0,
            error: None,
            notice: None,
            last_mtime: None,
            last_poll: Instant::now(),
            have_chafa: false,
            have_ffprobe: false,
            preview: None,
            durations: HashMap::new(),
            state_path: None,
            help: false,
            cfg,
        }
    }
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)]
mod tests {
    use super::*;

    fn press(app: &mut App, c: KeyCode) -> Action {
        app.key(KeyEvent::new(c, KeyModifiers::NONE))
    }

    #[test]
    fn navegacion_confinada_y_persistencia() {
        let base = fsx::tests::tmpdir("app");
        std::fs::create_dir_all(base.join("root").join("a").join("b")).unwrap();
        std::fs::write(base.join("root").join("a").join("x.png"), b"1").unwrap();
        let mut cfg = Config::default();
        cfg.roots = vec![base.join("root").to_string_lossy().into_owned()];
        cfg.default_dir = None;
        let st = base.join("estado").join("galeria.yaml");
        let mut app = App::new(cfg.clone(), State::default(), Some(st.clone()), None);
        let root = app.cwd.clone();
        assert!(app.is_root());
        // en la raiz no se puede subir
        press(&mut app, KeyCode::Backspace);
        assert_eq!(app.cwd, root);
        // entrar a "a" (fila 0 en la raiz) y subir
        press(&mut app, KeyCode::Enter);
        assert!(app.cwd.ends_with("a"));
        assert!(app.has_parent_row());
        press(&mut app, KeyCode::Backspace);
        assert_eq!(app.cwd, root);
        // abrir galeria guarda la ultima carpeta
        press(&mut app, KeyCode::Enter);
        press(&mut app, KeyCode::Char('o'));
        assert_eq!(app.screen, Screen::Gallery);
        assert_eq!(app.files.len(), 1);
        let saved = State::load_from(&st);
        assert!(saved.last_dir.unwrap().ends_with("a"));
        // nueva instancia arranca en la ultima carpeta
        let app2 = App::new(cfg, State::load_from(&st), None, None);
        assert!(app2.cwd.ends_with("a"));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn navegador_muestra_y_reproduce_archivos() {
        let base = fsx::tests::tmpdir("app3");
        let root = base.join("root");
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::write(root.join("peli.mkv"), b"1").unwrap();
        std::fs::write(root.join("foto.JPG"), b"1").unwrap();
        std::fs::write(root.join("notas.txt"), b"1").unwrap();
        let mut cfg = Config::default();
        cfg.roots = vec![root.to_string_lossy().into_owned()];
        cfg.default_dir = None;
        let mut app = App::new(cfg, State::default(), None, None);
        // en la raiz: 1 carpeta + 2 medios (el .txt no cuenta)
        assert_eq!(app.row_count(), 3);
        assert_eq!(app.browser_file_index(), None);
        press(&mut app, KeyCode::Down);
        assert_eq!(app.browser_file_index(), Some(0));
        let name = app.files[0].name.clone();
        assert_eq!(press(&mut app, KeyCode::Enter), Action::Play(Mode::Single));
        assert_eq!(app.screen, Screen::Gallery);
        assert_eq!(app.selected_file().unwrap().name, name);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn last_dir_fuera_de_raiz_se_ignora() {
        let base = fsx::tests::tmpdir("app2");
        std::fs::create_dir_all(base.join("root")).unwrap();
        std::fs::create_dir_all(base.join("otro")).unwrap();
        let mut cfg = Config::default();
        cfg.roots = vec![base.join("root").to_string_lossy().into_owned()];
        let st = State {
            last_dir: Some(base.join("otro").to_string_lossy().into_owned()),
        };
        let app = App::new(cfg, st, None, None);
        assert!(app.cwd.ends_with("root"));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn ayuda_se_abre_y_cierra_con_cualquier_tecla() {
        let mut app = App::for_test(Screen::Gallery);
        press(&mut app, KeyCode::Char('?'));
        assert!(app.help);
        // la tecla que cierra no actua (q no sale)
        assert_eq!(press(&mut app, KeyCode::Char('q')), Action::None);
        assert!(!app.help);
        press(&mut app, KeyCode::F(1));
        assert!(app.help);
        press(&mut app, KeyCode::Esc);
        assert!(!app.help);
        assert_eq!(app.screen, Screen::Gallery);
    }

    #[test]
    fn teclas_galeria() {
        let mut app = App::for_test(Screen::Gallery);
        assert_eq!(
            press(&mut app, KeyCode::Char('p')),
            Action::Play(Mode::Slideshow)
        );
        assert_eq!(press(&mut app, KeyCode::Enter), Action::Play(Mode::Single));
        press(&mut app, KeyCode::Down);
        assert_eq!(app.sel, 1);
        press(&mut app, KeyCode::Char('s'));
        assert_eq!(app.sort, Sort::Date);
        assert_eq!(press(&mut app, KeyCode::Char('q')), Action::Quit);
        press(&mut app, KeyCode::Esc);
        assert_eq!(app.screen, Screen::Browser);
        assert_eq!(press(&mut app, KeyCode::Esc), Action::Quit);
    }
}
