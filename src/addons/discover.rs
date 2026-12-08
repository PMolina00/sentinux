//! Descubrimiento y validación de addons.
//!
//! Fuentes, de mayor a menor precedencia ante un id repetido:
//! 1. activaciones del host (`addons.enabled_dir/<id>.yaml`) que apuntan al
//!    catálogo (`addons.catalog_dir/<id>/addon.yaml`);
//! 2. `custom_addons` de config.yaml;
//! 3. scripts legados de `addons.directory` (api 0; solo en el kiosk).
//!
//! Nada de esto ejecuta código: solo lee directorios y YAML. Lo que no pasa la
//! validación queda en `rejected` (se muestra en la tarjeta con el motivo) o,
//! si es una exclusión esperable (sin bit +x), en `notices`.

use super::{
    clamp_interval, clamp_output, clamp_session, clamp_timeout, resolve_memory_mb, resolve_procs,
    valid_env_name, valid_id, AddonSpec, CommandSpec, EnvSpec, Origin, RunOpts, ViewKey,
    API_VERSION,
};
use crate::config::{AddonsConfig, CustomAddonConfig};
use crate::models::AddonKind;
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

/// Quién descubre: el agente solo ejecuta addons de datos activados
/// explícitamente (activación del host o `custom_addons`), nunca `addons.d/`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Kiosk,
    Agent,
}

/// Extensiones que nunca se ejecutan en `addons.d/` (copias, notas, datos).
pub const EXCLUDED_EXTENSIONS: &[&str] = &[
    "bak", "md", "env", "json", "yaml", "yml", "txt", "conf", "old", "orig", "swp", "tmp",
    "disabled", "dist", "rej", "log",
];

/// Tamaño máximo de un manifiesto o archivo de activación.
const MAX_YAML_BYTES: u64 = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rejected {
    pub id: String,
    pub name: String,
    pub source: String,
    pub reason: String,
}

#[derive(Debug, Default, Clone)]
pub struct Discovery {
    /// Ordenados por id, sin repetidos
    pub specs: Vec<AddonSpec>,
    /// Ordenados por id
    pub rejected: Vec<Rejected>,
    /// Avisos para el registro (no se muestran en la tarjeta)
    pub notices: Vec<String>,
}

/// `addon.yaml` (contrato v1). Los campos desconocidos se ignoran.
#[derive(Debug, Deserialize)]
pub struct Manifest {
    pub id: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub api: u32,
    #[serde(default)]
    pub kind: AddonKind,
    #[serde(default)]
    pub command: CommandSpec,
    #[serde(default)]
    pub interval_sec: Option<u64>,
    #[serde(default)]
    pub timeout_ms: Option<u64>,
    #[serde(default)]
    pub max_output_bytes: Option<u64>,
    #[serde(default)]
    pub max_session_sec: Option<u64>,
    /// RLIMIT_AS en MiB (datos). Ausente = 1024; 0 = sin tope.
    #[serde(default)]
    pub max_memory_mb: Option<u64>,
    /// RLIMIT_NPROC (datos). Ausente o 0 = sin tope.
    #[serde(default)]
    pub max_procs: Option<u64>,
    #[serde(default)]
    pub env: EnvSpec,
    #[serde(default)]
    pub key: Option<String>,
    #[serde(default)]
    pub requires: Requires,
}

#[derive(Debug, Default, Deserialize)]
pub struct Requires {
    #[serde(default)]
    pub bins: Vec<String>,
    #[serde(default)]
    pub apt: Vec<String>,
}

/// `addons.enabled.d/<id>.yaml`: su existencia activa el addon. Todo opcional.
#[derive(Debug, Deserialize)]
pub struct Activation {
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default)]
    pub interval_sec: Option<u64>,
    #[serde(default)]
    pub timeout_ms: Option<u64>,
    #[serde(default)]
    pub env: EnvSpec,
    #[serde(default)]
    pub key: Option<String>,
    /// Usuario con el que corre este addon (prevalece sobre `addons.run_as`)
    #[serde(default)]
    pub run_as: Option<String>,
    #[serde(default)]
    pub max_memory_mb: Option<u64>,
    #[serde(default)]
    pub max_procs: Option<u64>,
}

fn yes() -> bool {
    true
}

impl Default for Activation {
    fn default() -> Self {
        Self {
            enabled: true,
            interval_sec: None,
            timeout_ms: None,
            env: EnvSpec::default(),
            key: None,
            run_as: None,
            max_memory_mb: None,
            max_procs: None,
        }
    }
}

