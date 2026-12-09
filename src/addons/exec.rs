//! Ejecución acotada de addons.
//!
//! Para todos (también los legados):
//! - `env_clear()` + lista blanca (ver [`BASE_ENV`]) + `env:` del manifiesto +
//!   `SENTINUX_API`, `SENTINUX_ADDON_ID`, `SENTINUX_STATE_DIR`;
//! - stdin nulo, `current_dir` = carpeta del addon;
//! - stdout acotado a `max_output_bytes` (se lee por partes y se corta: pasarse
//!   es un error y mata al addon), stderr acotado a 4 KiB;
//! - timeout por addon; al vencer se mata **el grupo de procesos** entero
//!   (unix: el hijo va en su propio grupo con `process_group(0)`), y además
//!   `kill_on_drop(true)` por si la tarea se cancela;
//! - semáforo de concurrencia (`addons.max_concurrency`);
//! - `addons.run_as` (unix): uid/gid del usuario indicado, con sus grupos
//!   suplementarios (`video`, `render`... para DRM); el `run_as` de la
//!   activación de un addon prevalece sobre el global;
//! - límites de recursos (unix, solo datos): `RLIMIT_AS` y `RLIMIT_NPROC`
//!   (`max_memory_mb`, `max_procs`), aplicados en el hijo antes del `exec`;
//! - `SENTINUX_CONFIG_DIR` (carpeta de la que cuelga `addons.enabled.d`,
//!   normalmente `/etc/sentinux`) para la configuración persistente del addon.

use super::{limits, AddonSpec};
use crate::config::AddonsConfig;
use crate::models::AddonPayload;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;
use tokio::sync::Semaphore;

/// Variables que se heredan del proceso (si existen). HOME no está: a un addon
/// de datos se le da `HOME=$SENTINUX_STATE_DIR` para que no lea los dotfiles
/// del usuario del kiosk (p. ej. `~/.netrc` con credenciales, que curl usaría
/// sin que nadie lo pida) ni escriba cachés en /root.
pub const BASE_ENV: &[&str] = &[
    "PATH",
    "LANG",
    "LANGUAGE",
    "LC_ALL",
    "LC_CTYPE",
    "LC_MESSAGES",
    "LC_NUMERIC",
    "LC_TIME",
    "TZ",
];

/// Además, para las vistas (usan la terminal y suelen necesitar el HOME real).
pub const VIEW_ENV: &[&str] = &["TERM", "COLORTERM", "NO_COLOR", "HOME", "USER", "LOGNAME"];

/// Windows (solo desarrollo/tests): sin esto ni `cmd.exe` arranca.
#[cfg(windows)]
const OS_ENV: &[&str] = &["SYSTEMROOT", "WINDIR", "COMSPEC", "PATHEXT", "TEMP", "TMP"];
#[cfg(not(windows))]
const OS_ENV: &[&str] = &[];

/// PATH que reciben los addons si el kiosk arrancó sin PATH (kmscon lanza kiosk.sh así).
/// `discover::bin_in_path` usa el mismo valor para comprobar `requires.bins`.
pub(crate) const DEFAULT_PATH: &str =
    "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin";

#[derive(Debug, Clone, PartialEq, Eq)]
enum RunAs {
    /// Como el proceso (lo de siempre)
    Same,
    #[cfg_attr(not(unix), allow(dead_code))]
    User {
        uid: u32,
        gid: u32,
        /// Grupos del usuario (incluye el primario): se conservan al bajar privilegios
        groups: Vec<u32>,
    },
    /// El usuario pedido no existe: no se ejecuta nada
    Missing(String),
}

/// Entorno de ejecución compartido por todos los addons de un colector.
#[derive(Debug, Clone)]
pub struct ExecEnv {
    pub semaphore: Arc<Semaphore>,
    run_as: RunAs,
    state_root: PathBuf,
    config_dir: PathBuf,
}

/// Usuario efectivo de un addon: el de su activación si lo hay; si no, el global.
fn pick_run_as(global: &RunAs, per_addon: Option<&str>, lookup: &dyn Fn(&str) -> RunAs) -> RunAs {
    match per_addon.map(str::trim).filter(|u| !u.is_empty()) {
        Some(name) => lookup(name),
        None => global.clone(),
    }
}

