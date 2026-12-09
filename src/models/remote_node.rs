use crate::models::{AddonData, DiskMetrics, SystemMetrics};
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};

/// Agent <-> kiosk protocol version. Bump it only for breaking changes (new
/// optional fields do NOT bump it).
pub const PROTOCOL_VERSION: u32 = 1;

/// Program version announced by the agent. This is the single place it is read.
pub fn agent_version() -> String {
    // `0.2.1+<sha12>`: identifies the exact build (build.rs / version.rs).
    crate::version::version_string()
}

/// Payload returned by the HTTP agent on a monitored node.
/// Every field has `default`: an older agent (without `protocol`/`agent_version`)
/// or a newer one (extra fields, ignored by serde) is still readable.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentStatusPayload {
    #[serde(default)]
    pub system: SystemMetrics,
    #[serde(default)]
    pub disks: Vec<DiskMetrics>,
    #[serde(default)]
    pub timestamp: i64,
    /// Protocol version (0 = agent predating versioning).
    #[serde(default)]
    pub protocol: u32,
    /// Agent version (empty = agent predating versioning).
    #[serde(default)]
    pub agent_version: String,
    /// `kind: data` addons of the agent's host (optional, does not bump `protocol`).
    /// Not serialised when empty, so without addons the JSON is unchanged.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub addons: Vec<AddonData>,
}

/// Remote addons accepted per node (the rest are dropped).
pub const MAX_REMOTE_ADDONS: usize = 16;

/// Response of `GET /api/version`.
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

/// Mismatch warning text for an agent, or `None` if it matches.
pub fn version_mismatch(protocol: u32, their_version: &str) -> Option<String> {
    if protocol != PROTOCOL_VERSION {
        return Some(if protocol == 0 {
            "agent without protocol version".to_string()
        } else {
            format!("protocol {protocol} (kiosk {PROTOCOL_VERSION})")
        });
    }
    let mine = agent_version();
    if !their_version.is_empty() && their_version != mine {
        return Some(format!("agent v{their_version} (kiosk v{mine})"));
    }
    None
}

/// Removes control characters (ESC, CR, BEL...) from text received over the
/// network, so a remote agent cannot move the cursor or alter the terminal.
pub(crate) fn strip_control(s: &mut String) {
    if s.chars().any(is_unsafe_char) {
        s.retain(|c| !is_unsafe_char(c));
    }
}

/// Control or invisible/bidirectional character usable to spoof on-screen text
/// (ZWSP..RLM, LRE..RLO, LS/PS, bidi isolates, BOM and tag characters).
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
    /// Cleans every text of the payload before it is shown on screen.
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

    /// Legacy kiosk/agent struct (f421217): no `protocol` nor `agent_version`.
    #[derive(Debug, Deserialize)]
    struct LegacyPayload {
        system: SystemMetrics,
        disks: Vec<DiskMetrics>,
        timestamp: i64,
    }

    /// Frozen response of an f421217 agent (no versioning).
    const OLD_STATUS_JSON: &str = include_str!("fixtures/status_f421217.json");

    #[test]
    fn old_agent_json_deserializes_in_new_kiosk() {
        let p: AgentStatusPayload = serde_json::from_str(OLD_STATUS_JSON).unwrap();
        assert_eq!(p.protocol, 0);
        assert_eq!(p.agent_version, "");
        assert_eq!(p.system.hostname, "nodo3");
        assert_eq!(p.disks.len(), 1);
        assert_eq!(p.timestamp, 1793000000);
        // An unversioned agent produces a mismatch warning.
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
        // Unknown and missing fields in the system model do not break parsing.
        let future = r#"{"system":{"hostname":"x","new":1},"disks":[{"label":"d","extra":true}],"protocol":2,"thing":[1]}"#;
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
            .contains("protocol"));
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
        payload.system.hostname = "server-ñandú".to_string();
        assert_eq!(payload.sanitized().system.hostname, "server-ñandú");
    }
}

/// State and metrics of a remote node on the main monitor.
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

    // Remote node metrics (when online).
    pub system: Option<SystemMetrics>,
    pub disks: Vec<DiskMetrics>,

    // Remote agent versioning (0 / empty = unknown).
    #[serde(default)]
    pub protocol: u32,
    #[serde(default)]
    pub agent_version: String,
    /// Protocol or version mismatch warning against the kiosk.
    #[serde(default)]
    pub version_warning: Option<String>,
    /// Seconds until the next retry of a down node (backoff).
    #[serde(default)]
    pub retry_in_secs: Option<u64>,
    /// Data addons exported by the node's agent.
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
            error_message: Some("Waiting for connection...".to_string()),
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

    /// Discreet UI note: version mismatch and/or pending retry.
    pub fn note(&self) -> Option<String> {
        let retry = self
            .retry_in_secs
            .filter(|_| !self.is_online)
            .map(|s| format!("retry in {s} s"));
        match (self.version_warning.as_ref(), retry) {
            (Some(w), Some(r)) => Some(format!("{w} · {r}")),
            (Some(w), None) => Some(w.clone()),
            (None, r) => r,
        }
    }

    /// There are stored metrics but the node did not answer: shown as stale.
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
        self.system.as_ref().map_or(0.0, |s| s.cpu_global_usage)
    }

    pub fn ram_percent(&self) -> f32 {
        self.system.as_ref().map_or(0.0, |s| s.ram_used_percent)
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
