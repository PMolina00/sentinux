use crate::config::{DockerConfig, SystemConfig};
use crate::models::{CpuCoreInfo, SystemMetrics};
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};
use sysinfo::{
    Components, CpuRefreshKind, MemoryRefreshKind, ProcessRefreshKind, ProcessesToUpdate,
    RefreshKind, System,
};

type DockerStatus = (usize, usize, bool, Vec<crate::models::DockerContainerInfo>);

pub struct SystemCollector {
    _config: SystemConfig,
    docker_config: DockerConfig,
    sys: System,
    components: Components,
    // Docker se consulta cada `docker.update_interval_sec`, no en cada tick de sistema.
    docker_cache: Option<(Instant, DockerStatus)>,
    /// Decide en qué mediciones se refrescan los procesos (N1)
    proc_gate: TickGate,
    /// Último top de procesos calculado (se reutiliza entre refrescos)
    top_cache: Vec<crate::models::ProcessInfo>,
    exclude_self: bool,
    self_pid: u32,
}

/// Contador de mediciones: dispara en la primera y luego cada `every`.
#[derive(Debug, Clone)]
struct TickGate {
    every: u64,
    count: u64,
}

impl TickGate {
    fn new(every: u64) -> Self {
        Self {
            every: every.max(1),
            count: 0,
        }
    }

    /// Avanza una medición; true si en ésta toca refrescar.
    fn fire(&mut self) -> bool {
        let go = self.count == 0;
        self.count = (self.count + 1) % self.every;
        go
    }
}

/// Mediciones entre refrescos de procesos para los intervalos dados (redondeo arriba).
fn proc_every(sys_interval_sec: u64, proc_interval_sec: u64) -> u64 {
    proc_interval_sec.max(1).div_ceil(sys_interval_sec.max(1))
}

/// Procesos que muestra la tarjeta local.
const TOP_PROCESSES: usize = 4;

/// Los `n` procesos con más CPU, de mayor a menor, sin `skip_pid` si se indica.
/// Selecciona con `select_nth_unstable_by` (O(n)) sobre referencias y solo copia
/// el nombre de los elegidos, en vez de clonar y ordenar todos los procesos.
fn top_processes(sys: &System, n: usize, skip_pid: Option<u32>) -> Vec<crate::models::ProcessInfo> {
    let rows = sys
        .processes()
        .iter()
        .map(|(pid, p)| (pid.as_u32(), p.cpu_usage(), p.memory(), p));
    top_from_rows(rows.filter(|r| Some(r.0) != skip_pid), n, |p| {
        p.name().to_string_lossy().to_string()
    })
}

/// Parte pura de [`top_processes`]: filas `(pid, cpu, memoria, origen)`; el
/// nombre solo se resuelve para los elegidos.
fn top_from_rows<T>(
    rows: impl Iterator<Item = (u32, f32, u64, T)>,
    n: usize,
    name: impl Fn(&T) -> String,
) -> Vec<crate::models::ProcessInfo> {
    let mut procs: Vec<(u32, f32, u64, T)> = rows.collect();
    pick_top(&mut procs, n, |a, b| {
        b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal)
    });
    procs
        .iter()
        .map(|(pid, cpu, mem, src)| crate::models::ProcessInfo {
            pid: *pid,
            name: name(src),
            cpu_usage: *cpu,
            memory_bytes: *mem,
        })
        .collect()
}

/// Deja en `v` solo los `n` primeros según `cmp`, ya ordenados.
fn pick_top<T>(v: &mut Vec<T>, n: usize, cmp: impl Fn(&T, &T) -> std::cmp::Ordering) {
    if n == 0 {
        v.clear();
        return;
    }
    if v.len() > n {
        v.select_nth_unstable_by(n - 1, &cmp);
        v.truncate(n);
    }
    v.sort_by(&cmp);
}

/// Solo CPU y memoria por proceso: `everything()` además lee cmdline, environ,
/// exe, cwd y E/S de cada proceso en cada tick, lo que es caro en CPUs modestas.
fn process_refresh_kind() -> ProcessRefreshKind {
    ProcessRefreshKind::nothing().with_cpu().with_memory()
}

