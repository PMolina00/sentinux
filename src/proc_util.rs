//! Helper subprocesses (setterm, brightnessctl) with a deadline: the loop thread
//! never waits indefinitely on an external program.

use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

/// Runs `program args` with no stdin/stdout/stderr and waits at most `limit`,
/// killing it past the deadline. Returns the exit status if it finished in time.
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

/// Like [`run_with_timeout`] but without blocking the caller: runs on a
/// `spawn_blocking` thread if a tokio runtime exists, otherwise on its own thread.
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
        assert!(run_with_timeout("sentinux-missing-xyz", &[], Duration::from_secs(5)).is_none());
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
