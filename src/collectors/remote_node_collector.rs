use crate::config::{RemoteNodesConfig, RemoteServerConfig};
use crate::models::remote_node::version_mismatch;
use crate::models::{AgentStatusPayload, RemoteNodeMetrics};
use chrono::Local;
use futures::stream::{self, StreamExt};
use reqwest::Client;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Tamaño máximo de una respuesta del agente que el kiosk acepta en memoria
pub const MAX_RESPONSE_BYTES: usize = 256 * 1024;
/// Nodos consultados a la vez
const MAX_CONCURRENT_NODES: usize = 8;
/// Techo del backoff para un nodo caído
const MAX_BACKOFF_SECS: u64 = 120;
/// Fallos seguidos que se toleran reintentando en cada tick antes de espaciar
const FREE_RETRIES: u32 = 2;

/// Normaliza la dirección de un agente a `http(s)://host:puerto` sin barra final.
pub fn base_url(address: &str) -> String {
    let trimmed = address.trim().trim_end_matches('/');
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else {
        format!("http://{}", trimmed)
    }
}

/// GET con `Authorization: Bearer` si el servidor tiene token configurado.
pub fn authorized_get(client: &Client, url: &str, token: Option<&str>) -> reqwest::RequestBuilder {
    let req = client.get(url);
    match token.filter(|t| !t.is_empty()) {
        Some(t) => req.bearer_auth(t),
        None => req,
    }
}

/// Por qué falló la lectura acotada de una respuesta
#[derive(Debug)]
pub enum ReadError {
    /// La respuesta supera el tope
    TooLarge,
    Timeout,
    Other,
}

/// Lee el cuerpo por trozos con un tope de `cap` bytes (no confía en Content-Length).
pub async fn read_capped(mut resp: reqwest::Response, cap: usize) -> Result<Vec<u8>, ReadError> {
    if resp.content_length().is_some_and(|n| n > cap as u64) {
        return Err(ReadError::TooLarge);
    }
    let mut body = Vec::new();
    loop {
        match resp.chunk().await {
            Ok(Some(chunk)) => {
                if body.len() + chunk.len() > cap {
                    return Err(ReadError::TooLarge);
                }
                body.extend_from_slice(&chunk);
            }
            Ok(None) => return Ok(body),
            Err(e) if e.is_timeout() => return Err(ReadError::Timeout),
            Err(_) => return Err(ReadError::Other),
        }
    }
}

/// Espera antes de volver a consultar un nodo tras `fails` fallos seguidos.
/// Los primeros fallos reintentan en el siguiente tick; luego crece al doble
/// (2·base, 4·base…) hasta 120 s, con ±20 % de jitter (`jitter` en 0.0..1.0).
pub fn backoff_delay(fails: u32, base_secs: u64, jitter: f64) -> Duration {
    if fails <= FREE_RETRIES {
        return Duration::ZERO;
    }
    let exp = (fails - FREE_RETRIES).min(16);
    let secs = base_secs
        .max(1)
        .saturating_mul(1u64 << exp)
        .min(MAX_BACKOFF_SECS) as f64;
    Duration::from_secs_f64(secs * (0.8 + 0.4 * jitter.clamp(0.0, 1.0)))
}

/// Jitter barato sin dependencias: los nanosegundos del reloj.
fn jitter_unit() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| (d.subsec_nanos() % 1000) as f64 / 1000.0)
        .unwrap_or(0.5)
}

#[derive(Debug, Clone, Copy)]
struct NodeBackoff {
    fails: u32,
    next_try: Instant,
}

pub struct RemoteNodeCollector {
    client: Client,
    config: RemoteNodesConfig,
    /// Backoff por id de nodo caído
    backoff: Mutex<HashMap<String, NodeBackoff>>,
}

impl RemoteNodeCollector {
    pub fn new(config: RemoteNodesConfig) -> Self {
        let timeout = Duration::from_millis(config.timeout_ms.max(200));
        let client = Client::builder()
            .timeout(timeout)
            .connect_timeout(Duration::from_millis(timeout.as_millis().min(800) as u64))
            // Los agentes están en la red privada: nunca por un proxy del entorno
            .no_proxy()
            // Un agente nunca redirige: seguir un 3xx permitiría mandar al kiosk a otra URL
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap_or_else(|_| Client::new());

        Self {
            client,
            config,
            backoff: Mutex::new(HashMap::new()),
        }
    }