impl Activation {
    /// Un archivo vacío o solo con comentarios (la cabecera del deploy) es válido.
    pub fn parse(text: &str) -> Result<Self, String> {
        let meaningful = text
            .lines()
            .any(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'));
        if !meaningful {
            return Ok(Self::default());
        }
        serde_yaml::from_str(text).map_err(|e| e.to_string())
    }
}

// --------------------------------------------------------------- permisos

/// Propietario root o el usuario del proceso, y sin escritura de grupo/otros.
#[cfg(unix)]
pub fn check_trusted(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::MetadataExt;
    let md = fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mode = md.mode();
    if mode & 0o022 != 0 {
        return Err(format!(
            "{} es escribible por grupo u otros (modo {:o})",
            path.display(),
            mode & 0o7777
        ));
    }
    // SAFETY: geteuid no tiene precondiciones
    let me = unsafe { libc::geteuid() };
    if md.uid() != 0 && md.uid() != me {
        return Err(format!(
            "{} pertenece al uid {} (solo se acepta root o el usuario del proceso)",
            path.display(),
            md.uid()
        ));
    }
    Ok(())
}

#[cfg(not(unix))]
pub fn check_trusted(_path: &Path) -> Result<(), String> {
    Ok(())
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path).is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(_path: &Path) -> bool {
    true
}

fn read_small(path: &Path) -> Result<String, String> {
    let f = fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut s = String::new();
    f.take(MAX_YAML_BYTES + 1)
        .read_to_string(&mut s)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    if s.len() as u64 > MAX_YAML_BYTES {
        return Err(format!("{}: supera {MAX_YAML_BYTES} bytes", path.display()));
    }
    Ok(s)
}

/// Entradas de un directorio ordenadas por nombre (orden determinista).
fn sorted_entries(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(dir)
        .map(|rd| rd.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    v.sort();
    v
}

// --------------------------------------------------------------- descubrimiento

/// ¿Existe el ejecutable en el PATH del proceso? Sin PATH (kmscon lanza kiosk.sh así) se usa
/// el mismo PATH por defecto que reciben los addons al ejecutarse (`exec::DEFAULT_PATH`); antes
/// se rechazaban todos los addons con `requires.bins` en los kioscos (2026-11-10).
pub fn bin_in_path(name: &str) -> bool {
    bin_in(name, Some(&effective_path(std::env::var_os("PATH"))))
}

fn effective_path(path: Option<std::ffi::OsString>) -> std::ffi::OsString {
    match path {
        Some(p) if !p.is_empty() => p,
        _ if cfg!(unix) => std::ffi::OsString::from(super::exec::DEFAULT_PATH),
        _ => std::ffi::OsString::new(),
    }
}

fn bin_in(name: &str, path: Option<&std::ffi::OsStr>) -> bool {
    if name.is_empty() {
        return false;
    }
    if name.contains('/') || name.contains('\\') {
        return Path::new(name).is_file();
    }
    let Some(path) = path else { return false };
    let exts: &[&str] = if cfg!(windows) {
        &["", ".exe", ".cmd", ".bat"]
    } else {
        &[""]
    };
    std::env::split_paths(path).any(|dir| {
        exts.iter()
            .any(|e| dir.join(format!("{name}{e}")).is_file())
    })
}

/// Motivo de rechazo si falta alguno de `requires.bins`.
fn missing_bins_reason(req: &Requires, has_bin: &dyn Fn(&str) -> bool) -> Option<String> {
    let missing: Vec<&str> = req
        .bins
        .iter()
        .map(String::as_str)
        .filter(|b| !has_bin(b))
        .collect();
    if missing.is_empty() {
        return None;
    }
    let mut r = format!("falta en PATH: {}", missing.join(", "));
    if !req.apt.is_empty() {
        r.push_str(&format!(" (instalar: apt install {})", req.apt.join(" ")));
    }
    Some(r)
}

struct Builder<'a> {
    has_bin: &'a dyn Fn(&str) -> bool,
    candidates: Vec<AddonSpec>,
    rejected: Vec<Rejected>,
    notices: Vec<String>,
}

impl Builder<'_> {
    fn reject(&mut self, id: &str, name: &str, source: &str, reason: String) {
        self.rejected.push(Rejected {
            id: id.to_string(),
            name: name.to_string(),
            source: source.to_string(),
            reason,
        });
    }
}

pub fn discover(cfg: &AddonsConfig, mode: Mode) -> Discovery {
    discover_with(cfg, mode, &bin_in_path)
}

/// Como [`discover`], con la comprobación de `requires.bins` inyectable.
pub fn discover_with(cfg: &AddonsConfig, mode: Mode, has_bin: &dyn Fn(&str) -> bool) -> Discovery {
    let mut b = Builder {
        has_bin,
        candidates: Vec::new(),
        rejected: Vec::new(),
        notices: Vec::new(),
    };
    if !cfg.enabled {
        return Discovery::default();
    }
    let default_interval = Duration::from_secs(cfg.update_interval_sec);
    discover_manifests(cfg, mode, default_interval, &mut b);
    for custom in cfg.custom_addons.iter().filter(|c| c.enabled) {
        custom_spec(custom, mode, default_interval, &mut b);
    }
    if mode == Mode::Kiosk {
        discover_legacy(Path::new(&cfg.directory), default_interval, &mut b);
    }
    finish(b)
}

