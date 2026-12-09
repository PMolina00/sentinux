use crate::config::{MountConfig, StorageConfig};
use crate::models::DiskMetrics;
use futures::future::join_all;
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tokio::time::timeout;

/// Plazo de seguridad para montajes locales. `network_timeout_ms` es solo para
/// los de red; un disco local no debería colgarse, pero si lo hace (disco
/// muriendo) el colector no se queda esperando para siempre.
const LOCAL_TIMEOUT: Duration = Duration::from_secs(5);

pub const STATUS_OK: &str = "OK";
pub const STATUS_HUNG: &str = "Colgado (sin respuesta)";
pub const STATUS_TIMEOUT: &str = "Timeout / Red inaccesible";

/// Lectura de un montaje: (total, disponible) en bytes, o None si no está montado.
type Probe = Option<(u64, u64)>;

pub struct DiskCollector {
    config: StorageConfig,
}

/// Bandera "consulta en curso" por ruta de montaje. Es global (no del colector)
/// para que sobreviva a las recargas de configuración: si un `statvfs` sobre un
/// NFS colgado sigue bloqueado, ningún colector nuevo lanza otro hilo encima.
fn busy_flag(path: &str) -> Arc<AtomicBool> {
    static REGISTRY: OnceLock<Mutex<HashMap<String, Arc<AtomicBool>>>> = OnceLock::new();
    let reg = REGISTRY.get_or_init(|| Mutex::new(HashMap::new()));
    let mut map = reg
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    map.entry(path.to_string())
        .or_insert_with(|| Arc::new(AtomicBool::new(false)))
        .clone()
}

/// Libera la bandera al terminar la lectura bloqueante (también si entra en pánico).
struct BusyGuard(Arc<AtomicBool>);
impl Drop for BusyGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

impl DiskCollector {
    pub fn new(config: StorageConfig) -> Self {
        Self { config }
    }

    /// Consulta todos los montajes en paralelo (cada uno en su `spawn_blocking`).
    pub async fn collect(&self) -> Vec<DiskMetrics> {
        let net_timeout = Duration::from_millis(self.config.network_timeout_ms.max(50));
        join_all(
            self.config
                .mounts
                .iter()
                .map(|m| collect_mount(m.clone(), net_timeout)),
        )
        .await
    }
}

async fn collect_mount(mount: MountConfig, net_timeout: Duration) -> DiskMetrics {
    let limit = if mount.is_network {
        net_timeout
    } else {
        LOCAL_TIMEOUT
    };
    let flag = busy_flag(&mount.path);
    // Circuit breaker: la lectura anterior de este montaje sigue bloqueada en
    // el kernel; no se lanza otro hilo (se acumularían sin límite).
    if flag.swap(true, Ordering::SeqCst) {
        return unavailable(&mount, STATUS_HUNG);
    }
    let guard = BusyGuard(flag);
    let path = mount.path.clone();
    let task = tokio::task::spawn_blocking(move || {
        let _guard = guard;
        probe(&path)
    });

    match timeout(limit, task).await {
        Ok(Ok(Some((total, available)))) => {
            let used = total.saturating_sub(available);
            let used_percent = if total > 0 {
                (used as f64 / total as f64) * 100.0
            } else {
                0.0
            };
            DiskMetrics {
                label: mount.label.clone(),
                mount_point: mount.path.clone(),
                total_bytes: total,
                used_bytes: used,
                free_bytes: available,
                used_percent,
                is_network: mount.is_network,
                is_accessible: true,
                temperature_celsius: None,
                status_text: STATUS_OK.to_string(),
            }
        }
        // El punto de montaje no existe o no está montado
        Ok(Ok(None)) => unavailable(
            &mount,
            if mount.is_network {
                "No montado / Inaccesible"
            } else {
                "Desconectado"
            },
        ),
        // Pánico en la lectura (la guarda ya liberó la bandera) o plazo vencido
        // (la bandera queda tomada hasta que el hilo bloqueado vuelva)
        Ok(Err(_)) | Err(_) => unavailable(&mount, STATUS_TIMEOUT),
    }
}

fn unavailable(mount: &MountConfig, status: &str) -> DiskMetrics {
    DiskMetrics {
        label: mount.label.clone(),
        mount_point: mount.path.clone(),
        total_bytes: 0,
        used_bytes: 0,
        free_bytes: 0,
        used_percent: 0.0,
        is_network: mount.is_network,
        is_accessible: false,
        temperature_celsius: None,
        status_text: status.to_string(),
    }
}

/// `statvfs` directo sobre la ruta configurada: no recorre todos los montajes
/// del sistema (antes `Disks::new_with_refreshed_list` hacía statvfs de todos,
/// incluidos los NFS colgados que no interesan).
#[cfg(unix)]
fn probe(path: &str) -> Probe {
    if !Path::new(path).exists() || !is_mount_point(path) {
        return None;
    }
    statvfs(path)
}

