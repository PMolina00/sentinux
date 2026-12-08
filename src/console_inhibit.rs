use crate::proc_util::run_with_timeout;
use std::io::{stdout, Write};
use std::time::Duration;

/// Plazo para `setterm`: si la consola no responde no se frena el arranque ni la salida.
const SETTERM_TIMEOUT: Duration = Duration::from_secs(1);

pub struct ConsoleInhibitor;

impl ConsoleInhibitor {
    pub fn enable() -> Self {
        // 1. Intentar configurar setterm para desactivar apagado y reposo de pantalla
        let _ = run_with_timeout(
            "setterm",
            &["--blank", "0", "--powerdown", "0", "--powersave", "off"],
            SETTERM_TIMEOUT,
        );

        // 2. Enviar secuencias de escape ANSI directas a la terminal Linux TTY:
        // \x1b[9;0]  -> Desactiva el temporizador de consoleblank
        // \x1b[14;0] -> Desactiva VESA powerdown
        // \x1b[13]   -> Despierta la pantalla inmediatamente si estaba en reposo
        print!("\x1b[9;0]\x1b[14;0]\x1b[13]");
        let _ = stdout().flush();

        Self
    }

    pub fn heartbeat(&self) {
        // Enviar un pulso de actividad a la consola del kernel para reiniciar el temporizador de apagado
        print!("\x1b[13]");
        let _ = stdout().flush();
    }
}

impl Drop for ConsoleInhibitor {
    fn drop(&mut self) {
        // Restaurar tiempo de reposo estándar (10 minutos) al cerrar el programa
        let _ = run_with_timeout(
            "setterm",
            &["--blank", "10", "--powersave", "on"],
            SETTERM_TIMEOUT,
        );
        print!("\x1b[9;10]");
        let _ = stdout().flush();
    }
}
