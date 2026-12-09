pub mod addons;
pub mod agent;
pub mod app;
pub mod cli;
pub mod collectors;
pub mod config;
pub mod console_inhibit;
pub mod events;
pub mod i18n;
pub mod models;
pub mod proc_util;
pub mod runtime;
pub mod self_metrics;
pub mod ui;
pub mod version;

use anyhow::Result;
use app::App;
use config::AppConfig;
use crossterm::{
    cursor::{Hide, Show},
    event::{DisableBracketedPaste, EnableBracketedPaste},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use events::EventHandler;
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;
use std::io::{stdout, Stdout};
use std::panic;

struct TerminalCleanup;
impl Drop for TerminalCleanup {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(stdout(), DisableBracketedPaste, LeaveAlternateScreen, Show);
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    // Strict argument parsing lives in `cli`; an error prints the help and exits with 2.
    let args: Vec<String> = std::env::args().skip(1).collect();
    let opts = match cli::parse_args(&args) {
        Ok(cli::Cli::Help) => {
            print!("{}", cli::HELP);
            return Ok(());
        }
        Ok(cli::Cli::Version { json: true }) => {
            println!("{}", cli::version_json());
            return Ok(());
        }
        Ok(cli::Cli::Version { json: false }) => {
            println!("sentinux v{}", version::version_string());
            return Ok(());
        }
        Ok(cli::Cli::CheckConfig(path)) => std::process::exit(check_config(&path)),
        Ok(cli::Cli::Run(o)) => o,
        Err(e) => {
            eprintln!("Error: {e}\n");
            eprint!("{}", cli::HELP);
            std::process::exit(2);
        }
    };
    let is_agent = opts.agent;
    let custom_port = opts.port;
    let config_path = opts.config;

    // An explicit --config that points to nothing is a usage error in both modes
    // (without --config, a missing config.yaml just means "use the defaults").
    if opts.config_explicit && !std::path::Path::new(&config_path).exists() {
        eprintln!("Error: configuration file '{config_path}' does not exist");
        std::process::exit(2);
    }

    // If config.yaml exists but does not parse:
    //    - agent: exit with code 2 (the defaults listen on 0.0.0.0 without a
    //      token; silently starting like that would be worse than not starting);
    //    - kiosk: start with defaults, a persistent alert and saving blocked
    //      (the screen stays useful; fix the file and press R in Config).
    let (mut config, load_error) = match AppConfig::load(&config_path) {
        Ok(cfg) => (cfg, None),
        Err(e) if is_agent => {
            eprintln!("Error: invalid configuration in {e}");
            eprintln!(
                "Fix the file (or use --config <PATH>); the agent does not start with defaults."
            );
            std::process::exit(2);
        }
        Err(e) => (AppConfig::default(), Some(e)),
    };
    if let Some(port) = custom_port {
        config.agent.port = port;
    }

    if is_agent {
        return agent::run_agent(config).await;
    }

    // Keep the Linux TTY from blanking or powering down the screen.
    let inhibitor = console_inhibit::ConsoleInhibitor::enable();

    // Restore the terminal on panic.
    let default_hook = panic::take_hook();
    panic::set_hook(Box::new(move |panic_info| {
        let _ = disable_raw_mode();
        let _ = execute!(stdout(), DisableBracketedPaste, LeaveAlternateScreen, Show);
        default_hook(panic_info);
    }));

    let cleanup = TerminalCleanup;
    enable_raw_mode()?;
    let mut stdout = stdout();
    // Bracketed paste: pasted text arrives whole (its newlines are not Enter presses)
    execute!(stdout, EnterAlternateScreen, EnableBracketedPaste, Hide)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;
    terminal.clear()?;

    // The first frame is drawn right away with empty state: collectors run in the
    // background (runtime::spawn_collectors) and their first reading is immediate.
    let mut app = App::new(config);
    app.config_path = std::path::PathBuf::from(&config_path);
    // User themes from the config folder; warnings go to the log from startup on.
    app.reload_themes();
    if let Some(e) = load_error {
        app.set_config_load_error(e.to_string());
    }
    app.reevaluate_alerts();

    // Event bus (keyboard with retry, tick, signals) and main loop.
    let mut events = EventHandler::with_tick(events::tick_for(app.config.ui.low_power));
    let exit = runtime::run_loop_with(
        &mut terminal,
        &mut app,
        &mut events,
        &runtime::spawn_collectors,
        &mut addons::view::CrosstermHandoff,
        || inhibitor.heartbeat(),
    )
    .await;

    // Clean shutdown: restore active brightness (if dimmed), terminal and console.
    app.brightness_mgr.restore_on_exit();
    restore_terminal(&mut terminal)?;
    drop(cleanup);
    match exit? {
        runtime::LoopExit::Quit => {
            drop(inhibitor);
            Ok(())
        }
        // The inhibitor is not restored: the new process enables it again.
        runtime::LoopExit::Reexec => Err(reexec()),
    }
}

/// `--check-config`: validates the YAML without touching the terminal. 0 = valid,
/// 2 = invalid or unreadable. A missing file is an error (unlike at startup,
/// where it counts as a first run with defaults).
fn check_config(path: &str) -> i32 {
    if !std::path::Path::new(path).exists() {
        eprintln!("Error: configuration file '{path}' does not exist");
        return 2;
    }
    match AppConfig::load(path) {
        Ok(_) => {
            println!("valid configuration: {path}");
            0
        }
        Err(e) => {
            eprintln!("Error: invalid configuration in {e}");
            2
        }
    }
}

/// Replaces the process with a fresh run of the same binary and the same
/// arguments. Only returns if `exec` fails.
#[cfg(unix)]
fn reexec() -> anyhow::Error {
    use std::os::unix::process::CommandExt;
    let exe = match std::env::current_exe() {
        Ok(p) => clean_deleted_suffix(p),
        Err(e) => return anyhow::anyhow!("could not locate the executable: {e}"),
    };
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    let err = std::process::Command::new(&exe).args(args).exec();
    anyhow::anyhow!("could not re-exec {}: {err}", exe.display())
}

/// If the binary was replaced on disk (deploy), Linux reports "/path (deleted)":
/// run the new file at that path.
#[cfg_attr(not(unix), allow(dead_code))]
fn clean_deleted_suffix(p: std::path::PathBuf) -> std::path::PathBuf {
    let s = p.to_string_lossy();
    match s.strip_suffix(" (deleted)") {
        Some(clean) => std::path::PathBuf::from(clean),
        None => p,
    }
}

#[cfg(not(unix))]
fn reexec() -> anyhow::Error {
    anyhow::anyhow!("re-executing the process is only supported on unix")
}

fn restore_terminal(terminal: &mut Terminal<CrosstermBackend<Stdout>>) -> Result<()> {
    disable_raw_mode()?;
    execute!(
        terminal.backend_mut(),
        DisableBracketedPaste,
        LeaveAlternateScreen,
        Show
    )?;
    terminal.show_cursor()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn reexec_path_drops_the_deleted_marker() {
        assert_eq!(
            clean_deleted_suffix(PathBuf::from("/usr/local/bin/sentinux (deleted)")),
            PathBuf::from("/usr/local/bin/sentinux")
        );
        assert_eq!(
            clean_deleted_suffix(PathBuf::from("/usr/local/bin/sentinux")),
            PathBuf::from("/usr/local/bin/sentinux")
        );
    }

    #[test]
    fn check_config_exit_codes() {
        let dir = std::env::temp_dir().join(format!("sx-chk-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ok = dir.join("ok.yaml");
        let bad = dir.join("bad.yaml");
        std::fs::write(&ok, "theme: mocha\n").unwrap();
        std::fs::write(&bad, "theme: [unclosed\n").unwrap();
        assert_eq!(check_config(ok.to_str().unwrap()), 0);
        assert_eq!(check_config(bad.to_str().unwrap()), 2);
        assert_eq!(check_config(dir.join("nope.yaml").to_str().unwrap()), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
