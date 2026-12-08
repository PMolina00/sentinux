use crate::models::{AddonData, DiskMetrics, SystemMetrics};
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};

/// Versión del protocolo agente <-> kiosk. Súbela solo cuando un cambio rompa la
/// compatibilidad (campos nuevos opcionales NO la suben).
pub const PROTOCOL_VERSION: u32 = 1;

/// Versión del programa que anuncia el agente. Único punto donde se lee: si más
/// adelante se añade el commit (build.rs / src/version.rs), se cambia solo aquí.
pub fn agent_version() -> String {
    // `0.2.1+<sha12>`: identifica el build exacto (build.rs / version.rs)
    crate::version::version_string()
}

/// Payload devuelto por el agente HTTP en el servidor secundario.
/// Todo campo lleva `default`: un agente viejo (sin `protocol`/`agent_version`)
/// o más nuevo (campos extra, que serde ignora) sigue siendo legible.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentStatusPayload {
    #[serde(default)]
    pub system: SystemMetrics,
    #[serde(default)]
    pub disks: Vec<DiskMetrics>,
    #[serde(default)]
    pub timestamp: i64,
    /// Versión del protocolo (0 = agente anterior al versionado)
    #[serde(default)]
    pub protocol: u32,
    /// Versión del agente (vacío = agente anterior al versionado)
    #[serde(default)]
    pub agent_version: String,
    /// Addons `kind: data` del host del agente (opcional, no sube `protocol`).
    /// Vacío no se serializa: sin addons el JSON es idéntico al de antes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub addons: Vec<AddonData>,
}

/// Addons remotos que se aceptan por nodo (el resto se descarta).
pub const MAX_REMOTE_ADDONS: usize = 16;

/// Respuesta de `GET /api/version`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VersionInfo {
    #[serde(default)]
    pub protocol: u32,
    #[serde(default)]
    pub agent_version: String,
}

impl VersionInfo {
    pub fn current() -> Self {
        Self {
            protocol: PROTOCOL_VERSION,
            agent_version: agent_version(),
        }
    }
}

/// Texto del aviso de desajuste con un agente, o `None` si coincide.
pub fn version_mismatch(protocol: u32, their_version: &str) -> Option<String> {
    if protocol != PROTOCOL_VERSION {
        return Some(if protocol == 0 {
            "agente sin versión de protocolo".to_string()
        } else {
            format!("protocolo {protocol} (kiosk {PROTOCOL_VERSION})")
        });
    }
    let mine = agent_version();
    if !their_version.is_empty() && their_version != mine {
        return Some(format!("agente v{their_version} (kiosk v{mine})"));
    }
    None
}

/// Quita caracteres de control (ESC, CR, BEL...) de un texto recibido por red,
/// para que un agente remoto no pueda mover el cursor ni alterar la terminal.
pub(crate) fn strip_control(s: &mut String) {
    if s.chars().any(is_unsafe_char) {
        s.retain(|c| !is_unsafe_char(c));
    }
}

/// Control o invisible/bidireccional que sirve para falsificar texto en pantalla
/// (ZWSP..RLM, LRE..RLO, LS/PS, aislantes bidi, BOM y caracteres de etiqueta).
pub(crate) fn is_unsafe_char(c: char) -> bool {
    c.is_control()
        || matches!(c,
            '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2028}'..='\u{2029}'
            | '\u{2066}'..='\u{2069}'
            | '\u{FEFF}'
            | '\u{E0000}'..='\u{E007F}')
}

