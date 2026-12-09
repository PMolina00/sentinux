use crate::proc_util::run_with_timeout;
use std::io::{stdout, Write};
use std::time::Duration;

/// Timeout for `setterm`, so an unresponsive console never stalls startup or shutdown.
const SETTERM_TIMEOUT: Duration = Duration::from_secs(1);

pub struct ConsoleInhibitor;

impl ConsoleInhibitor {
    pub fn enable() -> Self {
        // Disable screen blanking and power saving via setterm.
        let _ = run_with_timeout(
            "setterm",
            &["--blank", "0", "--powerdown", "0", "--powersave", "off"],
            SETTERM_TIMEOUT,
        );

        // Also send the escape sequences straight to the Linux TTY:
        // \x1b[9;0]  -> disable the consoleblank timer
        // \x1b[14;0] -> disable VESA powerdown
        // \x1b[13]   -> unblank the screen right away
        print!("\x1b[9;0]\x1b[14;0]\x1b[13]");
        let _ = stdout().flush();

        Self
    }

    pub fn heartbeat(&self) {
        // Unblank pulse: resets the kernel console blank timer.
        print!("\x1b[13]");
        let _ = stdout().flush();
    }
}

impl Drop for ConsoleInhibitor {
    fn drop(&mut self) {
        // Restore the standard 10-minute blank timeout on exit.
        let _ = run_with_timeout(
            "setterm",
            &["--blank", "10", "--powersave", "on"],
            SETTERM_TIMEOUT,
        );
        print!("\x1b[9;10]");
        let _ = stdout().flush();
    }
}