    pub async fn collect(&self, existing_metrics: &[RemoteNodeMetrics]) -> Vec<RemoteNodeMetrics> {
        if !self.config.enabled || self.config.servers.is_empty() {
            return Vec::new();
        }

        // Se materializa en un Vec: con un iterador perezoso de closures que
        // toman `&self`, rustc no puede probar que el futuro es `Send` para
        // todo lifetime (falla al hacer tokio::spawn desde runtime.rs).
        let tasks: Vec<_> = self
            .config
            .servers
            .iter()
            .enumerate()
            .map(|(idx, server_cfg)| {
                let client = self.client.clone();
                let server = server_cfg.clone();
                let prev_state = existing_metrics.iter().find(|n| n.id == server.id).cloned();

                async move {
                    if let Some(wait) = self.backoff_remaining(&server.id) {
                        return (idx, Self::skipped(server, prev_state, wait));
                    }
                    let mut metrics = Self::fetch_single_node(client, server, prev_state).await;
                    self.record_result(&mut metrics);
                    (idx, metrics)
                }
            })
            .collect();

        // Concurrencia acotada; se devuelve en el orden de la configuración
        let mut results: Vec<_> = stream::iter(tasks)
            .buffer_unordered(MAX_CONCURRENT_NODES)
            .collect()
            .await;
        results.sort_by_key(|(idx, _)| *idx);
        results.into_iter().map(|(_, m)| m).collect()
    }

    /// Tiempo que falta para volver a consultar un nodo en backoff.
    fn backoff_remaining(&self, id: &str) -> Option<Duration> {
        let map = self.backoff.lock().ok()?;
        let b = map.get(id)?;
        let left = b.next_try.saturating_duration_since(Instant::now());
        (!left.is_zero()).then_some(left)
    }

    /// Actualiza el backoff según el resultado y anota "reintento en N s".
    fn record_result(&self, metrics: &mut RemoteNodeMetrics) {
        let Ok(mut map) = self.backoff.lock() else {
            return;
        };
        if metrics.is_online {
            map.remove(&metrics.id);
            metrics.retry_in_secs = None;
            return;
        }
        let fails = map.get(&metrics.id).map_or(0, |b| b.fails) + 1;
        let delay = backoff_delay(fails, self.config.update_interval_sec, jitter_unit());
        map.insert(
            metrics.id.clone(),
            NodeBackoff {
                fails,
                next_try: Instant::now() + delay,
            },
        );
        metrics.retry_in_secs = (!delay.is_zero()).then(|| delay.as_secs().max(1));
    }

    /// Nodo en backoff: no se consulta; se conserva el último estado con la cuenta atrás.
    fn skipped(
        server: RemoteServerConfig,
        prev: Option<RemoteNodeMetrics>,
        wait: Duration,
    ) -> RemoteNodeMetrics {
        let mut m = prev.unwrap_or_else(|| {
            RemoteNodeMetrics::new_offline(
                server.id,
                server.name,
                server.address,
                server.alert_on_disconnect,
            )
        });
        m.is_online = false;
        m.latency_ms = None;
        m.retry_in_secs = Some(wait.as_secs().max(1));
        m
    }

    /// Nodo que no respondió: conserva las últimas métricas (obsoletas, porque
    /// `is_online = false`) y la versión que anunció.
    fn failed(
        server: RemoteServerConfig,
        prev: Option<RemoteNodeMetrics>,
        message: String,
    ) -> RemoteNodeMetrics {
        let (last_seen, system, disks, protocol, agent_version, version_warning, addons) =
            match prev {
                Some(p) => (
                    p.last_seen,
                    p.system,
                    p.disks,
                    p.protocol,
                    p.agent_version,
                    p.version_warning,
                    p.addons,
                ),
                None => (None, None, Vec::new(), 0, String::new(), None, Vec::new()),
            };
        RemoteNodeMetrics {
            id: server.id,
            name: server.name,
            address: server.address,
            is_online: false,
            latency_ms: None,
            last_seen,
            error_message: Some(message),
            alert_on_disconnect: server.alert_on_disconnect,
            system,
            disks,
            protocol,
            agent_version,
            version_warning,
            retry_in_secs: None,
            addons,
        }
    }