/// Precedencia por origen, ids únicos y teclas de vista únicas.
fn finish(mut b: Builder) -> Discovery {
    b.candidates
        .sort_by(|x, y| (x.origin.rank(), x.id.as_str()).cmp(&(y.origin.rank(), y.id.as_str())));
    let mut by_id: BTreeMap<String, AddonSpec> = BTreeMap::new();
    let mut keys: HashMap<ViewKey, String> = HashMap::new();
    for spec in std::mem::take(&mut b.candidates) {
        if let Some(winner) = by_id.get(&spec.id) {
            // Entre fuentes distintas manda la de más precedencia (migrar un
            // script de addons.d/ a manifiesto no deja una fila roja): solo aviso
            b.notices.push(format!(
                "addon '{}' de {} queda tapado por {} (mismo id)",
                spec.id,
                spec.origin.label(),
                winner.origin.label()
            ));
            continue;
        }
        if let Some(key) = spec.key.filter(|_| spec.kind == AddonKind::View) {
            if let Some(owner) = keys.get(&key) {
                let reason = format!("la tecla '{}' ya la usa el addon {owner}", key.label());
                b.reject(&spec.id, &spec.name, &spec.origin.label(), reason);
                continue;
            }
            keys.insert(key, spec.id.clone());
        }
        by_id.insert(spec.id.clone(), spec);
    }
    b.rejected.sort_by(|x, y| x.id.cmp(&y.id));
    for r in &b.rejected {
        b.notices
            .push(format!("addon '{}' rechazado: {}", r.id, r.reason));
    }
    Discovery {
        specs: by_id.into_values().collect(),
        rejected: b.rejected,
        notices: b.notices,
    }
}

fn discover_legacy(dir: &Path, default_interval: Duration, b: &mut Builder) {
    if !dir.is_dir() {
        return;
    }
    let dir_label = dir.display().to_string();
    if let Err(e) = check_trusted(dir) {
        b.reject(
            "addons.d",
            &dir_label,
            &dir_label,
            format!("carpeta insegura: {e}"),
        );
        return;
    }
    let mut seen: HashMap<String, String> = HashMap::new();
    for path in sorted_entries(dir) {
        if !path.is_file() {
            continue;
        }
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();
        if file_name.is_empty() || file_name.starts_with('.') || file_name.ends_with('~') {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase);
        if ext
            .as_deref()
            .is_some_and(|e| EXCLUDED_EXTENSIONS.contains(&e))
            || file_name.contains(".dpkg-")
        {
            continue;
        }
        let label = path.display().to_string();
        if !is_executable(&path) {
            b.notices.push(format!(
                "addons.d: {file_name} no tiene bit de ejecución; no se ejecuta (chmod +x para activarlo)"
            ));
            continue;
        }
        let id = file_name
            .split('.')
            .next()
            .unwrap_or(&file_name)
            .to_lowercase();
        if let Err(e) = check_trusted(&path) {
            b.reject(&id, &file_name, &label, format!("archivo inseguro: {e}"));
            continue;
        }
        if let Some(first) = seen.get(&id) {
            let reason = format!("id '{id}' duplicado: ya lo usa {first}");
            b.reject(&id, &file_name, &label, reason);
            continue;
        }
        seen.insert(id.clone(), file_name.clone());
        b.candidates.push(AddonSpec {
            id,
            name: file_name,
            version: String::new(),
            api: 0,
            kind: AddonKind::Data,
            argv: vec![label],
            cwd: Some(dir.to_path_buf()),
            interval: clamp_interval(None, default_interval),
            timeout: clamp_timeout(None),
            max_output: clamp_output(None),
            env: Vec::new(),
            key: None,
            max_session: None,
            origin: Origin::Legacy(path.clone()),
            run: RunOpts::default(),
        });
    }
}

fn custom_spec(c: &CustomAddonConfig, mode: Mode, default_interval: Duration, b: &mut Builder) {
    let id = c.id.trim().to_string();
    let source = Origin::Custom.label();
    if id.is_empty() || id.chars().any(crate::models::remote_node::is_unsafe_char) {
        b.reject(
            &id,
            &c.name,
            &source,
            "id vacío o con caracteres de control".into(),
        );
        return;
    }
    if !crate::addons::id_is_single_component(&id) {
        b.reject(
            &id,
            &c.name,
            &source,
            "id no válido: no puede llevar barras ni empezar por punto".into(),
        );
        return;
    }
    let argv = c.command.argv();
    let key = match common_checks(c.kind, c.key.as_deref(), &c.env.entries(), &argv, mode) {
        Ok(k) => k,
        Err(Skip::Silent) => return,
        Err(Skip::Reject(reason)) => {
            b.reject(&id, &c.name, &source, reason);
            return;
        }
    };
    b.candidates.push(AddonSpec {
        id,
        name: c.name.clone(),
        version: String::new(),
        api: API_VERSION,
        kind: c.kind,
        argv,
        cwd: None,
        interval: clamp_interval(c.interval_sec, default_interval),
        timeout: clamp_timeout(c.timeout_ms),
        max_output: clamp_output(c.max_output_bytes),
        env: c.env.entries(),
        key,
        max_session: clamp_session(c.max_session_sec),
        origin: Origin::Custom,
        run: RunOpts::default(),
    });
}

enum Skip {
    /// No aplica en este modo (vista en el agente): sin aviso
    Silent,
    Reject(String),
}

