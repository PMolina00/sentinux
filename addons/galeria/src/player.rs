//! Builds and runs the playback command (mpv). Never goes through a shell.

use crate::config::{Config, Strategy};
use crate::fsx::{confine, Kind, MediaFile};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Only the selected file.
    Single,
    /// All images in the folder, once, N seconds each.
    Slideshow,
    /// Everything (images and videos) in a loop.
    LoopAll,
    /// Everything shuffled, in a loop.
    Shuffle,
}

/// Command ready to run: program + arguments (no shell).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cmd {
    pub program: String,
    pub args: Vec<String>,
}

/// mpv arguments (without the binary name).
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

/// mpv log: `$SENTINUX_STATE_DIR/mpv.log` (the addon's private folder). Without that folder nothing
/// is logged: another user could plant a fixed name in a shared directory such as /tmp.
pub fn log_path() -> Option<PathBuf> {
    log_path_with(&|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
}

fn log_path_with(get: &dyn Fn(&str) -> Option<String>) -> Option<PathBuf> {
    get("SENTINUX_STATE_DIR").map(|d| Path::new(&d).join("mpv.log"))
}

/// Creates (or truncates) the log; refuses if the path is a symlink.
fn create_log(p: &Path) -> Option<std::fs::File> {
    if std::fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink()) {
        return None;
    }
    std::fs::File::create(p).ok()
}

/// Inserts `--log-file=<path>` before the `--` separating options from files
/// (mpv writes its own log, also when it runs on another VT via openvt).
fn with_log_file(mut args: Vec<String>, log: &Path) -> Vec<String> {
    let at = args.iter().position(|a| a == "--").unwrap_or(args.len());
    args.insert(at, format!("--log-file={}", log.display()));
    args
}

/// Full command for the strategy (no log).
#[cfg(test)]
pub fn build_cmd(cfg: &Config, mode: Mode, files: &[PathBuf]) -> Cmd {
    build_cmd_logged(cfg, mode, files, None)
}

/// Full command for the strategy; with `log`, mpv writes its log there.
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

/// Picks the files for a mode. Re-validates every path against the roots.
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
            Mode::Slideshow => "no images in this folder".into(),
            Mode::Single => "no file selected".into(),
            _ => "the folder has no media".into(),
        });
    }
    let mut out = Vec::new();
    for f in picked {
        match confine(roots, &f.path) {
            Some(p) => out.push(p),
            None => return Err(format!("path outside the allowed roots: {}", f.name)),
        }
    }
    Ok(out)
}

/// Looks up an executable in PATH (no shell).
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

/// Checks dependencies before launching; returns a clear message if any are missing.
pub fn check_deps(cfg: &Config) -> Result<(), String> {
    if which(&cfg.mpv_bin).is_none() {
        return Err(format!(
            "'{}' not found: install it with  apt install mpv",
            cfg.mpv_bin
        ));
    }
    if cfg.strategy == Strategy::Vt && which("openvt").is_none() {
        return Err("'openvt' missing: apt install kbd (or use strategy: directo)".into());
    }
    Ok(())
}

/// Last `n` useful lines of an mpv log: error lines if any (`[e]`, `[f]`, "error",
/// "failed"...), otherwise the last non-empty ones. Without timestamp or module tags,
/// truncated, in chronological order.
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

/// Status bar message when mpv exits with an error: latest log lines first
/// (the bar truncates on the right).
pub fn failure_message(program: &str, status: &str, log: &str) -> String {
    let tail = log_tail(log, 3);
    if tail.is_empty() {
        return format!("{program} exited with {status}");
    }
    let rev: Vec<&str> = tail.iter().rev().map(String::as_str).collect();
    format!("{program} exited with {status}: {}", rev.join(" | "))
}

/// Runs the command inheriting stdin/stdout and waits. The caller has already left raw/alternate
/// screen. With `log`, the process stderr (openvt, or mpv with the directo strategy) goes to that
/// file (truncated on each playback) and, on failure, the last useful lines go into the error
/// message.
pub fn run(cfg: &Config, cmd: &Cmd, log: Option<&Path>) -> Result<(), String> {
    let mut c = Command::new(&cmd.program);
    c.args(&cmd.args);
    if let Some(f) = log.and_then(create_log) {
        c.stderr(std::process::Stdio::from(f));
    }
    let status = c
        .status()
        .map_err(|e| format!("could not run {}: {e}", cmd.program))?;
    // With -s openvt switches back to the previous VT itself; chvt is a best-effort backup.
    if cfg.strategy == Strategy::Vt && which("chvt").is_some() {
        let _ = Command::new("chvt").arg(cfg.return_vt.to_string()).status();
    }
    if status.success() {
        Ok(())
    } else {
        // A large file must not exhaust memory: only the end is read
        let text = log.map(read_tail).unwrap_or_default();
        Err(failure_message(&cmd.program, &status.to_string(), &text))
    }
}