fn owner_of(r: &RunAs) -> Option<(u32, u32)> {
    match r {
        RunAs::User { uid, gid, .. } => Some((*uid, *gid)),
        _ => None,
    }
}

/// `/etc/sentinux` salvo que `enabled_dir` cuelgue de otra carpeta.
fn config_dir_of(cfg: &AddonsConfig) -> PathBuf {
    Path::new(&cfg.enabled_dir)
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map_or_else(|| PathBuf::from("/etc/sentinux"), Path::to_path_buf)
}

impl ExecEnv {
    pub fn new(cfg: &AddonsConfig) -> Self {
        let run_as = match cfg.run_as.as_deref().map(str::trim) {
            None | Some("") => RunAs::Same,
            Some(name) => lookup_user(name),
        };
        let permits = cfg
            .max_concurrency
            .clamp(limits::MIN_CONCURRENCY, limits::MAX_CONCURRENCY);
        Self {
            semaphore: Arc::new(Semaphore::new(permits)),
            run_as,
            state_root: default_state_root(),
            config_dir: config_dir_of(cfg),
        }
    }

    /// Carpeta de configuración persistente (`SENTINUX_CONFIG_DIR`).
    pub fn config_dir(&self) -> &Path {
        &self.config_dir
    }

    /// Usuario con el que correrá este addon (su `run_as` o el global).
    fn effective_run_as(&self, spec: &AddonSpec) -> RunAs {
        pick_run_as(&self.run_as, spec.run.run_as.as_deref(), &lookup_user)
    }

    /// Error de configuración que impide ejecutar cualquier addon.
    pub fn config_error(&self) -> Option<&str> {
        match &self.run_as {
            RunAs::Missing(e) => Some(e),
            _ => None,
        }
    }

    /// `/run/sentinux/addons/<id>` (0700, del usuario `run_as` global si hay); si
    /// no se puede, `<temp>/sentinux-addons-<uid>/<id>`; si tampoco, ninguno.
    pub fn state_dir(&self, id: &str) -> Option<PathBuf> {
        self.state_dir_for(id, owner_of(&self.run_as))
    }

    fn state_dir_for(&self, id: &str, owner: Option<(u32, u32)>) -> Option<PathBuf> {
        // El id se usa como nombre de carpeta: nunca una ruta (se hace chown/chmod sobre ella)
        if !crate::addons::id_is_single_component(id) {
            return None;
        }
        let p = self.state_root.join(id);
        if prepare_dir(&p, owner) {
            return Some(p);
        }
        let base = std::env::temp_dir().join(format!("sentinux-addons-{}", euid()));
        let p = base.join(id);
        (prepare_dir(&base, None) && prepare_dir(&p, owner)).then_some(p)
    }