#[cfg(unix)]
#[allow(clippy::unnecessary_cast)] // los tipos de statvfs cambian según la plataforma
fn statvfs(path: &str) -> Probe {
    let c_path = std::ffi::CString::new(path).ok()?;
    // SAFETY: `st` es memoria propia inicializada a cero y `c_path` termina en NUL.
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c_path.as_ptr(), &mut st) } != 0 {
        return None;
    }
    let frsize = if st.f_frsize > 0 {
        st.f_frsize as u64
    } else {
        st.f_bsize as u64
    };
    Some((
        (st.f_blocks as u64).saturating_mul(frsize),
        (st.f_bavail as u64).saturating_mul(frsize),
    ))
}

/// La ruta es un punto de montaje según /proc/self/mounts (no toca el sistema
/// de archivos montado). Sin /proc se asume que sí, como hacía antes con `/`.
#[cfg(unix)]
fn is_mount_point(path: &str) -> bool {
    match std::fs::read_to_string("/proc/self/mounts") {
        Ok(table) => mount_table_contains(&table, path),
        Err(_) => true,
    }
}

/// `table` con el formato de /proc/mounts (los espacios van como `\040`).
#[cfg_attr(not(unix), allow(dead_code))]
fn mount_table_contains(table: &str, path: &str) -> bool {
    let wanted = Path::new(path);
    table.lines().any(|line| {
        line.split_whitespace()
            .nth(1)
            .is_some_and(|mp| Path::new(&unescape_mount(mp)) == wanted)
    })
}

/// Decodifica los escapes octales de /proc/mounts (`\040` = espacio, etc.).
#[cfg_attr(not(unix), allow(dead_code))]
fn unescape_mount(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 4 <= bytes.len() {
            let oct = &bytes[i + 1..i + 4];
            if oct.iter().all(|b| (b'0'..=b'7').contains(b)) {
                let v = oct
                    .iter()
                    .fold(0u32, |acc, b| acc * 8 + u32::from(b - b'0'));
                if let Ok(v) = u8::try_from(v) {
                    out.push(v);
                    i += 4;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Fuera de unix se mantiene el método anterior (sysinfo), que es lo que se usa
/// para desarrollar en Windows.
#[cfg(not(unix))]
fn probe(path: &str) -> Probe {
    let p = Path::new(path);
    if !p.exists() {
        return None;
    }
    let disks = sysinfo::Disks::new_with_refreshed_list();
    disks
        .iter()
        .find(|d| d.mount_point() == p)
        .map(|d| (d.total_space(), d.available_space()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mount_table_parsing_handles_escapes_and_trailing_slash() {
        let table = "/dev/sda1 / ext4 rw 0 0\n\
                     srv:/x /mnt/mi\\040nas nfs4 rw 0 0\n\
                     tmpfs /run tmpfs rw 0 0\n";
        assert!(mount_table_contains(table, "/"));
        assert!(mount_table_contains(table, "/mnt/mi nas"));
        assert!(mount_table_contains(table, "/run/"));
        assert!(!mount_table_contains(table, "/mnt"));
        assert_eq!(unescape_mount("a\\040b\\011c"), "a b\tc");
        assert_eq!(unescape_mount("fin\\"), "fin\\");
        assert_eq!(unescape_mount("x\\04"), "x\\04");
    }

    #[tokio::test]
    async fn hung_mount_is_not_probed_twice() {
        let mount = MountConfig {
            path: "/sentinux-test/colgado".to_string(),
            label: "NFS".to_string(),
            is_network: true,
        };
        // Simula una lectura anterior todavía bloqueada en el kernel
        let flag = busy_flag(&mount.path);
        flag.store(true, Ordering::SeqCst);
        let m = collect_mount(mount.clone(), Duration::from_millis(50)).await;
        assert!(!m.is_accessible);
        assert_eq!(m.status_text, STATUS_HUNG);
        // Cuando el hilo vuelve, el montaje se consulta otra vez
        flag.store(false, Ordering::SeqCst);
        let m = collect_mount(mount, Duration::from_millis(500)).await;
        assert_ne!(m.status_text, STATUS_HUNG);
        assert!(!flag.load(Ordering::SeqCst), "la guarda libera la bandera");
    }

    #[tokio::test]
    async fn mounts_are_reported_in_config_order() {
        let cfg = StorageConfig {
            mounts: vec![
                MountConfig {
                    path: "/sentinux-no-existe-a".into(),
                    label: "A".into(),
                    is_network: false,
                },
                MountConfig {
                    path: "/sentinux-no-existe-b".into(),
                    label: "B".into(),
                    is_network: true,
                },
            ],
            ..StorageConfig::default()
        };
        let out = DiskCollector::new(cfg).collect().await;
        let labels: Vec<&str> = out.iter().map(|d| d.label.as_str()).collect();
        assert_eq!(labels, ["A", "B"]);
        assert_eq!(out[0].status_text, "Desconectado");
        assert_eq!(out[1].status_text, "No montado / Inaccesible");
    }
}