/// Last 16 KiB of a file, as text.
fn read_tail(p: &Path) -> String {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(p) else {
        return String::new();
    };
    let len = f.metadata().map_or(0, |m| m.len());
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
            PathBuf::from("/srv/media/a b.jpg"),
            PathBuf::from("/srv/media/v;rm -rf.mp4"),
        ]
    }

    #[test]
    fn directo_strategy() {
        let mut c = Config::default();
        c.strategy = Strategy::Directo;
        let cmd = build_cmd(&c, Mode::Single, &files());
        assert_eq!(cmd.program, "mpv");
        assert_eq!(&cmd.args[..2], &["--vo=drm", "--fs"]);
        assert!(cmd
            .args
            .contains(&"--image-display-duration=inf".to_string()));
        let sep = cmd.args.iter().position(|a| a == "--").unwrap();
        // paths as literal arguments, after "--"
        assert_eq!(cmd.args[sep + 2], "/srv/media/v;rm -rf.mp4");
    }

    #[test]
    fn vo_configurable_and_validated() {
        let mut c = Config::default();
        c.vo = "sdl".into();
        assert_eq!(mpv_args(&c, Mode::Single, &files())[0], "--vo=sdl");
        c.vo = "x; rm".into();
        assert_eq!(mpv_args(&c, Mode::Single, &files())[0], "--vo=drm");
        c.vo = String::new();
        assert_eq!(mpv_args(&c, Mode::Single, &files())[0], "--vo=drm");
    }

    #[test]
    fn vt_strategy() {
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
    fn mpv_log_in_addon_state_dir() {
        let get = |k: &str| {
            (k == "SENTINUX_STATE_DIR").then(|| "/run/sentinux/addons/galeria".to_string())
        };
        assert_eq!(
            log_path_with(&get).as_deref(),
            Some(Path::new("/run/sentinux/addons/galeria/mpv.log"))
        );
        // Without a state folder nothing is written to /tmp
        assert_eq!(log_path_with(&|_| None), None);
    }

    #[test]
    fn log_file_goes_before_separator() {
        let mut c = Config::default();
        c.strategy = Strategy::Vt;
        let cmd = build_cmd_logged(&c, Mode::Single, &files(), Some(Path::new("/x/mpv.log")));
        let sep = cmd.args.iter().position(|a| a == "--").unwrap();
        let sep2 = cmd.args.iter().rposition(|a| a == "--").unwrap();
        // the first `--` belongs to openvt; mpv's comes later, with the option right before it
        assert!(sep < sep2);
        assert_eq!(cmd.args[sep2 - 1], "--log-file=/x/mpv.log");
        assert_eq!(cmd.args[sep2 + 1], "/srv/media/a b.jpg");
        // without a log, same as build_cmd
        assert_eq!(
            build_cmd(&c, Mode::Single, &files()),
            build_cmd_logged(&c, Mode::Single, &files(), None)
        );
    }

    #[test]
    fn log_tail_prefers_errors_and_cleans() {
        let log = "[  0.001][v][cplayer] mpv 0.37\n\
                   [  0.200][v][vo/drm] probing\n\
                   [  0.300][e][vo/drm] Failed to open DRM device /dev/dri/card0: Permission denied\n\
                   [  0.301][e][vo/drm] Failed to open DRM device /dev/dri/card0: Permission denied\n\
                   [  0.310][e][cplayer] Error opening/initializing the selected video_out (--vo) device.\n\
                   [  0.400][i][cplayer] Exiting... (Errors when loading file)\n";
        let t = log_tail(log, 3);
        // consecutive duplicates are merged; non-error lines are skipped when errors exist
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
            m.starts_with("mpv exited with exit status: 1: Exiting"),
            "{m}"
        );
        assert!(m.contains(" | Error opening"));
    }

    #[test]
    fn log_tail_without_errors_and_empty() {
        assert_eq!(log_tail("a\n\n b \nc\nd\n", 2), vec!["c", "d"]);
        assert!(log_tail("", 3).is_empty());
        assert_eq!(
            failure_message("openvt", "exit status: 1", ""),
            "openvt exited with exit status: 1"
        );
        let long = "x".repeat(300);
        assert_eq!(log_tail(&long, 1)[0].chars().count(), 101);
    }

    #[cfg(unix)]
    #[test]
    fn run_writes_stderr_to_log_and_summarizes() {
        let d = crate::fsx::tests::tmpdir("player-log");
        let log = d.join("mpv.log");
        let cfg = Config::default();
        let cmd = Cmd {
            program: "sh".into(),
            args: vec![
                "-c".into(),
                "echo 'Failed to open DRM' >&2; echo stderr noise >&2; exit 3".into(),
            ],
        };
        let e = run(&cfg, &cmd, Some(&log)).unwrap_err();
        assert!(e.starts_with("sh exited with"), "{e}");
        assert!(e.contains("Failed to open DRM"), "{e}");
        assert!(std::fs::read_to_string(&log)
            .unwrap()
            .contains("stderr noise"));
        // success: no error
        let ok = Cmd {
            program: "true".into(),
            args: vec![],
        };
        assert!(run(&cfg, &ok, Some(&log)).is_ok());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn modes() {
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
    fn selection_rejects_outside_roots() {
        let all = vec![mf("/does/not/exist/a.jpg", Kind::Image)];
        let roots = vec![PathBuf::from("/srv")];
        assert!(select_files(Mode::Single, &all, Some(0), &roots).is_err());
        assert!(select_files(Mode::Single, &all, None, &roots).is_err());
        let vids = vec![mf("/x/v.mp4", Kind::Video)];
        assert!(select_files(Mode::Slideshow, &vids, None, &roots).is_err());
    }

    #[test]
    fn selection_valid_inside_root() {
        let d = crate::fsx::tests::tmpdir("player");
        let f = d.join("a.jpg");
        std::fs::write(&f, b"x").unwrap();
        let all = vec![mf(f.to_str().unwrap(), Kind::Image)];
        let got = select_files(Mode::Slideshow, &all, None, std::slice::from_ref(&d)).unwrap();
        assert_eq!(got.len(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }
}