    /// Entorno del hijo: lista blanca + `env:` del addon + variables del núcleo.
    pub fn environment(
        &self,
        spec: &AddonSpec,
        view: bool,
        state: Option<&Path>,
    ) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        let mut set = |k: &str, v: String| {
            out.retain(|(n, _)| n != k);
            out.push((k.to_string(), v));
        };
        let names = BASE_ENV
            .iter()
            .chain(OS_ENV)
            .chain(if view { VIEW_ENV } else { &[] });
        for name in names {
            if let Ok(v) = std::env::var(name) {
                set(name, v);
            }
        }
        if cfg!(unix) && std::env::var_os("PATH").is_none() {
            set("PATH", DEFAULT_PATH.to_string());
        }
        // HOME: datos → carpeta de estado; vista → el real salvo con run_as
        if let Some(s) = state {
            if !view || owner_of(&self.effective_run_as(spec)).is_some() {
                set("HOME", s.display().to_string());
            }
        }
        for (name, value) in &spec.env {
            match value {
                Some(v) => set(name, v.clone()),
                None => {
                    if let Ok(v) = std::env::var(name) {
                        set(name, v);
                    }
                }
            }
        }
        set("SENTINUX_API", spec.api.to_string());
        set("SENTINUX_ADDON_ID", spec.id.clone());
        set("SENTINUX_CONFIG_DIR", self.config_dir.display().to_string());
        if let Some(s) = state {
            set("SENTINUX_STATE_DIR", s.display().to_string());
        }
        out
    }

    /// Comando del addon con el entorno, la carpeta y el usuario ya aplicados.
    /// `view`: hereda la TTY (stdio heredado) y NO crea grupo de procesos propio
    /// (un grupo en segundo plano recibiría SIGTTIN al leer la terminal).
    pub fn command(&self, spec: &AddonSpec, view: bool) -> Result<Command, String> {
        if let Some(e) = self.config_error() {
            return Err(e.to_string());
        }
        let Some(program) = spec.argv.first().filter(|p| !p.is_empty()) else {
            return Err("comando vacío".into());
        };
        let run_as = self.effective_run_as(spec);
        if let RunAs::Missing(e) = &run_as {
            return Err(e.clone());
        }
        let state = self.state_dir_for(&spec.id, owner_of(&run_as));
        let mut cmd = Command::new(program);
        cmd.args(&spec.argv[1..])
            .env_clear()
            .envs(self.environment(spec, view, state.as_deref()))
            .kill_on_drop(true);
        if let Some(dir) = spec.cwd.as_ref().filter(|d| d.is_dir()) {
            cmd.current_dir(dir);
        }
        if view {
            cmd.stdin(Stdio::inherit())
                .stdout(Stdio::inherit())
                .stderr(Stdio::inherit());
        } else {
            cmd.stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
        }
        // Grupo propio también para las vistas: al vencer `max_session_sec` se
        // mata el grupo entero. El grupo pasa a primer plano de la TTY en el
        // hijo (ver `ChildSetup`) y el núcleo la recupera al terminar.
        #[cfg(unix)]
        cmd.process_group(0);
        #[cfg(unix)]
        {
            let setup = ChildSetup::new(&run_as, spec, view);
            if setup.needed() {
                // SAFETY: el cierre solo hace llamadas async-signal-safe
                // (setgroups, setgid, setuid, setrlimit, tcsetpgrp...); los
                // grupos se calculan aquí, en el padre, no en el hijo.
                unsafe {
                    cmd.pre_exec(move || setup.apply());
                }
            }
        }
        #[cfg(not(unix))]
        let _ = (run_as, view);
        Ok(cmd)
    }
}

/// Pone un límite (blando = duro: el hijo no puede subirlo).
#[cfg(unix)]
macro_rules! limit {
    ($res:expr, $v:expr) => {{
        let rl = libc::rlimit {
            rlim_cur: $v as libc::rlim_t,
            rlim_max: $v as libc::rlim_t,
        };
        if libc::setrlimit($res, &rl) != 0 {
            return Err(Error::last_os_error());
        }
    }};
}

/// Lo que el hijo hace entre `fork` y `exec` (todo precalculado en el padre).
#[cfg(unix)]
struct ChildSetup {
    user: Option<(u32, u32, Vec<u32>)>,
    mem_bytes: Option<u64>,
    procs: Option<u64>,
    /// Vista: pasar a ser el grupo en primer plano de la terminal
    foreground: bool,
}

#[cfg(unix)]
impl ChildSetup {
    fn new(run_as: &RunAs, spec: &AddonSpec, view: bool) -> Self {
        let data = !view;
        Self {
            user: match run_as {
                RunAs::User { uid, gid, groups } => Some((*uid, *gid, groups.clone())),
                _ => None,
            },
            mem_bytes: spec
                .run
                .max_memory_mb
                .filter(|_| data)
                .map(|mb| mb.saturating_mul(1024 * 1024)),
            procs: spec.run.max_procs.filter(|_| data),
            foreground: view,
        }
    }

    fn needed(&self) -> bool {
        self.user.is_some() || self.mem_bytes.is_some() || self.procs.is_some() || self.foreground
    }

