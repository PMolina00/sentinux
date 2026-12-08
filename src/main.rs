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
    // 1. Analizar argumentos (parseo estricto en `cli`; error = ayuda y código 2)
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

    // 2. Cargar configuración. Si config.yaml existe pero no parsea:
    //    - agente: se sale con código 2 (los valores por defecto escuchan en
    //      0.0.0.0 sin token: arrancar así en silencio sería peor que no arrancar);
    //    - kiosk: arranca con valores por defecto, alerta persistente y guardado
    //      bloqueado (la pantalla queda útil y se puede corregir y pulsar R en Config).
    let (mut config, load_error) = match AppConfig::load(&config_path) {
        Ok(cfg) => (cfg, None),
        Err(e) if is_agent => {
            eprintln!("Error: configuración inválida en {e}");
            eprintln!("Corrige el archivo (o usa --config <RUTA>); el agente no arranca con valores por defecto.");
            std::process::exit(2);
        }
        Err(e) => (AppConfig::default(), Some(e)),
    };
    if let Some(port) = custom_port {
        config.agent.port = port;
    }

    // Si se invoca en modo agente (--agent), ejecutar el demonio ligero sin TUI
    if is_agent {
        return agent::run_agent(config).await;
    }

    // 3. Prevenir apagado o suspensión de pantalla en Linux TTY (inhibidor de consola)
    let inhibitor = console_inhibit::ConsoleInhibitor::enable();

    // 4. Configurar Panic Hook para restaurar la terminal en caso de error imprevisto
    let default_hook = panic::take_hook();
    panic::set_hook(Box::new(move |panic_info| {
        let _ = disable_raw_mode();
        let _ = execute!(stdout(), DisableBracketedPaste, LeaveAlternateScreen, Show);
        default_hook(panic_info);
    }));

    // 5. Inicializar Terminal y Salvaguarda de Restauración
    let cleanup = TerminalCleanup;
    enable_raw_mode()?;
    let mut stdout = stdout();
    // Pegado entre corchetes: un texto pegado llega entero (sus saltos de línea no son Enter)
    execute!(stdout, EnterAlternateScreen, EnableBracketedPaste, Hide)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;
    terminal.clear()?;

    // 6. Estado. Se dibuja enseguida con el estado vacío: los colectores corren en
    //    segundo plano (runtime::spawn_collectors) y su primera lectura es inmediata.
    let mut app = App::new(config);
    app.config_path = std::path::PathBuf::from(&config_path);
    // Temas de usuario de la carpeta de config: avisos al registro desde el arranque
    app.reload_themes();
    if let Some(e) = load_error {
        app.set_config_load_error(e.to_string());
    }
    app.reevaluate_alerts();

    // 7. Bus de eventos (teclado con reintento, tick, señales) y bucle principal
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

    // 8. Restauración limpia: brillo activo (si se salió atenuado), terminal y consola
    app.brightness_mgr.restore_on_exit();
    restore_terminal(&mut terminal)?;
    drop(cleanup);
    match exit? {
        runtime::LoopExit::Quit => {
            drop(inhibitor);
            Ok(())
        }
        // El inhibidor no se restaura: el proceso nuevo lo vuelve a activar
        runtime::LoopExit::Reexec => Err(reexec()),
    }
}

/// `--check-config`: valida el YAML sin tocar la terminal. 0 = válido, 2 = inválido
/// o ilegible. Un archivo inexistente es un error (a diferencia del arranque,
/// que lo toma como primer arranque con valores por defecto).
fn check_config(path: &str) -> i32 {
    if !std::path::Path::new(path).exists() {
        eprintln!("Error: no existe el archivo de configuración '{path}'");
        return 2;
    }
    match AppConfig::load(path) {
        Ok(_) => {
            println!("configuración válida: {path}");
            0
        }
        Err(e) => {
            eprintln!("Error: configuración inválida en {e}");
            2
        }
    }
}

/// Reemplaza el proceso por una ejecución nueva del mismo binario con los
/// mismos argumentos. Solo vuelve si `exec` falla.
#[cfg(unix)]
fn reexec() -> anyhow::Error {
    use std::os::unix::process::CommandExt;
    let exe = match std::env::current_exe() {
        Ok(p) => clean_deleted_suffix(p),
        Err(e) => return anyhow::anyhow!("no se pudo ubicar el ejecutable: {e}"),
    };
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    let err = std::process::Command::new(&exe).args(args).exec();
    anyhow::anyhow!("no se pudo reejecutar {}: {err}", exe.display())
}

/// Si el binario se reemplazó en disco (deploy), Linux informa "/ruta (deleted)":
/// se ejecuta el archivo nuevo de esa ruta.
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
    anyhow::anyhow!("reejecutar el proceso solo está soportado en unix")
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