/// Prioridad de un sensor como temperatura de CPU (menor = mejor); None = descartar.
/// `label` es el nombre del chip/etiqueta o el `type` de la thermal_zone.
fn cpu_sensor_rank(label: &str) -> Option<u8> {
    let l = label.to_lowercase();
    if [
        "iwlwifi", "wifi", "bat", "nvme", "radeon", "amdgpu", "nouveau", "jc42",
    ]
    .iter()
    .any(|bad| l.contains(bad))
    {
        return None;
    }
    if l.contains("package id 0")
        || l.contains("tctl")
        || l.contains("tdie")
        || l.contains("x86_pkg_temp")
    {
        Some(0)
    } else if l.contains("cpu_thermal") || l.contains("cpu-thermal") || l.contains("soc_thermal") {
        Some(1)
    } else if l.contains("coretemp") || l.contains("k10temp") {
        Some(2)
    } else if l.contains("core") {
        Some(3)
    } else if l.contains("acpitz") {
        Some(4)
    } else {
        None
    }
}

/// Elige la temperatura de CPU entre `(etiqueta, grados)` por prioridad; a igual
/// prioridad gana el primero. Ignora lecturas no finitas o fuera de 0..150 C.
fn pick_cpu_temp(candidates: &[(String, f32)]) -> Option<f32> {
    candidates
        .iter()
        .filter(|(_, t)| t.is_finite() && *t > 0.0 && *t < 150.0)
        .filter_map(|(l, t)| cpu_sensor_rank(l).map(|r| (r, *t)))
        .min_by_key(|(r, _)| *r)
        .map(|(_, t)| t)
}

/// Bytes de caché en /proc/meminfo: `Cached` + `Buffers` + `SReclaimable`.
/// Se incluye SReclaimable (slab recuperable) porque `free` lo suma a buff/cache
/// y el kernel lo cuenta en MemAvailable. No se resta `Shmem`: coincide con la
/// columna buff/cache de `free`. Claves ausentes cuentan 0.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn parse_cached_bytes(meminfo: &str) -> u64 {
    let kb = |key: &str| -> u64 {
        meminfo
            .lines()
            .find_map(|l| l.strip_prefix(key)?.strip_prefix(':'))
            .and_then(|v| v.split_whitespace().next()?.parse::<u64>().ok())
            .unwrap_or(0)
    };
    (kb("Cached") + kb("Buffers") + kb("SReclaimable")) * 1024
}

#[cfg(target_os = "linux")]
fn read_cached_bytes() -> u64 {
    fs::read_to_string("/proc/meminfo").map_or(0, |t| parse_cached_bytes(&t))
}

#[cfg(not(target_os = "linux"))]
fn read_cached_bytes() -> u64 {
    0
}

impl SystemCollector {
    pub fn new(config: SystemConfig, docker_config: DockerConfig) -> Self {
        let refresh_kind = RefreshKind::nothing()
            .with_cpu(CpuRefreshKind::everything())
            .with_memory(MemoryRefreshKind::everything())
            .with_processes(process_refresh_kind());

        let mut sys = System::new_with_specifics(refresh_kind);
        sys.refresh_cpu_all();
        sys.refresh_memory();
        sys.refresh_processes_specifics(ProcessesToUpdate::All, true, process_refresh_kind());

        let components = Components::new_with_refreshed_list();

        let proc_gate = TickGate::new(proc_every(
            config.update_interval_sec,
            config.processes_interval_sec,
        ));
        let exclude_self = config.exclude_self_from_top;
        Self {
            _config: config,
            docker_config,
            sys,
            components,
            docker_cache: None,
            proc_gate,
            top_cache: Vec::new(),
            exclude_self,
            self_pid: std::process::id(),
        }
    }