    fn apply(&self) -> std::io::Result<()> {
        use std::io::Error;
        // SAFETY: solo syscalls async-signal-safe sobre datos ya reservados
        unsafe {
            if self.foreground {
                take_foreground(libc::getpid());
            }
            if let Some((uid, gid, groups)) = &self.user {
                // Solo root puede cambiar de grupos/usuario; si el agente ya
                // corre como ese usuario no hay nada que bajar
                if libc::geteuid() == 0 {
                    // Conserva los grupos suplementarios del usuario (video,
                    // render...): sin ellos un addon de vista no abre /dev/dri
                    if libc::setgroups(groups.len() as _, groups.as_ptr()) != 0 {
                        return Err(Error::last_os_error());
                    }
                    if libc::setgid(*gid) != 0 || libc::setuid(*uid) != 0 {
                        return Err(Error::last_os_error());
                    }
                    // Comprobación: ya no se puede volver a root
                    if *uid != 0 && libc::setuid(0) == 0 {
                        return Err(Error::from_raw_os_error(libc::EPERM));
                    }
                } else if libc::geteuid() != *uid {
                    // Sin root no se puede cambiar de usuario: mejor no ejecutar el addon
                    // que ejecutarlo con otra identidad que la configurada en run_as
                    return Err(Error::from_raw_os_error(libc::EPERM));
                }
            }
            if let Some(b) = self.mem_bytes {
                limit!(libc::RLIMIT_AS, b);
            }
            if let Some(n) = self.procs {
                limit!(libc::RLIMIT_NPROC, n);
            }
        }
        Ok(())
    }
}

/// Hace de `pgid` el grupo en primer plano de la terminal de stdin (si hay).
/// SIGTTOU se ignora un momento: desde un grupo en segundo plano `tcsetpgrp`
/// lo dispararía. Async-signal-safe (se llama entre `fork` y `exec`).
#[cfg(unix)]
unsafe fn take_foreground(pgid: i32) {
    if libc::isatty(0) == 1 {
        let old = libc::signal(libc::SIGTTOU, libc::SIG_IGN);
        libc::tcsetpgrp(0, pgid);
        libc::signal(libc::SIGTTOU, old);
    }
}

/// El proceso actual recupera la terminal tras una vista (que tenía su propio
/// grupo en primer plano). Sin esto, leer el teclado pararía al kiosk (SIGTTIN).
#[cfg(unix)]
pub(crate) fn reclaim_foreground() {
    // SAFETY: getpgrp no falla; take_foreground solo usa syscalls simples
    unsafe {
        take_foreground(libc::getpgrp());
    }
}

#[cfg(not(unix))]
pub(crate) fn reclaim_foreground() {}

pub(crate) const SIGTERM: i32 = 15;
pub(crate) const SIGKILL: i32 = 9;

/// Señal a todo el grupo de procesos cuyo líder es `pid` (el hijo se lanzó con
/// `process_group(0)`, así que pgid == pid).
#[cfg(unix)]
pub(crate) fn kill_group(pid: u32, sig: i32) {
    if let Ok(pid) = i32::try_from(pid) {
        if pid > 1 {
            // SAFETY: kill(2) con un pgid propio
            unsafe {
                libc::kill(-pid, sig);
            }
        }
    }
}

#[cfg(not(unix))]
pub(crate) fn kill_group(_pid: u32, _sig: i32) {}

#[cfg(unix)]
fn default_state_root() -> PathBuf {
    PathBuf::from("/run/sentinux/addons")
}

#[cfg(not(unix))]
fn default_state_root() -> PathBuf {
    std::env::temp_dir().join("sentinux-addons")
}

#[cfg(unix)]
fn euid() -> u32 {
    // SAFETY: geteuid no tiene precondiciones
    unsafe { libc::geteuid() }
}

#[cfg(not(unix))]
fn euid() -> u32 {
    0
}

/// Crea la carpeta si falta y comprueba que sea una carpeta real (no un
/// enlace), privada (0700) y de alguien de confianza.
fn prepare_dir(p: &Path, owner: Option<(u32, u32)>) -> bool {
    let _ = std::fs::create_dir_all(p);
    let Ok(md) = std::fs::symlink_metadata(p) else {
        return false;
    };
    if !md.is_dir() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        if let Some((uid, gid)) = owner {
            if md.uid() != uid && std::os::unix::fs::chown(p, Some(uid), Some(gid)).is_err() {
                return false;
            }
        }
        let Ok(md) = std::fs::symlink_metadata(p) else {
            return false;
        };
        let ok_owner = md.uid() == euid() || owner.is_some_and(|(u, _)| u == md.uid());
        if !ok_owner {
            return false;
        }
        if md.mode() & 0o077 != 0
            && std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o700)).is_err()
        {
            return false;
        }
    }
    #[cfg(not(unix))]
    let _ = owner;
    true
}