/// Validaciones comunes de kind, tecla, entorno y comando.
fn common_checks(
    kind: AddonKind,
    key: Option<&str>,
    env: &[(String, Option<String>)],
    argv: &[String],
    mode: Mode,
) -> Result<Option<ViewKey>, Skip> {
    match kind {
        AddonKind::Action => {
            return Err(Skip::Reject(
                "kind: action no soportado aún (ver ADDONS_GUIDE.md)".into(),
            ))
        }
        AddonKind::View if mode == Mode::Agent => return Err(Skip::Silent),
        _ => {}
    }
    if argv.is_empty() || argv[0].is_empty() {
        return Err(Skip::Reject("comando vacío".into()));
    }
    if let Some((bad, _)) = env.iter().find(|(n, _)| !valid_env_name(n)) {
        return Err(Skip::Reject(format!(
            "variable de entorno no válida: '{bad}'"
        )));
    }
    if kind == AddonKind::View {
        let Some(k) = key else {
            return Err(Skip::Reject("un addon kind: view necesita `key`".into()));
        };
        return ViewKey::parse(k).map(Some).map_err(Skip::Reject);
    }
    Ok(None)
}

fn discover_manifests(cfg: &AddonsConfig, mode: Mode, default_interval: Duration, b: &mut Builder) {
    let enabled_dir = Path::new(&cfg.enabled_dir);
    if !enabled_dir.is_dir() {
        return;
    }
    let label = enabled_dir.display().to_string();
    if let Err(e) = check_trusted(enabled_dir) {
        b.reject(
            "addons.enabled.d",
            &label,
            &label,
            format!("carpeta insegura: {e}"),
        );
        return;
    }
    let catalog = Path::new(&cfg.catalog_dir);
    for path in sorted_entries(enabled_dir) {
        if path.extension().and_then(|e| e.to_str()) != Some("yaml") || !path.is_file() {
            continue;
        }
        let Some(id) = path
            .file_stem()
            .and_then(|s| s.to_str())
            .map(str::to_string)
        else {
            continue;
        };
        if id.starts_with('.') {
            continue;
        }
        let act_label = path.display().to_string();
        if !valid_id(&id) {
            b.reject(
                &id,
                &id,
                &act_label,
                "id no válido (se admite [a-z0-9_-])".into(),
            );
            continue;
        }
        match manifest_spec(&id, &path, catalog, mode, default_interval, b.has_bin) {
            Ok(Some(spec)) => b.candidates.push(spec),
            Ok(None) => {}
            Err(reason) => b.reject(&id, &id, &act_label, reason),
        }
    }
}

/// Activación + manifiesto → spec. `Ok(None)`: desactivado o no aplica al modo.
fn manifest_spec(
    id: &str,
    activation_path: &Path,
    catalog: &Path,
    mode: Mode,
    default_interval: Duration,
    has_bin: &dyn Fn(&str) -> bool,
) -> Result<Option<AddonSpec>, String> {
    check_trusted(activation_path)?;
    let act = Activation::parse(&read_small(activation_path)?)
        .map_err(|e| format!("activación inválida: {e}"))?;
    if !act.enabled {
        return Ok(None);
    }
    let addon_dir = catalog.join(id);
    let manifest_path = addon_dir.join("addon.yaml");
    if !manifest_path.is_file() {
        return Err(format!(
            "activado pero no está en el catálogo ({})",
            manifest_path.display()
        ));
    }
    check_trusted(catalog)?;
    check_trusted(&addon_dir)?;
    check_trusted(&manifest_path)?;
    let m: Manifest = serde_yaml::from_str(&read_small(&manifest_path)?)
        .map_err(|e| format!("manifiesto inválido: {e}"))?;
    if m.id != id {
        return Err(format!(
            "el manifiesto dice id '{}' pero la carpeta es '{id}'",
            m.id
        ));
    }
    if m.api != API_VERSION {
        return Err(format!(
            "api {} no soportada (este núcleo entiende api {API_VERSION})",
            m.api
        ));
    }
    // Entorno: el del manifiesto y, encima, el de la activación (mismo nombre = gana la activación)
    let mut env: BTreeMap<String, Option<String>> = m.env.entries().into_iter().collect();
    env.extend(act.env.entries());
    let env: Vec<(String, Option<String>)> = env.into_iter().collect();
    let key_src = act.key.as_deref().or(m.key.as_deref());
    let mut argv = m.command.argv();
    let key = match common_checks(m.kind, key_src, &env, &argv, mode) {
        Ok(k) => k,
        Err(Skip::Silent) => return Ok(None),
        Err(Skip::Reject(r)) => return Err(r),
    };
    if let Some(reason) = missing_bins_reason(&m.requires, has_bin) {
        return Err(reason);
    }
    argv[0] = resolve_program(&argv[0], &addon_dir)?;
    let is_data = m.kind == AddonKind::Data;
    let run = RunOpts {
        run_as: act
            .run_as
            .as_deref()
            .map(str::trim)
            .filter(|u| !u.is_empty())
            .map(str::to_string),
        max_memory_mb: if is_data {
            resolve_memory_mb(act.max_memory_mb.or(m.max_memory_mb))
        } else {
            None
        },
        max_procs: if is_data {
            resolve_procs(act.max_procs.or(m.max_procs))
        } else {
            None
        },
    };
    Ok(Some(AddonSpec {
        id: id.to_string(),
        name: m.name.clone().unwrap_or_else(|| id.to_string()),
        version: m.version.clone().unwrap_or_default(),
        api: m.api,
        kind: m.kind,
        argv,
        cwd: Some(addon_dir),
        interval: clamp_interval(act.interval_sec.or(m.interval_sec), default_interval),
        timeout: clamp_timeout(act.timeout_ms.or(m.timeout_ms)),
        max_output: clamp_output(m.max_output_bytes),
        env,
        key,
        max_session: clamp_session(m.max_session_sec),
        origin: Origin::Manifest(manifest_path),
        run,
    }))
}

