use crate::collectors::remote_node_collector::{
    authorized_get, base_url, read_capped as read_capped_feed, ReadError, MAX_RESPONSE_BYTES,
};
use crate::config::{AssistantConfig, RemoteNodesConfig};
use crate::models::remote_node::is_unsafe_char;
use crate::models::{AssistantFeed, AssistantState};
use chrono::Local;
use reqwest::Client;
use std::time::Duration;

/// Pide el feed del asistente (/api/feed) al agente del nodo configurado.
pub struct FeedCollector {
    client: Client,
    url: Option<String>,
    token: Option<String>,
}

impl FeedCollector {
    pub fn new(assistant: &AssistantConfig, remote: &RemoteNodesConfig) -> Self {
        let server = remote
            .servers
            .iter()
            .find(|s| assistant.enabled && s.id == assistant.node_id);
        let timeout = Duration::from_millis(remote.timeout_ms.max(500) * 2);
        let client = Client::builder()
            .timeout(timeout)
            .connect_timeout(Duration::from_millis(800))
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap_or_else(|_| Client::new());
        Self {
            client,
            url: server.map(|s| format!("{}/api/feed", base_url(&s.address))),
            token: server.and_then(|s| s.token.clone()),
        }
    }

    pub fn is_configured(&self) -> bool {
        self.url.is_some()
    }

    /// Actualiza el estado; ante un error conserva el último feed válido.
    pub async fn collect(&self, prev: &AssistantState) -> AssistantState {
        let mut state = prev.clone();
        let Some(url) = self.url.as_deref() else {
            state.error = Some("Asistente sin nodo configurado (assistant.node_id)".to_string());
            return state;
        };
        state.last_fetch = Some(Local::now());

        let result = match authorized_get(&self.client, url, self.token.as_deref())
            .send()
            .await
        {
            Ok(resp) if resp.status() == reqwest::StatusCode::UNAUTHORIZED => {
                Err("Token inválido o ausente (HTTP 401)".to_string())
            }
            Ok(resp) if resp.status() == reqwest::StatusCode::NOT_FOUND => {
                Err("El agente no tiene feed (HTTP 404)".to_string())
            }
            Ok(resp) if !resp.status().is_success() => Err(format!("HTTP {}", resp.status())),
            Ok(resp) => match read_capped_feed(resp, MAX_RESPONSE_BYTES).await {
                Ok(bytes) => AssistantFeed::parse(&String::from_utf8_lossy(&bytes))
                    .map_err(|e| format!("Feed inválido: {e}")),
                Err(ReadError::TooLarge) => Err("Feed demasiado grande (>256 KB)".to_string()),
                Err(ReadError::Timeout) => Err("Tiempo de espera agotado (Timeout)".to_string()),
                Err(ReadError::Other) => Err("Error leyendo el feed".to_string()),
            },
            Err(e) if e.is_timeout() => Err("Tiempo de espera agotado (Timeout)".to_string()),
            Err(_) => Err("Sin conexión con el agente del asistente".to_string()),
        };

        match result {
            Ok(feed) => {
                state.feed = Some(feed);
                state.error = None;
            }
            Err(e) => state.error = Some(e),
        }
        state
    }
}

/// Máximo de caracteres de una pregunta (el agente también lo valida)
pub const ASK_MAX_CHARS: usize = 500;
/// Espera máxima de una respuesta de OpenClaw
pub const ASK_TIMEOUT: Duration = Duration::from_secs(100);
const ANSWER_MAX_CHARS: usize = 8 * 1024;
/// Máximo de bytes que se leen de la respuesta de /api/ask
const MAX_ASK_RESPONSE_BYTES: usize = 64 * 1024;
/// Aviso cuando falta `assistant.write_token`
pub const WRITE_DISABLED_MSG: &str = "acciones deshabilitadas: falta assistant.write_token";

/// Cliente de las acciones del asistente (POST /api/action y /api/ask) contra
/// el mismo agente que sirve el feed. Es barato de clonar (para tareas en segundo plano).
#[derive(Clone)]
pub struct AssistantClient {
    action_client: Client,
    ask_client: Client,
    base: String,
    /// Token de escritura (`assistant.write_token`); el de lectura no autoriza POSTs
    write_token: Option<String>,
}

impl AssistantClient {
    pub fn new(assistant: &AssistantConfig, remote: &RemoteNodesConfig) -> Option<Self> {
        let server = remote
            .servers
            .iter()
            .find(|s| assistant.enabled && s.id == assistant.node_id)?;
        let build = |timeout: Duration| {
            // Sin proxy: el agente está en la red privada (WireGuard), no detrás de un proxy
            Client::builder()
                .timeout(timeout)
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .unwrap_or_else(|_| Client::new())
        };
        Some(Self {
            action_client: build(Duration::from_millis(remote.timeout_ms.max(500) * 2)),
            ask_client: build(ASK_TIMEOUT),
            base: base_url(&server.address),
            write_token: assistant.write_token.clone().filter(|t| !t.is_empty()),
        })
    }

    /// Hay token de escritura: sin él no se envía ningún POST.
    pub fn can_write(&self) -> bool {
        self.write_token.is_some()
    }

