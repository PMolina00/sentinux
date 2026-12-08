//! Subprocesos auxiliares (setterm, brightnessctl) con plazo máximo: nunca se
//! espera indefinidamente a un programa externo desde el hilo del bucle.

use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

/// Ejecuta `program args` sin entrada ni salida y espera como mucho `limit`.
/// Si se pasa del plazo lo mata. Devuelve el estado de salida si terminó a tiempo.
pub fn run_with_timeout(program: &str, args: &[&str], limit: Duration) -> Option<ExitStatus> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + limit;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

/// Igual que [`run_with_timeout`] pero sin bloquear a quien llama: corre en un
/// hilo de `spawn_blocking` si hay runtime de tokio, o en un hilo propio si no.
pub fn spawn_with_timeout(program: &'static str, args: Vec<String>, limit: Duration) {
    let job = move || {
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let _ = run_with_timeout(program, &refs, limit);
    };
    match tokio::runtime::Handle::try_current() {
        Ok(handle) => {
            handle.spawn_blocking(job);
        }
        Err(_) => {
            let _ = std::thread::Builder::new()
                .name("sentinux-cmd".into())
                .spawn(job);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_program_returns_none_quickly() {
        let t = Instant::now();
        assert!(run_with_timeout("sentinux-no-existe-xyz", &[], Duration::from_secs(5)).is_none());
        assert!(t.elapsed() < Duration::from_secs(2));
    }

    #[cfg(unix)]
    #[test]
    fn slow_program_is_killed_at_the_deadline() {
        let t = Instant::now();
        assert!(run_with_timeout("sleep", &["5"], Duration::from_millis(200)).is_none());
        assert!(t.elapsed() < Duration::from_secs(2));
    }
}