    pub fn collect(&mut self) -> SystemMetrics {
        self.sys.refresh_cpu_usage();
        self.sys.refresh_memory();
        // Procesos: caro, solo cada `processes_interval_sec`; el top se reutiliza
        if self.proc_gate.fire() {
            self.sys.refresh_processes_specifics(
                ProcessesToUpdate::All,
                true,
                process_refresh_kind(),
            );
            let skip = self.exclude_self.then_some(self.self_pid);
            self.top_cache = top_processes(&self.sys, TOP_PROCESSES, skip);
        }
        self.components.refresh(true);

        let hostname = System::host_name().unwrap_or_else(|| "server".to_string());
        let os_name = System::name().unwrap_or_else(|| "Ubuntu Server".to_string());
        let kernel_version = System::kernel_version().unwrap_or_else(|| "Linux".to_string());
        let uptime_seconds = System::uptime();

        // CPU
        let cpu_global_usage = self.sys.global_cpu_usage();
        let cpu_cores: Vec<CpuCoreInfo> = self
            .sys
            .cpus()
            .iter()
            .map(|c| CpuCoreInfo {
                name: c.name().to_string(),
                usage_percent: c.cpu_usage(),
                frequency_mhz: c.frequency(),
            })
            .collect();

        // Carga promedio (Load Average)
        let load = System::load_average();

        // Temperatura CPU
        let cpu_temp_celsius = self.read_cpu_temperature();

        // Memoria RAM
        let ram_total_bytes = self.sys.total_memory();
        let ram_used_bytes = self.sys.used_memory();
        let ram_available_bytes = self.sys.available_memory();
        let ram_cached_bytes = read_cached_bytes();
        let ram_used_percent = if ram_total_bytes > 0 {
            (ram_used_bytes as f32 / ram_total_bytes as f32) * 100.0
        } else {
            0.0
        };

        // Swap
        let swap_total_bytes = self.sys.total_swap();
        let swap_used_bytes = self.sys.used_swap();
        let swap_used_percent = if swap_total_bytes > 0 {
            (swap_used_bytes as f32 / swap_total_bytes as f32) * 100.0
        } else {
            0.0
        };

        // Docker
        let (docker_running, docker_stopped, docker_active, docker_containers) =
            self.cached_docker_status();

        // Top Procesos Activos (ordenados por % CPU)
        let top_processes = self.top_cache.clone();

        SystemMetrics {
            hostname,
            os_name,
            kernel_version,
            uptime_seconds,
            cpu_global_usage,
            cpu_cores,
            cpu_temp_celsius,
            load_avg_one: load.one,
            load_avg_five: load.five,
            load_avg_fifteen: load.fifteen,
            ram_total_bytes,
            ram_used_bytes,
            ram_available_bytes,
            ram_cached_bytes,
            ram_used_percent,
            swap_total_bytes,
            swap_used_bytes,
            swap_used_percent,
            docker_running_count: docker_running,
            docker_stopped_count: docker_stopped,
            docker_active,
            docker_containers,
            top_processes,
        }
    }

    fn read_cpu_temperature(&self) -> Option<f32> {
        // 1. sysinfo::Components (hwmon): la etiqueta incluye el nombre del chip.
        let comps: Vec<(String, f32)> = self
            .components
            .iter()
            .filter_map(|c| Some((c.label().to_string(), c.temperature()?)))
            .collect();
        if let Some(t) = pick_cpu_temp(&comps) {
            return Some(t);
        }

        // 2. /sys/class/thermal/thermal_zoneN (ordenadas por número) con su `type`.
        let mut zones: Vec<(u32, String, f32)> = Vec::new();
        if let Ok(entries) = fs::read_dir("/sys/class/thermal") {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                let Some(n) = name
                    .strip_prefix("thermal_zone")
                    .and_then(|n| n.parse::<u32>().ok())
                else {
                    continue;
                };
                let path = entry.path();
                let kind = fs::read_to_string(path.join("type")).unwrap_or_default();
                let raw = fs::read_to_string(path.join("temp"))
                    .ok()
                    .and_then(|c| c.trim().parse::<f32>().ok());
                if let Some(raw) = raw {
                    zones.push((n, kind.trim().to_string(), raw / 1000.0));
                }
            }
        }
        zones.sort_by_key(|z| z.0);
        let zones: Vec<(String, f32)> = zones.into_iter().map(|(_, k, t)| (k, t)).collect();
        pick_cpu_temp(&zones)
    }

    fn cached_docker_status(&mut self) -> DockerStatus {
        let interval = Duration::from_secs(self.docker_config.update_interval_sec.max(1));
        if let Some((at, status)) = &self.docker_cache {
            if at.elapsed() < interval {
                return status.clone();
            }
        }
        let status = self.read_docker_status();
        self.docker_cache = Some((Instant::now(), status.clone()));
        status
    }

    fn read_docker_status(&self) -> DockerStatus {
        if !self.docker_config.enabled {
            return (0, 0, false, Vec::new());
        }

        let socket = Path::new(&self.docker_config.socket_path);
        let docker_active = socket.exists();
        let mut running = 0usize;

        if docker_active {
            // 1. API de Docker directo por el socket, con plazo total y tope de
            //    tamaño. Ya no hay respaldo con `docker ps`: usaba el mismo socket
            //    (si este falla por permisos, el CLI también) y corría sin timeout.
            if let Some((list, run, stopped)) = query_docker_socket(socket) {
                return (run, stopped, docker_active, list);
            }

            // 2. Sin acceso al socket: se cuentan los shims de containerd
            //    (solo el número, sin nombres)
            running = self
                .sys
                .processes()
                .values()
                .filter(|p| p.name().to_string_lossy().contains("containerd-shim"))
                .count();
        }

        (running, 0, docker_active, Vec::new())
    }
}