#[cfg(unix)]
fn lookup_user(name: &str) -> RunAs {
    let missing = || {
        RunAs::Missing(format!(
            "addons.run_as: el usuario '{name}' no existe en este host              (créalo con: useradd --system --no-create-home --shell /usr/sbin/nologin {name})"
        ))
    };
    let Ok(cname) = std::ffi::CString::new(name) else {
        return missing();
    };
    // SAFETY: getpwnam_r con buffer propio; `pwd` solo se lee si result != NULL
    let (uid, gid) = unsafe {
        let mut pwd: libc::passwd = std::mem::zeroed();
        let mut buf = vec![0 as libc::c_char; 16 * 1024];
        let mut result: *mut libc::passwd = std::ptr::null_mut();
        let rc = libc::getpwnam_r(
            cname.as_ptr(),
            &mut pwd,
            buf.as_mut_ptr(),
            buf.len(),
            &mut result,
        );
        if rc != 0 || result.is_null() {
            return missing();
        }
        (pwd.pw_uid, pwd.pw_gid)
    };
    RunAs::User {
        uid,
        gid,
        groups: user_groups(&cname, gid),
    }
}

/// Grupos del usuario (el primario incluido), como `initgroups`.
#[cfg(target_os = "linux")]
fn user_groups(name: &std::ffi::CStr, gid: u32) -> Vec<u32> {
    let mut n: libc::c_int = 32;
    for _ in 0..4 {
        let mut buf: Vec<libc::gid_t> = vec![0; n as usize];
        // SAFETY: buf tiene `n` huecos; getgrouplist actualiza `n` con los necesarios
        let rc = unsafe { libc::getgrouplist(name.as_ptr(), gid, buf.as_mut_ptr(), &mut n) };
        if rc >= 0 {
            buf.truncate(n.max(0) as usize);
            return buf;
        }
        n = n.max(1).saturating_mul(2);
    }
    vec![gid]
}

#[cfg(all(unix, not(target_os = "linux")))]
fn user_groups(_name: &std::ffi::CStr, gid: u32) -> Vec<u32> {
    vec![gid]
}

#[cfg(not(unix))]
fn lookup_user(name: &str) -> RunAs {
    RunAs::Missing(format!("addons.run_as ('{name}') solo funciona en Linux"))
}

/// Mata el grupo de procesos del hijo al soltarse, salvo que se desarme.
/// Se suelta ANTES que el `Child`: así el pid del líder sigue sin cosechar y
/// el id de grupo no puede haberse reutilizado.
struct GroupKill {
    #[cfg_attr(not(unix), allow(dead_code))]
    pid: Option<u32>,
    armed: bool,
}

impl Drop for GroupKill {
    fn drop(&mut self) {
        #[cfg(unix)]
        if let (true, Some(pid)) = (self.armed, self.pid) {
            kill_group(pid, libc::SIGKILL);
        }
    }
}

/// Lee hasta EOF; pasarse de `max` es un error inmediato.
async fn read_strict<R: AsyncRead + Unpin>(r: &mut R, max: usize) -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let n = r
            .read(&mut chunk)
            .await
            .map_err(|e| format!("error leyendo la salida: {e}"))?;
        if n == 0 {
            return Ok(buf);
        }
        if buf.len() + n > max {
            return Err(format!("salida demasiado grande (más de {max} bytes)"));
        }
        buf.extend_from_slice(&chunk[..n]);
    }
}

/// Lee hasta EOF guardando como mucho `max` bytes (el resto se descarta, para
/// que el hijo nunca se bloquee escribiendo en stderr).
async fn read_lossy<R: AsyncRead + Unpin>(r: &mut R, max: usize) -> Vec<u8> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    while let Ok(n) = r.read(&mut chunk).await {
        if n == 0 {
            break;
        }
        let room = max.saturating_sub(buf.len());
        buf.extend_from_slice(&chunk[..n.min(room)]);
    }
    buf
}

/// Primera línea de stderr, saneada y corta.
fn stderr_snippet(raw: &[u8]) -> String {
    let s = String::from_utf8_lossy(raw);
    let mut line = s
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("")
        .to_string();
    crate::models::clean_text(&mut line, 100);
    line
}