impl AgentStatusPayload {
    /// Limpia todos los textos del payload antes de mostrarlos en pantalla.
    pub fn sanitized(mut self) -> Self {
        let sys = &mut self.system;
        strip_control(&mut sys.hostname);
        strip_control(&mut sys.os_name);
        strip_control(&mut sys.kernel_version);
        for core in &mut sys.cpu_cores {
            strip_control(&mut core.name);
        }
        for c in &mut sys.docker_containers {
            strip_control(&mut c.name);
            strip_control(&mut c.compose_project);
            strip_control(&mut c.status);
        }
        for p in &mut sys.top_processes {
            strip_control(&mut p.name);
        }
        for d in &mut self.disks {
            strip_control(&mut d.label);
            strip_control(&mut d.mount_point);
            strip_control(&mut d.status_text);
        }
        crate::models::clean_text(&mut self.agent_version, 48);
        self.addons.truncate(MAX_REMOTE_ADDONS);
        for a in &mut self.addons {
            a.sanitize();
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitized_strips_escape_sequences_from_remote_strings() {
        let mut payload = AgentStatusPayload {
            system: SystemMetrics::default(),
            disks: Vec::new(),
            timestamp: 0,
            protocol: 0,
            agent_version: String::new(),
            addons: Vec::new(),
        };
        payload.system.hostname = "evil\x1b[2J\x1b]0;pwned\x07host".to_string();
        payload.system.docker_containers.push(Default::default());
        payload.system.docker_containers[0].name = "web\r\n".to_string();

        let clean = payload.sanitized();
        assert_eq!(clean.system.hostname, "evil[2J]0;pwnedhost");
        assert_eq!(clean.system.docker_containers[0].name, "web");
    }

    /// Estructura del kiosk/agente viejo (f421217): sin `protocol` ni `agent_version`.
    #[derive(Debug, Deserialize)]
    struct LegacyPayload {
        system: SystemMetrics,
        disks: Vec<DiskMetrics>,
        timestamp: i64,
    }

    /// Respuesta congelada de un agente f421217 (sin versionado).
    const OLD_STATUS_JSON: &str = include_str!("fixtures/status_f421217.json");

    #[test]
    fn old_agent_json_deserializes_in_new_kiosk() {
        let p: AgentStatusPayload = serde_json::from_str(OLD_STATUS_JSON).unwrap();
        assert_eq!(p.protocol, 0);
        assert_eq!(p.agent_version, "");
        assert_eq!(p.system.hostname, "nodo3");
        assert_eq!(p.disks.len(), 1);
        assert_eq!(p.timestamp, 1793000000);
        // Un agente sin versionado produce aviso de desajuste
        assert!(version_mismatch(p.protocol, &p.agent_version).is_some());
    }

    #[test]
    fn new_agent_json_deserializes_in_old_structs() {
        let mut p: AgentStatusPayload = serde_json::from_str(OLD_STATUS_JSON).unwrap();
        p.protocol = PROTOCOL_VERSION;
        p.agent_version = agent_version();
        let json = serde_json::to_string(&p).unwrap();
        assert!(json.contains("\"protocol\":1"));
        let old: LegacyPayload = serde_json::from_str(&json).unwrap();
        assert_eq!(old.system.hostname, "nodo3");
        assert_eq!(old.disks.len(), 1);
        assert_eq!(old.timestamp, 1793000000);
        // Campos desconocidos y faltantes en el modelo del sistema no rompen
        let future = r#"{"system":{"hostname":"x","nuevo":1},"disks":[{"label":"d","extra":true}],"protocol":2,"cosa":[1]}"#;
        let p: AgentStatusPayload = serde_json::from_str(future).unwrap();
        assert_eq!(p.protocol, 2);
        assert_eq!(p.system.hostname, "x");
        assert_eq!(p.disks[0].label, "d");
    }

    #[test]
    fn version_mismatch_rules() {
        assert_eq!(version_mismatch(PROTOCOL_VERSION, &agent_version()), None);
        assert_eq!(version_mismatch(PROTOCOL_VERSION, ""), None);
        assert!(version_mismatch(PROTOCOL_VERSION + 1, "9.9.9")
            .unwrap()
            .contains("protocolo"));
        assert!(version_mismatch(PROTOCOL_VERSION, "0.0.1")
            .unwrap()
            .contains("0.0.1"));
    }

    #[test]
    fn strip_control_drops_invisible_and_bidi_chars() {
        let mut s = "a\u{200B}b\u{202E}c\u{2028}d\u{2066}e\u{FEFF}f\u{E0041}g\u{200F}h".to_string();
        strip_control(&mut s);
        assert_eq!(s, "abcdefgh");
        let mut ok = "ñandú — ok ✓".to_string();
        strip_control(&mut ok);
        assert_eq!(ok, "ñandú — ok ✓");
    }

    #[test]
    fn sanitized_keeps_unicode_text() {
        let mut payload = AgentStatusPayload {
            system: SystemMetrics::default(),
            disks: Vec::new(),
            timestamp: 0,
            protocol: 0,
            agent_version: String::new(),
            addons: Vec::new(),
        };
        payload.system.hostname = "servidor-ñandú".to_string();
        assert_eq!(payload.sanitized().system.hostname, "servidor-ñandú");
    }
}

/// Estado y métricas de un nodo remoto en el monitor principal
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteNodeMetrics {
    pub id: String,
    pub name: String,
    pub address: String,
    pub is_online: bool,
    pub latency_ms: Option<f64>,
    pub last_seen: Option<DateTime<Local>>,
    pub error_message: Option<String>,
    pub alert_on_disconnect: bool,

    // Métricas del nodo remoto (cuando está online)
    pub system: Option<SystemMetrics>,
    pub disks: Vec<DiskMetrics>,

    // Versionado del agente remoto (0 / vacío = desconocido)
    #[serde(default)]
    pub protocol: u32,
    #[serde(default)]
    pub agent_version: String,
    /// Aviso de desajuste de protocolo o versión con el kiosk
    #[serde(default)]
    pub version_warning: Option<String>,
    /// Segundos hasta el próximo reintento de un nodo caído (backoff)
    #[serde(default)]
    pub retry_in_secs: Option<u64>,
    /// Addons de datos que exporta el agente del nodo
    #[serde(default)]
    pub addons: Vec<AddonData>,
}

impl RemoteNodeMetrics {
    pub fn new_offline(
        id: String,
        name: String,
        address: String,
        alert_on_disconnect: bool,
    ) -> Self {
        Self {
            id,
            name,
            address,
            is_online: false,
            latency_ms: None,
            last_seen: None,
            error_message: Some("Esperando conexión...".to_string()),
            alert_on_disconnect,
            system: None,
            disks: Vec::new(),
            protocol: 0,
            agent_version: String::new(),
            version_warning: None,
            retry_in_secs: None,
            addons: Vec::new(),
        }
    }

    /// Aviso discreto para la UI: desajuste de versión y/o reintento pendiente.
    pub fn note(&self) -> Option<String> {
        let retry = self
            .retry_in_secs
            .filter(|_| !self.is_online)
            .map(|s| format!("reintento en {s} s"));
        match (self.version_warning.as_ref(), retry) {
            (Some(w), Some(r)) => Some(format!("{w} · {r}")),
            (Some(w), None) => Some(w.clone()),
            (None, r) => r,
        }
    }

    /// Hay métricas guardadas pero el nodo no respondió: se muestran como obsoletas.
    pub fn is_stale(&self) -> bool {
        !self.is_online && self.system.is_some()
    }

    pub fn hostname(&self) -> &str {
        if let Some(ref sys) = self.system {
            &sys.hostname
        } else {
            &self.name
        }
    }

    pub fn uptime_formatted(&self) -> String {
        if let Some(ref sys) = self.system {
            sys.format_uptime()
        } else {
            "N/A".to_string()
        }
    }

    pub fn cpu_percent(&self) -> f32 {
        self.system
            .as_ref()
            .map(|s| s.cpu_global_usage)
            .unwrap_or(0.0)
    }

    pub fn ram_percent(&self) -> f32 {
        self.system
            .as_ref()
            .map(|s| s.ram_used_percent)
            .unwrap_or(0.0)
    }

    pub fn ram_used_formatted(&self) -> String {
        if let Some(ref sys) = self.system {
            format!(
                "{:.2} GB / {:.2} GB",
                sys.ram_used_bytes as f64 / (1024.0 * 1024.0 * 1024.0),
                sys.ram_total_bytes as f64 / (1024.0 * 1024.0 * 1024.0)
            )
        } else {
            "-".to_string()
        }
    }
}
