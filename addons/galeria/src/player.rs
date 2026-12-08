//! Construccion y ejecucion de la orden de reproduccion (mpv). Nunca pasa por shell.

use crate::config::{Config, Strategy};
use crate::fsx::{confine, Kind, MediaFile};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Solo el archivo seleccionado.
    Single,
    /// Todas las imagenes de la carpeta, una vez, N segundos cada una.
    Slideshow,
    /// Todo (imagenes y videos) en bucle.
    LoopAll,
    /// Todo en orden aleatorio, en bucle.
    Shuffle,
}

/// Orden lista para ejecutar: programa + argumentos (sin shell).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cmd {
    pub program: String,
    pub args: Vec<String>,
}

/// Argumentos de mpv (sin el nombre del binario).
pub fn mpv_args(cfg: &Config, mode: Mode, files: &[PathBuf]) -> Vec<String> {
    let vo = if !cfg.vo.is_empty()
        && cfg
            .vo
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
    {
        cfg.vo.as_str()
    } else {
        "drm"
    };
    let mut a: Vec<String> = vec![format!("--vo={vo}"), "--fs".into()];
    if let Some(c) = cfg.drm_connector.as_ref().filter(|c| !c.is_empty()) {
        a.push(format!("--drm-connector={c}"));
    }
    match mode {
        Mode::Single => a.push("--image-display-duration=inf".into()),
        Mode::Slideshow => a.push(format!("--image-display-duration={}", cfg.image_duration)),
        Mode::LoopAll => {
            a.push(format!("--image-display-duration={}", cfg.image_duration));
            a.push("--loop-playlist=inf".into());
        }
        Mode::Shuffle => {
            a.push(format!("--image-display-duration={}", cfg.image_duration));
            a.push("--loop-playlist=inf".into());
            a.push("--shuffle".into());
        }
    }
    a.extend(cfg.mpv_extra.iter().cloned());
    a.push("--".into());
    a.extend(files.iter().map(|p| p.to_string_lossy().into_owned()));
    a
}

/// Registro de mpv: `$SENTINUX_STATE_DIR/mpv.log` (carpeta privada del addon). Sin esa carpeta no
/// se registra: un nombre fijo en un directorio compartido como /tmp lo puede preparar otro usuario.
pub fn log_path() -> Option<PathBuf> {
    log_path_with(&|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
}

fn log_path_with(get: &dyn Fn(&str) -> Option<String>) -> Option<PathBuf> {
    get("SENTINUX_STATE_DIR").map(|d| Path::new(&d).join("mpv.log"))
}

/// Crea (o trunca) el registro; se niega si la ruta es un enlace simbolico.
fn create_log(p: &Path) -> Option<std::fs::File> {
    if std::fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink()) {
        return None;
    }
    std::fs::File::create(p).ok()
}

/// Inserta `--log-file=<ruta>` antes del `--` que separa las opciones de los archivos
/// (mpv escribe su propio registro, tambien cuando corre en otra VT con openvt).
fn with_log_file(mut args: Vec<String>, log: &Path) -> Vec<String> {
    let at = args.iter().position(|a| a == "--").unwrap_or(args.len());
    args.insert(at, format!("--log-file={}", log.display()));
    args
}

/// Orden completa segun estrategia (sin registro).
#[cfg(test)]
pub fn build_cmd(cfg: &Config, mode: Mode, files: &[PathBuf]) -> Cmd {
    build_cmd_logged(cfg, mode, files, None)
}

/// Orden completa segun estrategia; con `log`, mpv escribe su registro ahi.
pub fn build_cmd_logged(cfg: &Config, mode: Mode, files: &[PathBuf], log: Option<&Path>) -> Cmd {
    let mut mpv = mpv_args(cfg, mode, files);
    if let Some(l) = log {
        mpv = with_log_file(mpv, l);
    }
    match cfg.strategy {
        Strategy::Directo => Cmd {
            program: cfg.mpv_bin.clone(),
            args: mpv,
        },
        Strategy::Vt => {
            let mut args: Vec<String> = vec![
                "-s".into(),
                "-w".into(),
                "-c".into(),
                cfg.vt.to_string(),
                "--".into(),
                cfg.mpv_bin.clone(),
            ];
            args.extend(mpv);
            Cmd {
                program: "openvt".into(),
                args,
            }
        }
    }
}

