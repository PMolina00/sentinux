//! Addons `kind: view`: "ceder la pantalla".
//!
//! Al pulsar la tecla del addon, el bucle llama a [`hand_over`]:
//! 1. `InputHandle::pause()` y espera a que el lector suelte la terminal;
//! 2. [`TerminalHandoff::suspend`]: sale del modo raw y de la pantalla
//!    alternativa y muestra el cursor;
//! 3. lanza el ejecutable heredando la TTY y espera (con `max_session_sec`
//!    opcional);
//! 4. [`TerminalHandoff::resume`]: vuelve a raw + pantalla alternativa;
//!    `terminal.clear()` fuerza el redibujado completo; `resume()` del teclado.
//!
//! Los colectores siguen en segundo plano mientras tanto (solo no se dibuja).
//! La cesión de la terminal va detrás de un trait para poder probar la
//! secuencia con `TestBackend` y un comando falso.

use super::exec::{kill_group, reclaim_foreground, spawn_error, ExecEnv, SIGKILL, SIGTERM};
use super::AddonSpec;
use crate::events::InputHandle;
use ratatui::backend::Backend;
use ratatui::Terminal;
use std::io;
use std::time::Duration;

/// Cómo se suelta y se recupera la terminal.
pub trait TerminalHandoff<B: Backend> {
    fn suspend(&mut self, terminal: &mut Terminal<B>) -> io::Result<()>;
    fn resume(&mut self, terminal: &mut Terminal<B>) -> io::Result<()>;
}

/// Sin terminal real (tests del bucle que no prueban vistas): no cede nada.
pub struct NoHandoff;

impl<B: Backend> TerminalHandoff<B> for NoHandoff {
    fn suspend(&mut self, _t: &mut Terminal<B>) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "esta sesión no puede ceder la terminal",
        ))
    }
    fn resume(&mut self, _t: &mut Terminal<B>) -> io::Result<()> {
        Ok(())
    }
}

/// La terminal real del kiosk (crossterm).
pub struct CrosstermHandoff;

impl<W: io::Write> TerminalHandoff<ratatui::backend::CrosstermBackend<W>> for CrosstermHandoff {
    fn suspend(
        &mut self,
        terminal: &mut Terminal<ratatui::backend::CrosstermBackend<W>>,
    ) -> io::Result<()> {
        use crossterm::event::DisableBracketedPaste;
        use crossterm::terminal::{disable_raw_mode, LeaveAlternateScreen};
        disable_raw_mode()?;
        crossterm::execute!(
            terminal.backend_mut(),
            DisableBracketedPaste,
            LeaveAlternateScreen,
            crossterm::cursor::Show
        )?;
        terminal.show_cursor()
    }

    fn resume(
        &mut self,
        terminal: &mut Terminal<ratatui::backend::CrosstermBackend<W>>,
    ) -> io::Result<()> {
        use crossterm::event::EnableBracketedPaste;
        use crossterm::terminal::{enable_raw_mode, EnterAlternateScreen};
        enable_raw_mode()?;
        crossterm::execute!(
            terminal.backend_mut(),
            EnterAlternateScreen,
            EnableBracketedPaste,
            crossterm::cursor::Hide
        )?;
        terminal.hide_cursor()
    }
}

/// Ejecuta la vista con la TTY heredada y espera a que termine.
pub async fn launch_view(env: &ExecEnv, spec: &AddonSpec) -> Result<(), String> {
    let mut cmd = env.command(spec, true)?;
    let mut child = cmd.spawn().map_err(|e| spawn_error(&spec.argv[0], &e))?;
    let pid = child.id();
    let status = match spec.max_session {
        Some(limit) => match tokio::time::timeout(limit, child.wait()).await {
            Ok(r) => r,
            Err(_) => {
                // Todo el grupo (la vista puede haber lanzado mpv, openvt...):
                // primero SIGTERM con un margen y luego SIGKILL a lo que quede
                if let Some(pid) = pid {
                    kill_group(pid, SIGTERM);
                }
                if tokio::time::timeout(Duration::from_secs(2), child.wait())
                    .await
                    .is_err()
                {
                    let _ = child.start_kill();
                    let _ = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;
                }
                if let Some(pid) = pid {
                    kill_group(pid, SIGKILL);
                }
                reclaim_foreground();
                return Err(format!("sesión cerrada tras {} s", limit.as_secs()));
            }
        },
        None => child.wait().await,
    };
    // La vista tenía la terminal en primer plano: recuperarla ya, antes de
    // tocar el teclado (si no, leerlo pararía al kiosk con SIGTTIN)
    reclaim_foreground();
    let status = status.map_err(|e| format!("error esperando la vista: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(match status.code() {
            Some(c) => format!("salió con código {c}"),
            None => "terminó por una señal".to_string(),
        })
    }
}

/// Secuencia completa de cesión y recuperación de la terminal. Siempre
/// intenta restaurar, aunque el programa no exista o falle.
pub async fn hand_over<B: Backend>(
    terminal: &mut Terminal<B>,
    handoff: &mut dyn TerminalHandoff<B>,
    input: Option<&InputHandle>,
    env: &ExecEnv,
    spec: &AddonSpec,
) -> Result<(), String> {
    if let Some(i) = input {
        i.pause();
        let _ = tokio::time::timeout(Duration::from_secs(1), i.wait_paused()).await;
    }
    let result = match handoff.suspend(terminal) {
        Ok(()) => launch_view(env, spec).await,
        Err(e) => Err(format!("no se pudo ceder la terminal: {e}")),
    };
    let restored = handoff.resume(terminal);
    let _ = terminal.clear();
    if let Some(i) = input {
        i.resume();
    }
    match (result, restored) {
        (Err(e), _) => Err(e),
        (Ok(()), Err(e)) => Err(format!("no se pudo restaurar la terminal: {e}")),
        (Ok(()), Ok(())) => Ok(()),
    }
}