/// `./run` → `<carpeta>/run` (debe existir, ser ejecutable y de confianza).
/// Una ruta absoluta o un nombre suelto (`python3`, buscado en PATH) se dejan.
fn resolve_program(prog: &str, addon_dir: &Path) -> Result<String, String> {
    let p = Path::new(prog);
    if p.is_absolute() || !(prog.contains('/') || prog.contains('\\')) {
        return Ok(prog.to_string());
    }
    if p.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(format!("el comando '{prog}' sale de la carpeta del addon"));
    }
    let full = addon_dir.join(p);
    if !full.is_file() {
        return Err(format!("no existe el ejecutable {}", full.display()));
    }
    check_trusted(&full)?;
    if !is_executable(&full) {
        return Err(format!("{} no tiene bit de ejecución", full.display()));
    }
    Ok(full.display().to_string())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Carpeta temporal propia de cada test.
    pub(crate) fn tmp(name: &str) -> PathBuf {
        // Con umask 002 (habitual en Ubuntu) todo saldría escribible por el
        // grupo y la validación de permisos lo rechazaría
        #[cfg(unix)]
        // SAFETY: umask no tiene precondiciones
        unsafe {
            libc::umask(0o022);
        }
        let d = std::env::temp_dir().join(format!("sentinux-addons-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&d, fs::Permissions::from_mode(0o755)).unwrap();
        }
        d
    }

    pub(crate) fn write_exec(path: &Path, body: &str) {
        fs::write(path, body).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    pub(crate) fn cfg_in(root: &Path) -> AddonsConfig {
        AddonsConfig {
            directory: root.join("addons.d").display().to_string(),
            enabled_dir: root.join("enabled").display().to_string(),
            catalog_dir: root.join("catalog").display().to_string(),
            ..Default::default()
        }
    }

    fn add_manifest(root: &Path, id: &str, manifest: &str) {
        let dir = root.join("catalog").join(id);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("addon.yaml"), manifest).unwrap();
        write_exec(&dir.join("run"), "#!/bin/sh\necho '{}'\n");
        fs::create_dir_all(root.join("enabled")).unwrap();
        fs::write(
            root.join("enabled").join(format!("{id}.yaml")),
            "# gestionado-por: sentinux-deploy\nenabled: true\n",
        )
        .unwrap();
    }

    #[test]
    fn nothing_configured_is_empty() {
        let root = tmp("vacio");
        let d = discover(&cfg_in(&root.join("no-existe")), Mode::Kiosk);
        assert!(d.specs.is_empty() && d.rejected.is_empty() && d.notices.is_empty());
        // Los valores por defecto (rutas de /etc y /opt) tampoco fallan
        let d = discover(&AddonsConfig::default(), Mode::Agent);
        assert!(d.rejected.is_empty());
    }

    #[test]
    fn broken_manifest_is_isolated() {
        let root = tmp("roto");
        add_manifest(
            &root,
            "bueno",
            "id: bueno\napi: 1\nkind: data\ncommand: [\"./run\"]\ninterval_sec: 60\ntimeout_ms: 1500\nenv: [ADGUARD_ENV]\nrequires: { bins: [curl] }\n",
        );
        add_manifest(&root, "roto", "id: roto\napi: 1\ncommand: [./run\n");
        add_manifest(
            &root,
            "futuro",
            "id: futuro\napi: 2\ncommand: [\"./run\"]\n",
        );
        add_manifest(
            &root,
            "accion",
            "id: accion\napi: 1\nkind: action\ncommand: [\"./run\"]\n",
        );
        add_manifest(
            &root,
            "otro",
            "id: distinto\napi: 1\ncommand: [\"./run\"]\n",
        );
        // Activación sin catálogo
        fs::write(root.join("enabled").join("fantasma.yaml"), "").unwrap();
        let d = discover_with(&cfg_in(&root), Mode::Kiosk, &|_| true);
        let ids: Vec<_> = d.specs.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, vec!["bueno"]);
        let s = &d.specs[0];
        assert_eq!(s.interval, Duration::from_secs(60));
        assert_eq!(s.timeout, Duration::from_millis(1500));
        assert_eq!(s.env, vec![("ADGUARD_ENV".to_string(), None)]);
        assert!(s.argv[0].ends_with("run") && Path::new(&s.argv[0]).is_absolute());
        let rej: HashMap<_, _> = d
            .rejected
            .iter()
            .map(|r| (r.id.as_str(), r.reason.as_str()))
            .collect();
        assert!(rej["roto"].contains("manifiesto inválido"), "{rej:?}");
        assert!(rej["futuro"].contains("api 2 no soportada"));
        assert!(rej["accion"].contains("no soportado aún"));
        assert!(rej["otro"].contains("no coincide") || rej["otro"].contains("dice id"));
        assert!(rej["fantasma"].contains("catálogo"));
        assert_eq!(
            d.notices.len(),
            d.rejected.len(),
            "cada rechazo deja un aviso"
        );
    }

    #[test]
    fn activation_overrides_and_disable() {
        let root = tmp("override");
        add_manifest(
            &root,
            "a",
            "id: a\napi: 1\ncommand: [\"./run\", \"--x\"]\ninterval_sec: 60\nenv: {A: \"1\", B: \"2\"}\n",
        );
        fs::write(
            root.join("enabled/a.yaml"),
            "# gestionado-por: sentinux-deploy\ninterval_sec: 1\ntimeout_ms: 900\nenv: {B: \"3\"}\n",
        )
        .unwrap();
        add_manifest(&root, "b", "id: b\napi: 1\ncommand: [\"./run\"]\n");
        fs::write(root.join("enabled/b.yaml"), "enabled: false\n").unwrap();
        let d = discover(&cfg_in(&root), Mode::Kiosk);
        assert_eq!(d.specs.len(), 1);
        let a = &d.specs[0];
        assert_eq!(
            a.interval,
            super::super::limits::MIN_INTERVAL,
            "acotado al mínimo"
        );
        assert_eq!(a.timeout, Duration::from_millis(900));
        assert_eq!(a.argv[1], "--x");
        assert_eq!(
            a.env,
            vec![
                ("A".into(), Some("1".into())),
                ("B".into(), Some("3".into()))
            ]
        );
    }

    #[test]
    fn legacy_filters_extensions_and_duplicates() {
        let root = tmp("legado");
        let dir = root.join("addons.d");
        fs::create_dir_all(&dir).unwrap();
        for f in [
            "foo.sh", "foo.py", "bar.sh", "notas.md", "x.sh.bak", "cred.env", ".oculto", "y~",
        ] {
            write_exec(&dir.join(f), "#!/bin/sh\n");
        }
        let d = discover(&cfg_in(&root), Mode::Kiosk);
        let ids: Vec<_> = d.specs.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, vec!["bar", "foo"], "orden por id, excluidos fuera");
        // foo.py y foo.sh: gana el primero por nombre (foo.py) y el otro se rechaza con aviso
        assert!(d.specs[1].argv[0].ends_with("foo.py"));
        assert_eq!(d.rejected.len(), 1);
        assert!(d.rejected[0].reason.contains("duplicado"));
        // El agente nunca mira addons.d/
        assert!(discover(&cfg_in(&root), Mode::Agent).specs.is_empty());
    }

    #[test]
    fn precedence_manifest_over_custom_over_legacy() {
        let root = tmp("precedencia");
        add_manifest(&root, "dup", "id: dup\napi: 1\ncommand: [\"./run\"]\n");
        let dir = root.join("addons.d");
        fs::create_dir_all(&dir).unwrap();
        write_exec(&dir.join("dup.sh"), "#!/bin/sh\n");
        let mut cfg = cfg_in(&root);
        cfg.custom_addons.push(CustomAddonConfig {
            id: "dup".into(),
            name: "Dup".into(),
            command: CommandSpec::Line("/bin/true".into()),
            enabled: true,
            kind: AddonKind::Data,
            key: None,
            interval_sec: None,
            timeout_ms: None,
            max_output_bytes: None,
            max_session_sec: None,
            env: EnvSpec::default(),
        });
        let d = discover(&cfg, Mode::Kiosk);
        assert_eq!(d.specs.len(), 1);
        assert!(matches!(d.specs[0].origin, Origin::Manifest(_)));
        assert!(d.rejected.is_empty());
        assert_eq!(d.notices.iter().filter(|n| n.contains("tapado")).count(), 2);
    }

    #[test]
    fn view_key_conflicts_are_rejected() {
        let root = tmp("teclas");
        add_manifest(
            &root,
            "nucleo",
            "id: nucleo\napi: 1\nkind: view\nkey: q\ncommand: [\"./run\"]\n",
        );
        add_manifest(
            &root,
            "sin-tecla",
            "id: sin-tecla\napi: 1\nkind: view\ncommand: [\"./run\"]\n",
        );
        add_manifest(
            &root,
            "g1",
            "id: g1\napi: 1\nkind: view\nkey: g\ncommand: [\"./run\"]\n",
        );
        add_manifest(
            &root,
            "g2",
            "id: g2\napi: 1\nkind: view\nkey: g\ncommand: [\"./run\"]\n",
        );
        let d = discover(&cfg_in(&root), Mode::Kiosk);
        let ids: Vec<_> = d.specs.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, vec!["g1"]);
        assert_eq!(d.specs[0].key, Some(ViewKey::Char('g')));
        let reasons: Vec<_> = d
            .rejected
            .iter()
            .map(|r| (r.id.as_str(), r.reason.clone()))
            .collect();
        assert!(reasons
            .iter()
            .any(|(id, r)| *id == "nucleo" && r.contains("del núcleo")));
        assert!(reasons
            .iter()
            .any(|(id, r)| *id == "g2" && r.contains("ya la usa")));
        assert!(reasons
            .iter()
            .any(|(id, r)| *id == "sin-tecla" && r.contains("key")));
        // El agente ignora las vistas sin avisar
        let d = discover(&cfg_in(&root), Mode::Agent);
        assert!(d.specs.is_empty() && d.rejected.is_empty());
    }

    #[test]
    fn program_cannot_escape_the_addon_dir() {
        let root = tmp("escape");
        add_manifest(&root, "e", "id: e\napi: 1\ncommand: [\"../otro/run\"]\n");
        let d = discover(&cfg_in(&root), Mode::Kiosk);
        assert!(d.specs.is_empty());
        assert!(d.rejected[0].reason.contains("sale de la carpeta"));
    }

    #[cfg(unix)]
    #[test]
    fn unix_permissions_and_exec_bit() {
        use std::os::unix::fs::PermissionsExt;
        let root = tmp("permisos");
        let dir = root.join("addons.d");
        fs::create_dir_all(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
        write_exec(&dir.join("ok.sh"), "#!/bin/sh\n");
        fs::write(dir.join("sinx.sh"), "#!/bin/sh\n").unwrap();
        fs::set_permissions(dir.join("sinx.sh"), fs::Permissions::from_mode(0o644)).unwrap();
        write_exec(&dir.join("abierto.sh"), "#!/bin/sh\n");
        fs::set_permissions(dir.join("abierto.sh"), fs::Permissions::from_mode(0o777)).unwrap();
        let d = discover(&cfg_in(&root), Mode::Kiosk);
        let ids: Vec<_> = d.specs.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, vec!["ok"]);
        assert_eq!(d.rejected.len(), 1);
        assert_eq!(d.rejected[0].id, "abierto");
        assert!(d.rejected[0].reason.contains("escribible"));
        assert!(d
            .notices
            .iter()
            .any(|n| n.contains("sinx.sh") && n.contains("bit de ejecución")));
        // Carpeta escribible por otros: no se ejecuta nada de ella
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o777)).unwrap();
        let d = discover(&cfg_in(&root), Mode::Kiosk);
        assert!(d.specs.is_empty());
        assert!(d.rejected[0].reason.contains("carpeta insegura"));
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn missing_required_bins_reject_with_clear_reason() {
        let root = tmp("bins");
        add_manifest(
            &root,
            "necesita",
            "id: necesita\napi: 1\ncommand: [\"./run\"]\nrequires: { bins: [smartctl, jq], apt: [smartmontools, jq] }\n",
        );
        add_manifest(
            &root,
            "sinreq",
            "id: sinreq\napi: 1\ncommand: [\"./run\"]\n",
        );
        let only_jq = |b: &str| b == "jq";
        let d = discover_with(&cfg_in(&root), Mode::Kiosk, &only_jq);
        let ids: Vec<_> = d.specs.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, vec!["sinreq"]);
        assert_eq!(d.rejected.len(), 1);
        assert_eq!(
            d.rejected[0].reason,
            "falta en PATH: smartctl (instalar: apt install smartmontools jq)"
        );
        assert!(d.notices.iter().any(|n| n.contains("falta en PATH")));
        let d = discover_with(&cfg_in(&root), Mode::Kiosk, &|_| true);
        assert_eq!(d.specs.len(), 2);
    }

    #[test]
    fn bin_lookup_uses_the_given_path() {
        let root = tmp("binpath");
        let name = if cfg!(windows) { "herr.exe" } else { "herr" };
        write_exec(&root.join(name), "x");
        let path = std::env::join_paths([root.clone()]).unwrap();
        assert!(bin_in("herr", Some(path.as_os_str())));
        assert!(!bin_in("otra", Some(path.as_os_str())));
        assert!(!bin_in("herr", None) && !bin_in("", Some(path.as_os_str())));
    }

    #[test]
    fn activation_sets_run_as_and_limits() {
        let root = tmp("runas");
        add_manifest(
            &root,
            "a",
            "id: a\napi: 1\ncommand: [\"./run\"]\nmax_memory_mb: 256\n",
        );
        fs::write(
            root.join("enabled/a.yaml"),
            "run_as: sentinux-addons\nmax_procs: 20\n",
        )
        .unwrap();
        add_manifest(&root, "b", "id: b\napi: 1\ncommand: [\"./run\"]\n");
        add_manifest(
            &root,
            "v",
            "id: v\napi: 1\nkind: view\nkey: g\ncommand: [\"./run\"]\nmax_memory_mb: 64\n",
        );
        let d = discover_with(&cfg_in(&root), Mode::Kiosk, &|_| true);
        let get = |id: &str| d.specs.iter().find(|s| s.id == id).unwrap();
        assert_eq!(get("a").run.run_as.as_deref(), Some("sentinux-addons"));
        assert_eq!(get("a").run.max_memory_mb, Some(256));
        assert_eq!(get("a").run.max_procs, Some(20));
        assert_eq!(
            get("b").run,
            RunOpts {
                run_as: None,
                max_memory_mb: Some(1024),
                max_procs: None
            }
        );
        assert_eq!(get("v").run.max_memory_mb, None, "las vistas no se limitan");
    }

    /// El id legado sale del nombre de archivo (`respaldo-nube.sh` → `respaldo-nube`):
    /// el addon v1 con el mismo id lo tapa (ver `precedence_...`).
    #[test]
    fn legacy_id_comes_from_file_stem_and_v1_replaces_it() {
        let root = tmp("migra");
        let dir = root.join("addons.d");
        fs::create_dir_all(&dir).unwrap();
        write_exec(&dir.join("respaldo-nube.sh"), "#!/bin/sh\n");
        write_exec(&dir.join("adguard.sh"), "#!/bin/sh\n");
        add_manifest(
            &root,
            "respaldo-nube",
            "id: respaldo-nube\napi: 1\ncommand: [\"./run\"]\n",
        );
        let d = discover_with(&cfg_in(&root), Mode::Kiosk, &|_| true);
        let by: HashMap<_, _> = d.specs.iter().map(|s| (s.id.as_str(), &s.origin)).collect();
        assert!(matches!(by["respaldo-nube"], Origin::Manifest(_)));
        assert!(matches!(by["adguard"], Origin::Legacy(_)));
        assert!(d.rejected.is_empty());
    }

    /// Copia `src` en `dst` con permisos de instalación (carpetas 755,
    /// archivos 644 o 755 si el original es ejecutable), sin depender de
    /// la umask con la que se clonó el repo.
    fn copy_installed(src: &Path, dst: &Path) {
        fs::create_dir_all(dst).unwrap();
        #[cfg(unix)]
        use std::os::unix::fs::PermissionsExt;
        #[cfg(unix)]
        fs::set_permissions(dst, fs::Permissions::from_mode(0o755)).unwrap();
        for entry in fs::read_dir(src).unwrap() {
            let entry = entry.unwrap();
            let (from, to) = (entry.path(), dst.join(entry.file_name()));
            if entry.file_type().unwrap().is_dir() {
                copy_installed(&from, &to);
                continue;
            }
            fs::copy(&from, &to).unwrap();
            #[cfg(unix)]
            {
                let exec = fs::metadata(&from).unwrap().permissions().mode() & 0o111 != 0;
                let mode = if exec { 0o755 } else { 0o644 };
                fs::set_permissions(&to, fs::Permissions::from_mode(mode)).unwrap();
            }
        }
    }

    /// Los addons de ejemplo del repo (addons/) validan contra este núcleo.
    /// Se validan copiados con los permisos con los que se instalan: un
    /// checkout con umask 002 deja el repo escribible por el grupo y la
    /// comprobación de seguridad (correcta en producción) lo rechazaría.
    #[test]
    fn repo_example_addons_are_valid() {
        let root = tmp("repo");
        let enabled = root.join("enabled");
        fs::create_dir_all(&enabled).unwrap();
        let catalog = root.join("catalog");
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("addons");
        for id in ["adguard", "demo-vista", "respaldo-nube", "restic", "smart"] {
            copy_installed(&repo.join(id), &catalog.join(id));
        }
        for id in ["adguard", "demo-vista", "respaldo-nube", "restic", "smart"] {
            fs::write(
                enabled.join(format!("{id}.yaml")),
                "# gestionado-por: sentinux-deploy
enabled: true
",
            )
            .unwrap();
        }
        let cfg = AddonsConfig {
            directory: root.join("sin-legado").display().to_string(),
            enabled_dir: enabled.display().to_string(),
            catalog_dir: catalog.display().to_string(),
            ..Default::default()
        };
        let d = discover_with(&cfg, Mode::Kiosk, &|_| true);
        assert!(d.rejected.is_empty(), "{:?}", d.rejected);
        let ids: Vec<_> = d.specs.iter().map(|s| (s.id.as_str(), s.kind)).collect();
        assert_eq!(
            ids,
            vec![
                ("adguard", AddonKind::Data),
                ("demo-vista", AddonKind::View),
                ("respaldo-nube", AddonKind::Data),
                ("restic", AddonKind::Data),
                ("smart", AddonKind::Data)
            ]
        );
        assert_eq!(d.specs[1].key, Some(ViewKey::Char('v')));
        assert_eq!(d.specs[0].interval, Duration::from_secs(60));
    }
}

#[cfg(test)]
mod path_tests {
    use super::effective_path;
    use std::ffi::OsString;

    #[test]
    fn sin_path_usa_el_mismo_por_defecto_que_la_ejecucion() {
        let esperado = if cfg!(unix) {
            OsString::from(crate::addons::exec::DEFAULT_PATH)
        } else {
            OsString::new()
        };
        assert_eq!(effective_path(None), esperado);
        assert_eq!(effective_path(Some(OsString::new())), esperado);
        assert_eq!(
            effective_path(Some(OsString::from("/opt/x"))),
            OsString::from("/opt/x")
        );
    }
}