/// Plazo total de una consulta al socket de Docker (conexión + respuesta).
#[cfg(unix)]
const DOCKER_DEADLINE: Duration = Duration::from_secs(3);
/// Tope de la respuesta de `/containers/json` (cientos de contenedores entran de sobra).
#[cfg(unix)]
const DOCKER_MAX_BYTES: usize = 4 * 1024 * 1024;

/// `GET /containers/json?all=1` contra el socket de Docker (equivale a `docker ps -a`).
/// Devuelve (lista de activos, nº activos, nº detenidos).
/// Devuelve None ante cualquier fallo, plazo vencido o respuesta demasiado grande.
/// Es bloqueante: se llama desde el colector de sistema, que corre en `spawn_blocking`.
#[cfg(unix)]
fn query_docker_socket(
    socket: &Path,
) -> Option<(Vec<crate::models::DockerContainerInfo>, usize, usize)> {
    use std::io::Write;
    use std::os::unix::net::UnixStream;

    let deadline = Instant::now() + DOCKER_DEADLINE;
    let mut stream = UnixStream::connect(socket).ok()?;
    let timeout = Some(Duration::from_secs(1));
    stream.set_read_timeout(timeout).ok()?;
    stream.set_write_timeout(timeout).ok()?;
    // HTTP/1.0: el demonio responde sin chunked y cierra la conexión al terminar.
    stream
        .write_all(b"GET /containers/json?all=1 HTTP/1.0\r\nHost: docker\r\n\r\n")
        .ok()?;
    let raw = read_limited(&mut stream, deadline, DOCKER_MAX_BYTES)?;

    let text = String::from_utf8_lossy(&raw);
    let (head, body) = text.split_once("\r\n\r\n")?;
    if !head.lines().next()?.contains(" 200 ") {
        return None;
    }
    parse_docker_list(body)
}

/// Lee hasta EOF contra un plazo total y un tope de bytes. read_to_end con
/// timeout por lectura no acota el total (un demonio que gotea bytes lo
/// extendería): se lee por partes. None si vence el plazo, se pasa del tope o
/// hay un error de lectura.
#[cfg(unix)]
fn read_limited<R: std::io::Read>(r: &mut R, deadline: Instant, max: usize) -> Option<Vec<u8>> {
    let mut raw = Vec::new();
    let mut chunk = [0u8; 16 * 1024];
    loop {
        if Instant::now() >= deadline {
            return None;
        }
        match r.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                raw.extend_from_slice(&chunk[..n]);
                if raw.len() > max {
                    return None;
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return None,
        }
    }
    Some(raw)
}

/// Separa la lista de `/containers/json?all=1`: solo los `State` running o
/// restarting (siguen activos) van a la lista; el resto cuenta como detenido.
#[cfg_attr(not(unix), allow(dead_code))]
fn parse_docker_list(
    body: &str,
) -> Option<(Vec<crate::models::DockerContainerInfo>, usize, usize)> {
    let items: Vec<serde_json::Value> = serde_json::from_str(body).ok()?;
    let mut stopped = 0;
    let mut list = Vec::new();
    for c in &items {
        let state = c["State"].as_str().unwrap_or("").to_lowercase();
        if state != "running" && state != "restarting" {
            stopped += 1;
            continue;
        }
        let name = c["Names"][0]
            .as_str()
            .unwrap_or("")
            .trim_start_matches('/')
            .to_string();
        let status = c["Status"].as_str().unwrap_or("").to_string();
        let project = c["Labels"]["com.docker.compose.project"]
            .as_str()
            .unwrap_or("")
            .to_string();
        let status_lower = status.to_lowercase();
        let is_healthy = !status_lower.contains("unhealthy")
            && !status_lower.contains("restarting")
            && !status_lower.contains("dead");
        list.push(crate::models::DockerContainerInfo {
            name,
            compose_project: project,
            status,
            is_healthy,
        });
    }
    let running = list.len();
    Some((list, running, stopped))
}