pub fn spawn_error(program: &str, e: &std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::NotFound => format!("no existe el ejecutable {program}"),
        std::io::ErrorKind::PermissionDenied => format!("sin permiso para ejecutar {program}"),
        _ => format!("no se pudo ejecutar {program}: {e}"),
    }
}

/// Ejecuta un addon de datos y devuelve su payload ya saneado.
pub async fn run_data(env: &ExecEnv, spec: &AddonSpec) -> Result<AddonPayload, String> {
    let _permit = env
        .semaphore
        .acquire()
        .await
        .map_err(|_| "semáforo cerrado".to_string())?;
    let mut cmd = env.command(spec, false)?;
    let mut child = cmd.spawn().map_err(|e| spawn_error(&spec.argv[0], &e))?;
    let (Some(mut stdout), Some(mut stderr)) = (child.stdout.take(), child.stderr.take()) else {
        return Err("sin tuberías de salida".into());
    };
    let mut group = GroupKill {
        pid: child.id(),
        armed: true,
    };
    let max = spec.max_output;
    let work = async {
        let (out, err) = tokio::try_join!(read_strict(&mut stdout, max), async {
            Ok::<_, String>(read_lossy(&mut stderr, limits::MAX_STDERR).await)
        })?;
        let status = child
            .wait()
            .await
            .map_err(|e| format!("error esperando al addon: {e}"))?;
        Ok::<_, String>((out, err, status))
    };
    let result = tokio::time::timeout(spec.timeout, work).await;
    let (out, err, status) = match result {
        Ok(Ok(v)) => {
            group.armed = false;
            v
        }
        Ok(Err(e)) => {
            drop(group);
            return Err(e);
        }
        Err(_) => {
            drop(group);
            return Err(format!(
                "tiempo agotado (más de {} ms)",
                spec.timeout.as_millis()
            ));
        }
    };
    drop(group);
    if !status.success() {
        let detail = stderr_snippet(&err);
        let code = status
            .code()
            .map_or_else(|| "señal".to_string(), |c| c.to_string());
        return Err(if detail.is_empty() {
            format!("salió con código {code}")
        } else {
            format!("salió con código {code}: {detail}")
        });
    }
    let mut payload: AddonPayload =
        serde_json::from_slice(&out).map_err(|e| format!("JSON inválido: {e}"))?;
    payload.sanitize();
    Ok(payload)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::addons::{clamp_output, Origin, RunOpts};
    use crate::models::AddonKind;
    use std::time::Duration;

    pub(crate) fn spec(argv: &[&str]) -> AddonSpec {
        AddonSpec {
            id: "t".into(),
            name: "T".into(),
            version: String::new(),
            api: 1,
            kind: AddonKind::Data,
            argv: argv.iter().map(std::string::ToString::to_string).collect(),
            cwd: None,
            interval: Duration::from_secs(10),
            timeout: Duration::from_secs(5),
            max_output: clamp_output(None),
            env: Vec::new(),
            key: None,
            max_session: None,
            origin: Origin::Custom,
            run: RunOpts::default(),
        }
    }

    fn env() -> ExecEnv {
        ExecEnv::new(&AddonsConfig::default())
    }

    #[test]
    fn environment_is_a_whitelist() {
        std::env::set_var("SENTINUX_TEST_SECRETO", "no-debe-pasar");
        std::env::set_var("SENTINUX_TEST_PEDIDA", "si");
        let mut s = spec(&["x"]);
        s.env = vec![
            ("SENTINUX_TEST_PEDIDA".into(), None),
            ("FIJA".into(), Some("1".into())),
        ];
        let e = env();
        let state = PathBuf::from("/estado");
        let vars = e.environment(&s, false, Some(&state));
        let get = |k: &str| vars.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("SENTINUX_TEST_SECRETO"), None);
        assert_eq!(get("SENTINUX_TEST_PEDIDA"), Some("si"));
        assert_eq!(get("FIJA"), Some("1"));
        assert_eq!(get("SENTINUX_API"), Some("1"));
        assert_eq!(get("SENTINUX_ADDON_ID"), Some("t"));
        assert_eq!(get("SENTINUX_CONFIG_DIR"), Some("/etc/sentinux"));
        assert_eq!(get("SENTINUX_STATE_DIR"), Some(state.to_str().unwrap()));
        assert_eq!(get("HOME"), Some(state.to_str().unwrap()));
        assert!(get("PATH").is_some());
        assert_eq!(get("TERM"), None, "TERM solo para vistas");
        // Nombres repetidos no se duplican
        let mut names: Vec<_> = vars.iter().map(|(n, _)| n.clone()).collect();
        let len = names.len();
        names.dedup();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), len);
    }

    #[test]
    fn state_dir_falls_back_to_a_private_temp_dir() {
        let e = env();
        let d = e
            .state_dir("prueba-estado")
            .expect("alguna carpeta de estado");
        assert!(d.is_dir() && d.ends_with("prueba-estado"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn runs_with_null_stdin_and_parses() {
        // El JSON trae un ESC escapado (barra-u001b): válido para serde, y el
        // saneado lo quita antes de mostrarlo
        let f = std::env::temp_dir().join(format!("sentinux-json-{}.json", std::process::id()));
        std::fs::write(&f, r#"{"title":"T\u001b[2J","alerts":[{"title":"a"}]}"#).unwrap();
        let script = format!("read x; cat {}; [ -z \"$x\" ]", f.display());
        let s = spec(&["/bin/sh", "-c", &script]);
        let p = run_data(&env(), &s).await.unwrap();
        assert_eq!(p.title, "T[2J", "saneado");
        assert_eq!(p.alerts.len(), 1);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn output_cap_is_enforced() {
        let mut s = spec(&["/bin/sh", "-c", "head -c 100000 /dev/zero; sleep 30"]);
        s.max_output = 2048;
        let start = std::time::Instant::now();
        let err = run_data(&env(), &s).await.unwrap_err();
        assert!(err.contains("demasiado grande"), "{err}");
        assert!(
            start.elapsed() < Duration::from_secs(4),
            "se corta sin esperar al timeout"
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn exit_code_and_stderr_are_reported() {
        let s = spec(&[
            "/bin/sh",
            "-c",
            "printf 'falló \\033[31mrojo\\n' >&2; exit 3",
        ]);
        let err = run_data(&env(), &s).await.unwrap_err();
        assert!(
            err.contains("código 3") && err.contains("falló [31mrojo"),
            "{err}"
        );
        let err = run_data(&env(), &spec(&["/no/existe"])).await.unwrap_err();
        assert!(err.contains("no existe"), "{err}");
    }

    /// El timeout mata el grupo entero: también al nieto que quedó en segundo plano.
    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn timeout_kills_the_whole_process_group() {
        let dir = std::env::temp_dir().join(format!("sentinux-pg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let pidfile = dir.join("nieto.pid");
        let script = format!("sleep 60 & echo $! > {}; wait", pidfile.display());
        let mut s = spec(&["/bin/sh", "-c", &script]);
        s.timeout = Duration::from_millis(500);
        let err = run_data(&env(), &s).await.unwrap_err();
        assert!(err.contains("tiempo agotado"), "{err}");
        let pid: i32 = std::fs::read_to_string(&pidfile)
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        // Dar un momento a que el kernel entregue la señal
        let mut alive = true;
        for _ in 0..50 {
            let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
            // Muerto o zombie (sin cosechar por init)
            if stat.is_empty() || stat.split_whitespace().nth(2) == Some("Z") {
                alive = false;
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(!alive, "el nieto {pid} sigue vivo");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn runs_on_windows_with_clean_env() {
        let f = std::env::temp_dir().join(format!("sentinux-win-{}.json", std::process::id()));
        std::fs::write(&f, r#"{"title":"win"}"#).unwrap();
        let s = spec(&["cmd", "/C", "type", f.to_str().unwrap()]);
        let p = run_data(&env(), &s).await.unwrap();
        let _ = std::fs::remove_file(&f);
        assert_eq!(p.title, "win");
    }

    #[test]
    fn config_dir_follows_enabled_dir() {
        let cfg = AddonsConfig {
            enabled_dir: "/srv/cfg/addons.enabled.d".into(),
            ..Default::default()
        };
        let e = ExecEnv::new(&cfg);
        assert_eq!(e.config_dir(), Path::new("/srv/cfg"));
        let vars = e.environment(&spec(&["x"]), false, None);
        assert!(vars
            .iter()
            .any(|(k, v)| k == "SENTINUX_CONFIG_DIR" && v == "/srv/cfg"));
    }

    fn user(uid: u32) -> RunAs {
        RunAs::User {
            uid,
            gid: uid,
            groups: vec![uid, 44],
        }
    }

    /// El `run_as` de la activación prevalece sobre el global; sin él, el global.
    #[test]
    fn per_addon_run_as_overrides_global() {
        let lookup = |n: &str| match n {
            "video" => user(1000),
            otro => RunAs::Missing(format!("sin {otro}")),
        };
        let global = user(33);
        assert_eq!(pick_run_as(&global, Some("video"), &lookup), user(1000));
        assert_eq!(pick_run_as(&global, None, &lookup), global);
        assert_eq!(pick_run_as(&global, Some("  "), &lookup), global);
        assert_eq!(
            pick_run_as(&RunAs::Same, Some("nadie"), &lookup),
            RunAs::Missing("sin nadie".into())
        );
        assert_eq!(pick_run_as(&RunAs::Same, None, &lookup), RunAs::Same);
        assert_eq!(owner_of(&user(7)), Some((7, 7)));
        assert_eq!(owner_of(&RunAs::Same), None);
    }

    #[test]
    fn per_addon_missing_user_blocks_only_that_addon() {
        let e = env();
        let mut s = spec(&["x"]);
        s.run.run_as = Some("usuario-que-no-existe-sentinux".into());
        let err = e.command(&s, false).unwrap_err();
        assert!(err.contains("usuario-que-no-existe-sentinux"), "{err}");
        assert!(e.config_error().is_none());
        assert!(e.command(&spec(&["x"]), false).is_ok());
    }

    /// Resolución real contra /etc/passwd: root existe y trae su grupo primario.
    #[cfg(target_os = "linux")]
    #[test]
    fn lookup_user_keeps_supplementary_groups() {
        match lookup_user("root") {
            RunAs::User { uid, gid, groups } => {
                assert_eq!((uid, gid), (0, 0));
                assert!(groups.contains(&0), "{groups:?}");
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(
            lookup_user("usuario-que-no-existe-sentinux"),
            RunAs::Missing(_)
        ));
    }

    /// Los límites llegan al hijo (se leen de /proc/self/limits).
    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn resource_limits_are_applied_to_data_addons() {
        let mut s = spec(&[
            "/bin/sh",
            "-c",
            r#"awk '/Max address space/{a=$4} /Max processes/{p=$3} END{printf "{\"title\":\"%s/%s\"}", a, p}' /proc/self/limits"#,
        ]);
        s.run.max_memory_mb = Some(512);
        s.run.max_procs = Some(2000);
        let p = run_data(&env(), &s).await.unwrap();
        assert_eq!(p.title, "536870912/2000");
        s.run = RunOpts::default();
        let p = run_data(&env(), &s).await.unwrap();
        assert!(p.title.starts_with("unlimited/"), "{}", p.title);
    }

    /// Al vencer `max_session_sec` una vista pierde el grupo entero (mpv lanzado
    /// por el script incluido), no solo al líder.
    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn view_timeout_kills_the_whole_process_group() {
        let dir = std::env::temp_dir().join(format!("sentinux-vg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let pidfile = dir.join("nieto.pid");
        let script = format!("sleep 60 & echo $! > {}; wait", pidfile.display());
        let mut s = spec(&["/bin/sh", "-c", &script]);
        s.kind = AddonKind::View;
        s.max_session = Some(Duration::from_millis(500));
        let err = crate::addons::view::launch_view(&env(), &s)
            .await
            .unwrap_err();
        assert!(err.contains("sesión cerrada"), "{err}");
        let pid: i32 = std::fs::read_to_string(&pidfile)
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        let mut alive = true;
        for _ in 0..50 {
            let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
            if stat.is_empty() || stat.split_whitespace().nth(2) == Some("Z") {
                alive = false;
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(!alive, "el nieto {pid} sigue vivo");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_as_missing_user_blocks_execution() {
        let cfg = AddonsConfig {
            run_as: Some("usuario-que-no-existe-sentinux".into()),
            ..Default::default()
        };
        let e = ExecEnv::new(&cfg);
        assert!(e
            .config_error()
            .unwrap()
            .contains("usuario-que-no-existe-sentinux"));
        assert!(e.command(&spec(&["x"]), false).is_err());
    }
}
