//! `kind: view` addons: "hand over the screen".
//!
//! When the addon's key is pressed, the loop calls [`hand_over`]:
//! 1. `InputHandle::pause()` and wait for the reader to release the terminal;
//! 2. [`TerminalHandoff::suspend`]: leave raw mode and the alternate screen
//!    and show the cursor;
//! 3. launch the executable inheriting the TTY and wait (with an optional
//!    `max_session_sec`);
//! 4. [`TerminalHandoff::resume`]: back to raw + alternate screen;
//!    `terminal.clear()` forces a full redraw; keyboard `resume()`.
//!
//! The collectors keep running in the background meanwhile (only drawing stops).
//! The terminal handover sits behind a trait so the sequence can be tested
//! with `TestBackend` and a fake command.

use super::exec::{kill_group, reclaim_foreground, spawn_error, ExecEnv, SIGKILL, SIGTERM};
use super::AddonSpec;
use crate::events::InputHandle;
use ratatui::backend::Backend;
use ratatui::Terminal;
use std::io;
use std::time::Duration;

/// How the terminal is released and reclaimed.
pub trait TerminalHandoff<B: Backend> {
    fn suspend(&mut self, terminal: &mut Terminal<B>) -> io::Result<()>;
    fn resume(&mut self, terminal: &mut Terminal<B>) -> io::Result<()>;
}

/// No real terminal (loop tests that do not exercise views): hands over nothing.
pub struct NoHandoff;

impl<B: Backend> TerminalHandoff<B> for NoHandoff {
    fn suspend(&mut self, _t: &mut Terminal<B>) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "this session cannot hand over the terminal",
        ))
    }
    fn resume(&mut self, _t: &mut Terminal<B>) -> io::Result<()> {
        Ok(())
    }
}

/// The kiosk's real terminal (crossterm).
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

/// Runs the view with the inherited TTY and waits for it to finish.
pub async fn launch_view(env: &ExecEnv, spec: &AddonSpec) -> Result<(), String> {
    let mut cmd = env.command(spec, true)?;
    let mut child = cmd.spawn().map_err(|e| spawn_error(&spec.argv[0], &e))?;
    let pid = child.id();
    let status = match spec.max_session {
        Some(limit) => match tokio::time::timeout(limit, child.wait()).await {
            Ok(r) => r,
            Err(_) => {
                // The whole group (the view may have started mpv, openvt...):
                // SIGTERM first with a grace period, then SIGKILL whatever is left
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
                return Err(format!("session closed after {} s", limit.as_secs()));
            }
        },
        None => child.wait().await,
    };
    // The view had the terminal in the foreground: reclaim it now, before
    // touching the keyboard (otherwise reading it would stop the kiosk with SIGTTIN)
    reclaim_foreground();
    let status = status.map_err(|e| format!("error waiting for the view: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(match status.code() {
            Some(c) => format!("exited with code {c}"),
            None => "terminated by a signal".to_string(),
        })
    }
}

/// Full terminal handover and recovery sequence. It always tries to restore
/// the terminal, even if the program does not exist or fails.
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
        Err(e) => Err(format!("could not hand over the terminal: {e}")),
    };
    let restored = handoff.resume(terminal);
    let _ = terminal.clear();
    if let Some(i) = input {
        i.resume();
    }
    match (result, restored) {
        (Err(e), _) => Err(e),
        (Ok(()), Err(e)) => Err(format!("could not restore the terminal: {e}")),
        (Ok(()), Ok(())) => Ok(()),
    }
}
