use crate::config::BrightnessConfig;
use crate::models::BrightnessMetrics;
use std::fs;
use std::path::{Path, PathBuf};

/// `brightnessctl set N%` en segundo plano con plazo de 2 s: se llama desde el
/// manejo de teclas y no debe frenar el bucle principal.
fn brightnessctl_set(percent: u8) {
    crate::proc_util::spawn_with_timeout(
        "brightnessctl",
        vec!["set".to_string(), format!("{percent}%")],
        std::time::Duration::from_secs(2),
    );
}

pub struct BrightnessManager {
    config: BrightnessConfig,
    device_dir: Option<PathBuf>,
    max_raw: u32,
    current_raw: u32,
    current_percent: u8,
    is_available: bool,
    is_dimmed: bool,
}

impl BrightnessManager {
    pub fn new(config: BrightnessConfig) -> Self {
        let mut mgr = Self {
            config: config.clone(),
            device_dir: None,
            max_raw: 100,
            current_raw: 100,
            current_percent: config.active_percent,
            is_available: false,
            is_dimmed: false,
        };

        if !config.enabled {
            return mgr;
        }

        mgr.discover_device();
        mgr.refresh();

        // Aplicar brillo activo inicial si el dispositivo está disponible
        if mgr.is_available {
            let active = mgr.config.active_percent;
            mgr.set_percent(active);
        }

        mgr
    }

    fn discover_device(&mut self) {
        if !self.config.device_path.is_empty() {
            let p = PathBuf::from(&self.config.device_path);
            if p.exists() {
                self.device_dir = Some(p);
                self.is_available = true;
                return;
            }
        }

        // Buscar automáticamente en /sys/class/backlight/*
        let backlight_root = Path::new("/sys/class/backlight");
        if let Ok(entries) = fs::read_dir(backlight_root) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.join("brightness").exists() && path.join("max_brightness").exists() {
                    self.device_dir = Some(path);
                    self.is_available = true;
                    return;
                }
            }
        }

        // Si no hay backlight nativo, buscar en /sys/class/leds/*backlight*
        let leds_root = Path::new("/sys/class/leds");
        if let Ok(entries) = fs::read_dir(leds_root) {
            for entry in entries.flatten() {
                let path = entry.path();
                let name = path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_lowercase();
                if name.contains("backlight") && path.join("brightness").exists() {
                    self.device_dir = Some(path);
                    self.is_available = true;
                    return;
                }
            }
        }

        self.is_available = false;
    }

    pub fn refresh(&mut self) {
        if let Some(ref dir) = self.device_dir {
            if let Ok(max_str) = fs::read_to_string(dir.join("max_brightness")) {
                if let Ok(max_val) = max_str.trim().parse::<u32>() {
                    self.max_raw = max_val.max(1);
                }
            }

            if let Ok(cur_str) = fs::read_to_string(dir.join("brightness")) {
                if let Ok(cur_val) = cur_str.trim().parse::<u32>() {
                    self.current_raw = cur_val;
                    self.current_percent =
                        ((cur_val as f64 / self.max_raw as f64) * 100.0).round() as u8;
                }
            }
        }
    }

    pub fn set_percent(&mut self, percent: u8) {
        let clamped = percent.clamp(1, 100);
        self.current_percent = clamped;

        if let Some(ref dir) = self.device_dir {
            let target_raw = ((clamped as f64 / 100.0) * self.max_raw as f64).round() as u32;
            let target_raw = target_raw.clamp(1, self.max_raw);
            if fs::write(dir.join("brightness"), target_raw.to_string()).is_ok() {
                self.current_raw = target_raw;
            } else {
                // Si falló por permisos directos, intentar llamar a brightnessctl como fallback
                brightnessctl_set(clamped);
            }
        } else {
            // Si no se encontró /sys/class/backlight, probar si brightnessctl puede controlarlo
            brightnessctl_set(clamped);
        }
    }

    /// Al salir (o ante SIGTERM): deja la pantalla con el brillo activo, para
    /// no quedar atenuada si se cerró durante el salvapantallas.
    pub fn restore_on_exit(&mut self) {
        if self.config.enabled && self.is_dimmed {
            self.is_dimmed = false;
            self.set_percent(self.config.active_percent);
        }
    }

    pub fn increase(&mut self, step: u8) {
        let new_val = self.current_percent.saturating_add(step).min(100);
        self.set_percent(new_val);
    }

    pub fn decrease(&mut self, step: u8) {
        let new_val = self.current_percent.saturating_sub(step).max(5);
        self.set_percent(new_val);
    }

    pub fn set_dimmed(&mut self, dimmed: bool) {
        if !self.config.auto_dim_in_standby {
            return;
        }

        self.is_dimmed = dimmed;
        if dimmed {
            self.set_percent(self.config.standby_percent);
        } else {
            self.set_percent(self.config.active_percent);
        }
    }

    pub fn get_metrics(&self) -> BrightnessMetrics {
        let device_name = self
            .device_dir
            .as_ref()
            .and_then(|p| p.file_name())
            .map_or_else(
                || "Virtual / Simulado".to_string(),
                |f| f.to_string_lossy().to_string(),
            );

        BrightnessMetrics {
            current_percent: self.current_percent,
            max_raw: self.max_raw,
            current_raw: self.current_raw,
            device_name,
            is_available: self.is_available,
            is_dimmed: self.is_dimmed,
        }
    }
}