#[cfg(not(unix))]
fn query_docker_socket(
    _socket: &Path,
) -> Option<(Vec<crate::models::DockerContainerInfo>, usize, usize)> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pick_top_keeps_the_n_largest_sorted() {
        let desc = |a: &f32, b: &f32| b.partial_cmp(a).unwrap();
        let mut v = vec![3.0, 9.0, 1.0, 7.0, 5.0, 8.0, 0.5];
        pick_top(&mut v, 4, desc);
        assert_eq!(v, vec![9.0, 8.0, 7.0, 5.0]);
        let mut short = vec![1.0, 2.0];
        pick_top(&mut short, 4, desc);
        assert_eq!(short, vec![2.0, 1.0]);
        let mut none: Vec<f32> = vec![1.0];
        pick_top(&mut none, 0, desc);
        assert!(none.is_empty());
    }

    #[test]
    fn tick_gate_fires_first_then_every_n() {
        let mut g = TickGate::new(3);
        let v: Vec<bool> = (0..7).map(|_| g.fire()).collect();
        assert_eq!(v, [true, false, false, true, false, false, true]);
        let mut every = TickGate::new(0);
        assert!((0..4).all(|_| every.fire()));
        assert_eq!(proc_every(1, 3), 3);
        assert_eq!(proc_every(2, 5), 3);
        assert_eq!(proc_every(5, 3), 1);
        assert_eq!(proc_every(0, 0), 1);
    }

    #[test]
    fn top_from_many_synthetic_rows_is_sorted_and_resolves_only_winners() {
        use std::cell::Cell;
        let calls = Cell::new(0);
        let rows = (0..20_000u32).map(|i| (i, ((i * 7919) % 10_007) as f32 / 100.0, i as u64, i));
        let top = top_from_rows(rows, 4, |i| {
            calls.set(calls.get() + 1);
            format!("p{i}")
        });
        assert_eq!(top.len(), 4);
        assert_eq!(calls.get(), 4);
        assert!(top.windows(2).all(|w| w[0].cpu_usage >= w[1].cpu_usage));
        assert!(top[0].cpu_usage > 99.0);
        let nan = [(1, f32::NAN, 0, 1u32), (2, 5.0, 0, 2)].into_iter();
        assert_eq!(
            top_from_rows(nan, 4, std::string::ToString::to_string).len(),
            2
        );
    }

    #[test]
    fn process_refresh_is_skipped_between_gates_and_self_excluded() {
        let mut c = SystemCollector::new(
            SystemConfig {
                update_interval_sec: 1,
                processes_interval_sec: 3,
                ..SystemConfig::default()
            },
            DockerConfig::default(),
        );
        let first = c.collect().top_processes;
        let second = c.collect().top_processes;
        assert_eq!(first.len(), second.len());
        assert!(first.iter().zip(&second).all(|(a, b)| a.pid == b.pid));
        assert!(!first.iter().any(|p| p.pid == std::process::id()));
    }

    #[test]
    fn top_processes_returns_at_most_four_sorted() {
        let mut c = SystemCollector::new(SystemConfig::default(), DockerConfig::default());
        let m = c.collect();
        assert!(m.top_processes.len() <= TOP_PROCESSES);
        let cpus: Vec<f32> = m.top_processes.iter().map(|p| p.cpu_usage).collect();
        assert!(cpus.windows(2).all(|w| w[0] >= w[1]), "{cpus:?}");
    }

    #[test]
    fn parses_cached_from_meminfo() {
        let t = "MemTotal: 3565848 kB\nBuffers: 180776 kB\nCached: 1883836 kB\nSwapCached: 5 kB\nSReclaimable: 96668 kB\n";
        assert_eq!(parse_cached_bytes(t), (180776 + 1883836 + 96668) * 1024);
        assert_eq!(parse_cached_bytes(""), 0);
    }

    fn c(l: &str, t: f32) -> (String, f32) {
        (l.to_string(), t)
    }

    #[test]
    fn cpu_temp_prefers_package_over_wifi_battery_and_acpi() {
        let v = [
            c("iwlwifi_1 temp1", 80.0),
            c("BAT0 temp1", 30.0),
            c("acpitz temp1", 40.0),
            c("coretemp Core 0", 50.0),
            c("coretemp Package id 0", 55.0),
        ];
        assert_eq!(pick_cpu_temp(&v), Some(55.0));
        assert_eq!(
            pick_cpu_temp(&[c("k10temp Tctl", 61.0), c("acpitz", 40.0)]),
            Some(61.0)
        );
        assert_eq!(
            pick_cpu_temp(&[c("acpitz", 40.0), c("x86_pkg_temp", 52.0)]),
            Some(52.0)
        );
        assert_eq!(pick_cpu_temp(&[c("acpitz", 40.0)]), Some(40.0));
        assert_eq!(
            pick_cpu_temp(&[c("cpu-thermal", 47.0), c("acpitz", 40.0)]),
            Some(47.0)
        );
        assert_eq!(
            pick_cpu_temp(&[c("nvme Composite", 40.0), c("iwlwifi", 50.0)]),
            None
        );
        assert_eq!(pick_cpu_temp(&[c("coretemp Package id 0", f32::NAN)]), None);
    }

    #[test]
    fn docker_all_counts_running_and_stopped() {
        let body = r#"[
          {"Names":["/web"],"State":"running","Status":"Up 2 hours","Labels":{"com.docker.compose.project":"app"}},
          {"Names":["/db"],"State":"exited","Status":"Exited (0) 1 hour ago","Labels":{}},
          {"Names":["/old"],"State":"created","Status":"Created","Labels":{}},
          {"Names":["/bad"],"State":"running","Status":"Up 1 minute (unhealthy)","Labels":{}}
        ]"#;
        let (list, run, stopped) = parse_docker_list(body).unwrap();
        assert_eq!((run, stopped), (2, 2));
        assert_eq!(list[0].name, "web");
        assert_eq!(list[0].compose_project, "app");
        assert!(!list[1].is_healthy);
        assert!(parse_docker_list("no json").is_none());
    }

    #[cfg(unix)]
    struct Drip {
        data: Vec<u8>,
        pos: usize,
        delay: Duration,
    }

    #[cfg(unix)]
    impl std::io::Read for Drip {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            std::thread::sleep(self.delay);
            if self.pos >= self.data.len() {
                return Ok(0);
            }
            buf[0] = self.data[self.pos];
            self.pos += 1;
            Ok(1)
        }
    }

    #[cfg(unix)]
    #[test]
    fn read_limited_assembles_byte_by_byte_reads() {
        let body = b"HTTP/1.0 200 OK\r\n\r\n[]".to_vec();
        let mut r = Drip {
            data: body.clone(),
            pos: 0,
            delay: Duration::ZERO,
        };
        let far = Instant::now() + Duration::from_secs(30);
        assert_eq!(read_limited(&mut r, far, 1024), Some(body));
    }

    #[cfg(unix)]
    #[test]
    fn read_limited_gives_up_on_slow_or_oversized_daemons() {
        let mut slow = Drip {
            data: vec![b'x'; 1000],
            pos: 0,
            delay: Duration::from_millis(20),
        };
        let t = Instant::now();
        let dl = Instant::now() + Duration::from_millis(100);
        assert!(read_limited(&mut slow, dl, 4096).is_none());
        assert!(t.elapsed() < Duration::from_secs(2));
        let mut big = Drip {
            data: vec![b'x'; 100],
            pos: 0,
            delay: Duration::ZERO,
        };
        let dl = Instant::now() + Duration::from_secs(5);
        assert!(read_limited(&mut big, dl, 10).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn query_docker_socket_works_with_a_dripping_unix_server() {
        use std::io::{Read, Write};
        let dir = std::env::temp_dir().join(format!("sx-dock-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let sock = dir.join("d.sock");
        let _ = std::fs::remove_file(&sock);
        let l = std::os::unix::net::UnixListener::bind(&sock).unwrap();
        let h = std::thread::spawn(move || {
            let (mut c, _) = l.accept().unwrap();
            let mut b = [0u8; 256];
            let _ = c.read(&mut b);
            let resp = "HTTP/1.0 200 OK\r\n\r\n[{\"Names\":[\"/web\"],\"State\":\"running\",\"Status\":\"Up\",\"Labels\":{}}]";
            for byte in resp.bytes() {
                c.write_all(&[byte]).unwrap();
                c.flush().unwrap();
            }
        });
        let (list, run, stopped) = query_docker_socket(&sock).unwrap();
        h.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!((run, stopped, list[0].name.as_str()), (1, 0, "web"));
    }
}