    async fn fetch_single_node(
        client: Client,
        server: RemoteServerConfig,
        prev_state: Option<RemoteNodeMetrics>,
    ) -> RemoteNodeMetrics {
        let target_url = format!("{}/api/status", base_url(&server.address));
        let start = Instant::now();

        let response = match authorized_get(&client, &target_url, server.token.as_deref())
            .send()
            .await
        {
            Ok(r) => r,
            Err(e) => {
                let msg = if e.is_timeout() {
                    "Tiempo de espera agotado (Timeout)"
                } else {
                    "Sin conexión (Host inalcanzable)"
                };
                return Self::failed(server, prev_state, msg.to_string());
            }
        };

        if response.status() == reqwest::StatusCode::UNAUTHORIZED {
            return Self::failed(
                server,
                prev_state,
                "Token inválido o ausente (HTTP 401)".to_string(),
            );
        }
        if !response.status().is_success() {
            let msg = format!("HTTP {}", response.status());
            return Self::failed(server, prev_state, msg);
        }

        let latency = start.elapsed().as_secs_f64() * 1000.0;
        let body = match read_capped(response, MAX_RESPONSE_BYTES).await {
            Ok(b) => b,
            Err(ReadError::TooLarge) => {
                return Self::failed(
                    server,
                    prev_state,
                    "Respuesta demasiado grande (>256 KB)".to_string(),
                )
            }
            Err(ReadError::Timeout) => {
                return Self::failed(
                    server,
                    prev_state,
                    "Tiempo de espera agotado (Timeout)".to_string(),
                )
            }
            Err(ReadError::Other) => {
                return Self::failed(server, prev_state, "Error leyendo la respuesta".to_string())
            }
        };
        match serde_json::from_slice::<AgentStatusPayload>(&body).map(AgentStatusPayload::sanitized)
        {
            Ok(payload) => RemoteNodeMetrics {
                id: server.id,
                name: server.name,
                address: server.address,
                is_online: true,
                latency_ms: Some(latency),
                last_seen: Some(Local::now()),
                error_message: None,
                alert_on_disconnect: server.alert_on_disconnect,
                system: Some(payload.system),
                disks: payload.disks,
                version_warning: version_mismatch(payload.protocol, &payload.agent_version),
                protocol: payload.protocol,
                agent_version: payload.agent_version,
                retry_in_secs: None,
                addons: payload.addons,
            },
            Err(e) => {
                // El error de serde puede citar texto recibido: se limpia y se acota
                let mut msg = format!("Error JSON: {e}");
                crate::models::clean_text(&mut msg, 160);
                Self::failed(server, prev_state, msg)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{agent_version, PROTOCOL_VERSION};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    /// Servidor mínimo: atiende `n` conexiones con la misma respuesta y termina.
    async fn serve(body: Vec<u8>, n: usize) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            for _ in 0..n {
                let Ok((mut s, _)) = listener.accept().await else {
                    return;
                };
                let mut buf = [0u8; 1024];
                let _ = s.read(&mut buf).await;
                let head = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n";
                let _ = s.write_all(head.as_bytes()).await;
                let _ = s.write_all(&body).await;
                let _ = s.shutdown().await;
            }
        });
        format!("http://{addr}")
    }

    fn cfg(address: String) -> RemoteNodesConfig {
        RemoteNodesConfig {
            enabled: true,
            update_interval_sec: 5,
            timeout_ms: 1500,
            servers: vec![RemoteServerConfig {
                id: "o".into(),
                name: "Nodo3".into(),
                address,
                alert_on_disconnect: true,
                token: None,
            }],
        }
    }

    #[test]
    fn backoff_grows_with_jitter_and_is_capped() {
        assert_eq!(backoff_delay(1, 5, 0.5), Duration::ZERO);
        assert_eq!(backoff_delay(2, 5, 0.5), Duration::ZERO);
        assert_eq!(backoff_delay(3, 5, 0.5), Duration::from_secs(10));
        assert_eq!(backoff_delay(4, 5, 0.5), Duration::from_secs(20));
        assert_eq!(backoff_delay(5, 5, 0.5), Duration::from_secs(40));
        assert_eq!(backoff_delay(3, 5, 0.0), Duration::from_secs(8));
        assert_eq!(backoff_delay(3, 5, 1.0), Duration::from_secs(12));
        assert!(backoff_delay(60, 5, 1.0) <= Duration::from_secs(144));
        assert!(backoff_delay(60, 5, 0.5) >= Duration::from_secs(120));
    }

    #[tokio::test]
    async fn read_capped_rejects_oversized_bodies() {
        let url = serve(vec![b'x'; MAX_RESPONSE_BYTES + 10], 2).await;
        let client = Client::builder().no_proxy().build().unwrap();
        let resp = client.get(&url).send().await.unwrap();
        assert!(matches!(
            read_capped(resp, MAX_RESPONSE_BYTES).await,
            Err(ReadError::TooLarge)
        ));
        let resp = client.get(&url).send().await.unwrap();
        let ok = read_capped(resp, MAX_RESPONSE_BYTES + 10).await.unwrap();
        assert_eq!(ok.len(), MAX_RESPONSE_BYTES + 10);
    }