/// Selecciona los archivos para un modo. Re-valida cada ruta contra las raices.
pub fn select_files(
    mode: Mode,
    all: &[MediaFile],
    selected: Option<usize>,
    roots: &[PathBuf],
) -> Result<Vec<PathBuf>, String> {
    let picked: Vec<&MediaFile> = match mode {
        Mode::Single => selected.and_then(|i| all.get(i)).into_iter().collect(),
        Mode::Slideshow => all.iter().filter(|f| f.kind == Kind::Image).collect(),
        Mode::LoopAll | Mode::Shuffle => all.iter().collect(),
    };
    if picked.is_empty() {
        return Err(match mode {
            Mode::Slideshow => "no hay imagenes en esta carpeta".into(),
            Mode::Single => "no hay archivo seleccionado".into(),
            _ => "la carpeta no tiene medios".into(),
        });
    }
    let mut out = Vec::new();
    for f in picked {
        match confine(roots, &f.path) {
            Some(p) => out.push(p),
            None => return Err(format!("ruta fuera de las raices permitidas: {}", f.name)),
        }
    }
    Ok(out)
}

/// Busca un ejecutable en PATH (sin shell).
pub fn which(bin: &str) -> Option<PathBuf> {
    if bin.contains('/') || bin.contains('\\') {
        let p = Path::new(bin);
        return p.is_file().then(|| p.to_path_buf());
    }
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        for cand in [bin.to_string(), format!("{bin}.exe")] {
            let p = dir.join(cand);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

/// Comprueba dependencias antes de lanzar; devuelve mensaje claro si faltan.
pub fn check_deps(cfg: &Config) -> Result<(), String> {
    if which(&cfg.mpv_bin).is_none() {
        return Err(format!(
            "no se encontro '{}': instalar con  apt install mpv",
            cfg.mpv_bin
        ));
    }
    if cfg.strategy == Strategy::Vt && which("openvt").is_none() {
        return Err("falta 'openvt': apt install kbd (o usar strategy: directo)".into());
    }
    Ok(())
}

/// Ultimas `n` lineas utiles de un registro de mpv: las de error si las hay (`[e]`, `[f]`,
/// "error", "failed"...), si no, las ultimas no vacias. Sin marcas de tiempo ni de modulo,
/// recortadas, en orden cronologico.
pub fn log_tail(text: &str, n: usize) -> Vec<String> {
    fn strip(l: &str) -> String {
        let mut s = l.trim();
        while s.starts_with('[') {
            match s.find(']') {
                Some(i) => s = s[i + 1..].trim_start(),
                None => break,
            }
        }
        let s: String = s.chars().filter(|c| !c.is_control()).collect();
        let mut out: String = s.trim().chars().take(100).collect();
        if s.trim().chars().count() > 100 {
            out.push('~');
        }
        out
    }
    fn is_error(l: &str) -> bool {
        let low = l.to_lowercase();
        low.contains("][e]")
            || low.contains("][f]")
            || [
                "error", "failed", "cannot", "can't", "no such", "denied", "fatal",
            ]
            .iter()
            .any(|w| low.contains(w))
    }
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let errors: Vec<&str> = lines.iter().copied().filter(|l| is_error(l)).collect();
    let pick = if errors.is_empty() { &lines } else { &errors };
    let from = pick.len().saturating_sub(n);
    let mut out: Vec<String> = Vec::new();
    for l in &pick[from..] {
        let s = strip(l);
        if !s.is_empty() && out.last() != Some(&s) {
            out.push(s);
        }
    }
    out
}

/// Mensaje de la barra de estado cuando mpv sale con error: lo ultimo del registro primero
/// (la barra recorta por la derecha).
pub fn failure_message(program: &str, status: &str, log: &str) -> String {
    let tail = log_tail(log, 3);
    if tail.is_empty() {
        return format!("{program} termino con {status}");
    }
    let rev: Vec<&str> = tail.iter().rev().map(String::as_str).collect();
    format!("{program} termino con {status}: {}", rev.join(" | "))
}

/// Ejecuta la orden heredando stdin/stdout y espera. El llamador ya salio de raw/alternate
/// screen. Con `log`, el stderr del proceso (openvt, o mpv en estrategia directo) va a ese
/// archivo (se trunca en cada reproduccion) y, si sale con error, las ultimas lineas utiles
/// van en el mensaje de error.
pub fn run(cfg: &Config, cmd: &Cmd, log: Option<&Path>) -> Result<(), String> {
    let mut c = Command::new(&cmd.program);
    c.args(&cmd.args);
    if let Some(f) = log.and_then(create_log) {
        c.stderr(std::process::Stdio::from(f));
    }
    let status = c
        .status()
        .map_err(|e| format!("no se pudo ejecutar {}: {e}", cmd.program))?;
    // Con -s openvt vuelve solo a la VT anterior; chvt es un refuerzo best-effort.
    if cfg.strategy == Strategy::Vt && which("chvt").is_some() {
        let _ = Command::new("chvt").arg(cfg.return_vt.to_string()).status();
    }
    if status.success() {
        Ok(())
    } else {
        // Un archivo grande no debe agotar la memoria: solo se lee el final
        let text = log.map(read_tail).unwrap_or_default();
        Err(failure_message(&cmd.program, &status.to_string(), &text))
    }
}

/// Ultimos 16 KiB de un archivo, como texto.
fn read_tail(p: &Path) -> String {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(p) else {
        return String::new();
    };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let _ = f.seek(SeekFrom::Start(len.saturating_sub(16 * 1024)));
    let mut buf = Vec::new();
    let _ = f.take(16 * 1024).read_to_end(&mut buf);
    String::from_utf8_lossy(&buf).into_owned()
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)]
mod tests {
    use super::*;
    use std::time::SystemTime;

    fn files() -> Vec<PathBuf> {
        vec![
            PathBuf::from("/srv/pantalla/a b.jpg"),
            PathBuf::from("/srv/pantalla/v;rm -rf.mp4"),
        ]
    }

    #[test]
    fn estrategia_directo() {
        let mut c = Config::default();
        c.strategy = Strategy::Directo;
        let cmd = build_cmd(&c, Mode::Single, &files());
        assert_eq!(cmd.program, "mpv");
        assert_eq!(&cmd.args[..2], &["--vo=drm", "--fs"]);
        assert!(cmd
            .args
            .contains(&"--image-display-duration=inf".to_string()));
        let sep = cmd.args.iter().position(|a| a == "--").unwrap();
        // rutas como argumentos literales, tras "--"
        assert_eq!(cmd.args[sep + 2], "/srv/pantalla/v;rm -rf.mp4");
    }

    #[test]
    fn vo_configurable_y_validado() {
        let mut c = Config::default();
        c.vo = "sdl".into();
        assert_eq!(mpv_args(&c, Mode::Single, &files())[0], "--vo=sdl");
        c.vo = "x; rm".into();
        assert_eq!(mpv_args(&c, Mode::Single, &files())[0], "--vo=drm");
        c.vo = String::new();
        assert_eq!(mpv_args(&c, Mode::Single, &files())[0], "--vo=drm");
    }

    #[test]
    fn estrategia_vt() {
        let mut c = Config::default();
        c.vt = 3;
        c.drm_connector = Some("VGA-1".into());
        c.mpv_extra = vec!["--hwdec=no".into()];
        let cmd = build_cmd(&c, Mode::Shuffle, &files());
        assert_eq!(cmd.program, "openvt");
        assert_eq!(&cmd.args[..6], &["-s", "-w", "-c", "3", "--", "mpv"]);
        assert!(cmd.args.contains(&"--drm-connector=VGA-1".to_string()));
        assert!(cmd.args.contains(&"--hwdec=no".to_string()));
        assert!(cmd.args.contains(&"--shuffle".to_string()));
        assert!(cmd.args.contains(&"--loop-playlist=inf".to_string()));
    }

    #[test]
    fn log_de_mpv_en_el_estado_del_addon() {
        let get = |k: &str| {
            (k == "SENTINUX_STATE_DIR").then(|| "/run/sentinux/addons/galeria".to_string())
        };
        assert_eq!(
            log_path_with(&get).as_deref(),
            Some(Path::new("/run/sentinux/addons/galeria/mpv.log"))
        );
        // Sin carpeta de estado no se escribe en /tmp
        assert_eq!(log_path_with(&|_| None), None);
    }

    #[test]
    fn log_file_va_antes_del_separador() {
        let mut c = Config::default();
        c.strategy = Strategy::Vt;
        let cmd = build_cmd_logged(&c, Mode::Single, &files(), Some(Path::new("/x/mpv.log")));
        let sep = cmd.args.iter().position(|a| a == "--").unwrap();
        let sep2 = cmd.args.iter().rposition(|a| a == "--").unwrap();
        // el primer `--` es el de openvt; el de mpv va despues y la opcion justo antes
        assert!(sep < sep2);
        assert_eq!(cmd.args[sep2 - 1], "--log-file=/x/mpv.log");
        assert_eq!(cmd.args[sep2 + 1], "/srv/pantalla/a b.jpg");
        // sin log, igual que antes
        assert_eq!(
            build_cmd(&c, Mode::Single, &files()),
            build_cmd_logged(&c, Mode::Single, &files(), None)
        );
    }

    #[test]
    fn cola_del_log_prefiere_errores_y_limpia() {
        let log = "[  0.001][v][cplayer] mpv 0.37\n\
                   [  0.200][v][vo/drm] probing\n\
                   [  0.300][e][vo/drm] Failed to open DRM device /dev/dri/card0: Permission denied\n\
                   [  0.301][e][vo/drm] Failed to open DRM device /dev/dri/card0: Permission denied\n\
                   [  0.310][e][cplayer] Error opening/initializing the selected video_out (--vo) device.\n\
                   [  0.400][i][cplayer] Exiting... (Errors when loading file)\n";
        let t = log_tail(log, 3);
        // los duplicados seguidos se funden; la linea sin "error" no entra si hay errores
        assert_eq!(
            t,
            vec![
                "Failed to open DRM device /dev/dri/card0: Permission denied",
                "Error opening/initializing the selected video_out (--vo) device.",
                "Exiting... (Errors when loading file)"
            ]
        );
        let m = failure_message("mpv", "exit status: 1", log);
        assert!(
            m.starts_with("mpv termino con exit status: 1: Exiting"),
            "{m}"
        );
        assert!(m.contains(" | Error opening"));
    }

    #[test]
    fn cola_del_log_sin_errores_y_vacio() {
        assert_eq!(log_tail("a\n\n b \nc\nd\n", 2), vec!["c", "d"]);
        assert!(log_tail("", 3).is_empty());
        assert_eq!(
            failure_message("openvt", "exit status: 1", ""),
            "openvt termino con exit status: 1"
        );
        let largo = "x".repeat(300);
        assert_eq!(log_tail(&largo, 1)[0].chars().count(), 101);
    }

    #[cfg(unix)]
    #[test]
    fn run_deja_stderr_en_el_log_y_lo_resume() {
        let d = crate::fsx::tests::tmpdir("player-log");
        let log = d.join("mpv.log");
        let cfg = Config::default();
        let cmd = Cmd {
            program: "sh".into(),
            args: vec![
                "-c".into(),
                "echo 'Failed to open DRM' >&2; echo ruido de stderr >&2; exit 3".into(),
            ],
        };
        let e = run(&cfg, &cmd, Some(&log)).unwrap_err();
        assert!(e.starts_with("sh termino con"), "{e}");
        assert!(e.contains("Failed to open DRM"), "{e}");
        assert!(std::fs::read_to_string(&log)
            .unwrap()
            .contains("ruido de stderr"));
        // exito: sin error
        let ok = Cmd {
            program: "true".into(),
            args: vec![],
        };
        assert!(run(&cfg, &ok, Some(&log)).is_ok());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn modos() {
        let c = Config::default();
        let s = mpv_args(&c, Mode::Slideshow, &files());
        assert!(s.contains(&"--image-display-duration=5".to_string()));
        assert!(!s.iter().any(|a| a.starts_with("--loop-playlist")));
        let l = mpv_args(&c, Mode::LoopAll, &files());
        assert!(l.contains(&"--loop-playlist=inf".to_string()));
        assert!(!l.contains(&"--shuffle".to_string()));
    }

    fn mf(path: &str, kind: Kind) -> MediaFile {
        MediaFile {
            path: PathBuf::from(path),
            name: path.into(),
            size: 1,
            mtime: SystemTime::UNIX_EPOCH,
            kind,
        }
    }

    #[test]
    fn seleccion_rechaza_fuera_de_raices() {
        let all = vec![mf("/no/existe/a.jpg", Kind::Image)];
        let roots = vec![PathBuf::from("/srv")];
        assert!(select_files(Mode::Single, &all, Some(0), &roots).is_err());
        assert!(select_files(Mode::Single, &all, None, &roots).is_err());
        let vids = vec![mf("/x/v.mp4", Kind::Video)];
        assert!(select_files(Mode::Slideshow, &vids, None, &roots).is_err());
    }

    #[test]
    fn seleccion_valida_dentro_de_raiz() {
        let d = crate::fsx::tests::tmpdir("player");
        let f = d.join("a.jpg");
        std::fs::write(&f, b"x").unwrap();
        let all = vec![mf(f.to_str().unwrap(), Kind::Image)];
        let got = select_files(Mode::Slideshow, &all, None, std::slice::from_ref(&d)).unwrap();
        assert_eq!(got.len(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }
}