    fn post(&self, client: &Client, path: &str) -> reqwest::RequestBuilder {
        let req = client.post(format!("{}{}", self.base, path));
        match self.write_token.as_deref() {
            Some(t) => req.bearer_auth(t),
            None => req,
        }
    }

    /// Confirma una notificación (`ack`) o marca una tarea hecha (`done`).
    pub async fn post_action(&self, action: &str, kind: &str, id: &str) -> Result<(), String> {
        let body = serde_json::json!({ "action": action, "kind": kind, "id": id });
        match self
            .post(&self.action_client, "/api/action")
            .json(&body)
            .send()
            .await
        {
            Ok(resp) if resp.status().is_success() => Ok(()),
            Ok(resp) => Err(http_error(resp.status())),
            Err(e) => Err(net_error(&e)),
        }
    }

    /// Pregunta a OpenClaw y devuelve la respuesta ya sanitizada.
    pub async fn ask(&self, prompt: &str) -> Result<String, String> {
        let body = serde_json::json!({ "prompt": prompt });
        let resp = self
            .post(&self.ask_client, "/api/ask")
            .json(&body)
            .send()
            .await
            .map_err(|e| net_error(&e))?;
        let status = resp.status();
        let bytes = read_capped(resp, MAX_ASK_RESPONSE_BYTES).await?;
        let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap_or_default();
        if !status.is_success() {
            // El agente manda {"error": "..."} sin detalles internos
            let msg = value
                .get("error")
                .and_then(|e| e.as_str())
                .map(sanitize_answer)
                .filter(|m| !m.is_empty());
            return Err(msg.unwrap_or_else(|| http_error(status)));
        }
        match value.get("answer").and_then(|a| a.as_str()) {
            Some(a) if !a.trim().is_empty() => Ok(sanitize_answer(a)),
            _ => Err("Respuesta vacía del asistente".to_string()),
        }
    }
}

/// Lee el cuerpo por trozos y falla si supera `cap` bytes (no confía en Content-Length).
async fn read_capped(mut resp: reqwest::Response, cap: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| net_error(&e))? {
        if out.len() + chunk.len() > cap {
            return Err("Respuesta demasiado grande del agente".to_string());
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

fn http_error(status: reqwest::StatusCode) -> String {
    match status.as_u16() {
        400 => "Pedido inválido (HTTP 400)".to_string(),
        401 => "Token inválido o ausente (HTTP 401)".to_string(),
        403 => "El agente exige token para esta acción (HTTP 403)".to_string(),
        404 => "Función no habilitada en el agente (HTTP 404)".to_string(),
        429 => "Demasiados pedidos, prueba en un momento (HTTP 429)".to_string(),
        504 => "El asistente no respondió a tiempo (HTTP 504)".to_string(),
        507 => "El agente no tiene espacio para registrar la acción (HTTP 507)".to_string(),
        c => format!("Error del agente (HTTP {c})"),
    }
}

fn net_error(e: &reqwest::Error) -> String {
    if e.is_timeout() {
        "Tiempo de espera agotado (Timeout)".to_string()
    } else {
        "Sin conexión con el agente del asistente".to_string()
    }
}

/// Texto remoto a mostrar: conserva saltos de línea, descarta el resto de los
/// caracteres de control (secuencias de escape incluidas) y limita el largo.
pub fn sanitize_answer(s: &str) -> String {
    s.chars()
        .filter_map(|c| match c {
            '\n' => Some('\n'),
            '\t' => Some(' '),
            c if is_unsafe_char(c) => None,
            c => Some(c),
        })
        .take(ANSWER_MAX_CHARS)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_answer_keeps_newlines_drops_escapes() {
        assert_eq!(sanitize_answer("a\u{1b}[2Jb\nc\td\r"), "a[2Jb\nc d");
        assert_eq!(sanitize_answer(&"x".repeat(20_000)).chars().count(), 8192);
    }

    #[test]
    fn client_requires_enabled_assistant_and_node() {
        let remote = RemoteNodesConfig::default();
        let mut assistant = AssistantConfig::default();
        assert!(AssistantClient::new(&assistant, &remote).is_none());
        assistant.enabled = true;
        assert!(AssistantClient::new(&assistant, &remote).is_none());
    }

    #[test]
    fn client_writes_only_with_write_token() {
        let remote = RemoteNodesConfig {
            servers: vec![crate::config::RemoteServerConfig {
                id: "o".into(),
                name: "O".into(),
                address: "10.0.0.4:9095".into(),
                alert_on_disconnect: true,
                // El token de lectura no habilita escrituras
                token: Some("lectura".into()),
            }],
            ..Default::default()
        };
        let mut assistant = AssistantConfig {
            enabled: true,
            node_id: "o".into(),
            ..Default::default()
        };
        assert!(!AssistantClient::new(&assistant, &remote)
            .unwrap()
            .can_write());
        assistant.write_token = Some(String::new());
        assert!(!AssistantClient::new(&assistant, &remote)
            .unwrap()
            .can_write());
        assistant.write_token = Some("escritura".into());
        assert!(AssistantClient::new(&assistant, &remote)
            .unwrap()
            .can_write());
    }
}