    #[tokio::test]
    async fn oversized_status_is_an_error_not_a_crash() {
        let url = serve(vec![b' '; MAX_RESPONSE_BYTES + 1], 1).await;
        let c = RemoteNodeCollector::new(cfg(url));
        let out = c.collect(&[]).await;
        assert!(!out[0].is_online);
        assert!(out[0].error_message.as_deref().unwrap().contains("grande"));
    }

    #[tokio::test]
    async fn down_node_keeps_stale_metrics_and_backs_off() {
        let body = include_bytes!("../models/fixtures/status_f421217.json").to_vec();
        let url = serve(body, 1).await;
        let c = RemoteNodeCollector::new(cfg(url));

        let first = c.collect(&[]).await;
        assert!(first[0].is_online);
        assert_eq!(first[0].system.as_ref().unwrap().hostname, "nodo3");
        assert!(first[0].version_warning.is_some());

        let second = c.collect(&first).await;
        assert!(!second[0].is_online);
        assert!(second[0].is_stale());
        assert_eq!(second[0].system.as_ref().unwrap().hostname, "nodo3");
        assert!(second[0].last_seen.is_some());
        assert_eq!(second[0].retry_in_secs, None);

        let mut cur = second;
        for _ in 0..2 {
            cur = c.collect(&cur).await;
        }
        let retry = cur[0]
            .retry_in_secs
            .expect("debe haber reintento programado");
        assert!(retry >= 1);
        assert!(cur[0].note().unwrap().contains("reintento en"));
        let skipped = c.collect(&cur).await;
        assert!(skipped[0].is_stale());
        assert!(skipped[0].retry_in_secs.is_some());
    }

    #[tokio::test]
    async fn results_keep_config_order_with_many_nodes() {
        let mut config = cfg("http://127.0.0.1:1".into());
        config.servers = (0..20)
            .map(|i| RemoteServerConfig {
                id: format!("n{i}"),
                name: format!("N{i}"),
                address: "127.0.0.1:1".into(),
                alert_on_disconnect: false,
                token: None,
            })
            .collect();
        let c = RemoteNodeCollector::new(config);
        let out = c.collect(&[]).await;
        let ids: Vec<_> = out.iter().map(|m| m.id.clone()).collect();
        let expected: Vec<_> = (0..20).map(|i| format!("n{i}")).collect();
        assert_eq!(ids, expected);
    }

    struct Parsed {
        protocol: u32,
        agent_version: String,
        version_warning: Option<String>,
        addons: usize,
    }

    fn parse_status(json: &[u8]) -> Parsed {
        let p = serde_json::from_slice::<AgentStatusPayload>(json)
            .expect("el payload debe parsear")
            .sanitized();
        Parsed {
            version_warning: version_mismatch(p.protocol, &p.agent_version),
            protocol: p.protocol,
            agent_version: p.agent_version,
            addons: p.addons.len(),
        }
    }

    #[test]
    fn contract_old_agent_without_protocol_fields_warns() {
        let m = parse_status(include_bytes!("../models/fixtures/status_f421217.json"));
        assert_eq!(m.protocol, 0);
        assert!(m.agent_version.is_empty());
        assert_eq!(m.addons, 0);
        assert!(m.version_warning.unwrap().contains("sin versión"));
    }

    #[test]
    fn contract_current_agent_payload_has_no_warning() {
        let cur = AgentStatusPayload {
            system: Default::default(),
            disks: vec![],
            timestamp: 1,
            protocol: PROTOCOL_VERSION,
            agent_version: agent_version(),
            addons: vec![],
        };
        let json = serde_json::to_vec(&cur).unwrap();
        let m = parse_status(&json);
        assert_eq!(m.protocol, PROTOCOL_VERSION);
        assert!(m.version_warning.is_none());
    }

    #[test]
    fn contract_future_agent_with_extra_fields_warns_but_parses() {
        let json = format!(
            r#"{{"system":{{}},"disks":[],"timestamp":1,"protocol":{},"agent_version":"99.0.0","campo_nuevo":{{"x":1}}}}"#,
            PROTOCOL_VERSION + 1
        );
        let m = parse_status(json.as_bytes());
        assert!(m.version_warning.unwrap().contains("protocolo"));
    }

    #[test]
    fn contract_protocol_ok_but_missing_agent_version_has_no_warning() {
        let json = format!(r#"{{"protocol":{PROTOCOL_VERSION}}}"#);
        assert!(parse_status(json.as_bytes()).version_warning.is_none());
    }
}
