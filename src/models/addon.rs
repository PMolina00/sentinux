//! Contrato de datos de los addons (v1) y su estado en memoria.
//!
//! Un addon `kind: data` imprime por stdout UN JSON (`AddonPayload`). Todo
//! campo nuevo es opcional: un addon legado (api 0) que manda `id` y un único
//! `alert` sigue funcionando, y uno que manda `alerts: []` (lo que siempre dijo
//! ADDONS_GUIDE.md) también.

use super::remote_node::is_unsafe_char;
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};

/// Topes de lo que se muestra (además del tope de bytes de la salida).
pub const MAX_TITLE_CHARS: usize = 64;
pub const MAX_LABEL_CHARS: usize = 32;
pub const MAX_VALUE_CHARS: usize = 64;
pub const MAX_MESSAGE_CHARS: usize = 300;
pub const MAX_METRICS: usize = 16;
pub const MAX_ALERTS: usize = 8;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum AddonMetricStatus {
    #[default]
    Ok,
    Warning,
    Critical,
    Info,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AddonMetric {
    pub label: String,
    pub value: String,
    #[serde(default)]
    pub status: AddonMetricStatus,
    #[serde(default)]
    pub progress_percent: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AddonAlert {
    pub title: String,
    #[serde(default)]
    pub message: String,
    #[serde(default = "default_alert_severity")]
    pub severity: String, // "critical", "warning", "info"
    /// Identidad estable de la alerta (v1). `id` se acepta como alias: es lo que
    /// usaban los ejemplos de `alerts[]` de la guía vieja.
    #[serde(default, alias = "id", skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
}

fn default_alert_severity() -> String {
    "warning".to_string()
}

/// Formato JSON que emite un addon de datos.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AddonPayload {
    /// Opcional desde v1: manda el id del manifiesto / del nombre de archivo
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Versión del contrato que dice hablar el addon (ausente = legado)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api: Option<u32>,
    #[serde(default)]
    pub title: String,
    #[serde(default = "default_addon_status")]
    pub status: String,
    #[serde(default)]
    pub metrics: Vec<AddonMetric>,
    /// Una alerta (forma original del código)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alert: Option<AddonAlert>,
    /// Varias alertas (forma de ADDONS_GUIDE.md). Se aceptan las dos a la vez.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alerts: Vec<AddonAlert>,
}

fn default_addon_status() -> String {
    "ok".to_string()
}

/// Limpia un texto para pantalla: sin control/invisibles/bidi y con tope de caracteres.
pub fn clean_text(s: &mut String, max_chars: usize) {
    if s.chars().any(is_unsafe_char) {
        s.retain(|c| !is_unsafe_char(c));
    }
    if s.chars().count() > max_chars {
        let mut cut: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        cut.push('…');
        *s = cut;
    }
}

impl AddonAlert {
    fn sanitize(&mut self) {
        clean_text(&mut self.title, MAX_TITLE_CHARS);
        clean_text(&mut self.message, MAX_MESSAGE_CHARS);
        clean_text(&mut self.severity, 16);
        if let Some(k) = self.key.as_mut() {
            clean_text(k, 64);
        }
    }
}

impl AddonPayload {
    /// Sanea TODO texto que puede llegar a la pantalla y aplica los topes.
    pub fn sanitize(&mut self) {
        if let Some(id) = self.id.as_mut() {
            clean_text(id, 64);
        }
        clean_text(&mut self.title, MAX_TITLE_CHARS);
        clean_text(&mut self.status, 16);
        self.metrics.truncate(MAX_METRICS);
        for m in &mut self.metrics {
            clean_text(&mut m.label, MAX_LABEL_CHARS);
            clean_text(&mut m.value, MAX_VALUE_CHARS);
            m.progress_percent = m
                .progress_percent
                .filter(|p| p.is_finite())
                .map(|p| p.clamp(0.0, 100.0));
        }
        if let Some(a) = self.alert.as_mut() {
            a.sanitize();
        }
        self.alerts.truncate(MAX_ALERTS);
        for a in &mut self.alerts {
            a.sanitize();
        }
    }

    /// Todas las alertas (`alert` y `alerts[]`), en ese orden.
    pub fn all_alerts(&self) -> impl Iterator<Item = &AddonAlert> {
        self.alert.iter().chain(self.alerts.iter())
    }
}

/// Clase de addon (manifiesto `kind`).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum AddonKind {
    #[default]
    Data,
    View,
    Action,
}

/// Estado en memoria de un addon (también viaja en `/api/status` del agente).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AddonData {
    pub id: String,
    pub name: String,
    pub source: String, // "addons.d/x.sh", "custom", "manifiesto" ...
    pub is_active: bool,
    pub last_execution: Option<DateTime<Local>>,
    pub payload: Option<AddonPayload>,
    pub error_message: Option<String>,
    /// Última ejecución correcta (de ahí sale el "hace N s" del dato obsoleto)
    #[serde(default)]
    pub last_success: Option<DateTime<Local>>,
    /// Desde cuándo el payload mostrado es viejo (primer fallo tras un éxito)
    #[serde(default)]
    pub stale_since: Option<DateTime<Local>>,
    /// Fallos seguidos (0 tras un éxito)
    #[serde(default)]
    pub consecutive_failures: u32,
    /// Rechazado al descubrirlo (permisos, manifiesto roto, id duplicado...):
    /// nunca se ejecuta; `error_message` dice por qué
    #[serde(default)]
    pub rejected: bool,
    /// Intervalo de ejecución del addon (s), para su marca de frescura.
    /// Ausente en agentes viejos: entonces solo cuenta `stale_since`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interval_sec: Option<u64>,
}

impl AddonData {
    /// El payload mostrado es de una ejecución anterior que ya no vale.
    pub fn is_stale(&self) -> bool {
        self.payload.is_some() && self.stale_since.is_some()
    }

    /// Segundos desde la última ejecución correcta.
    pub fn age_secs(&self, now: DateTime<Local>) -> Option<i64> {
        self.last_success.map(|t| (now - t).num_seconds().max(0))
    }

    /// Título a mostrar: el del payload o, si viene vacío, el nombre.
    pub fn display_title(&self) -> &str {
        match self.payload.as_ref().map(|p| p.title.as_str()) {
            Some(t) if !t.is_empty() => t,
            _ => &self.name,
        }
    }

    /// Sanea todos los textos (lo que llega de un agente remoto pasa por aquí).
    pub fn sanitize(&mut self) {
        clean_text(&mut self.id, 64);
        clean_text(&mut self.name, MAX_TITLE_CHARS);
        clean_text(&mut self.source, 128);
        if let Some(e) = self.error_message.as_mut() {
            clean_text(e, 160);
        }
        if let Some(p) = self.payload.as_mut() {
            p.sanitize();
        }
        // Lo remoto puede traer cualquier número: a los límites del planificador
        let (min, max) = (
            crate::addons::limits::MIN_INTERVAL.as_secs(),
            crate::addons::limits::MAX_INTERVAL.as_secs(),
        );
        self.interval_sec = self.interval_sec.map(|s| s.clamp(min, max));
    }
}

/// Normaliza un título a `[a-z0-9_]` para usarlo en un id de alerta estable.
pub fn normalize_key(s: &str) -> String {
    let mut out = String::new();
    let mut last_us = true;
    for c in s.chars().flat_map(|c| c.to_lowercase()) {
        if c.is_ascii_alphanumeric() {
            out.push(c);
            last_us = false;
        } else if !last_us {
            out.push('_');
            last_us = true;
        }
        if out.len() >= 48 {
            break;
        }
    }
    while out.ends_with('_') {
        out.pop();
    }
    out
}

/// Id estable de una alerta de addon: `addon_<id>_<key|título-normalizado>`.
pub fn addon_alert_id(addon_id: &str, alert: &AddonAlert) -> String {
    let tail = match alert.key.as_deref().map(normalize_key) {
        Some(k) if !k.is_empty() => k,
        _ => normalize_key(&alert.title),
    };
    format!("addon_{addon_id}_{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_payload_with_id_and_single_alert_still_parses() {
        let json = r#"{"id":"ups","title":"UPS","status":"ok","metrics":[],
            "alert":{"title":"Corte","message":"m","severity":"critical"}}"#;
        let p: AddonPayload = serde_json::from_str(json).unwrap();
        assert_eq!(p.id.as_deref(), Some("ups"));
        assert_eq!(p.all_alerts().count(), 1);
    }

    #[test]
    fn v1_payload_without_id_with_alerts_array() {
        let json = r#"{"api":1,"title":"Batería","metrics":[{"label":"Carga","value":"9%"}],
            "alerts":[{"id":"bateria_critica","title":"Batería crítica","message":"x","severity":"critical"},
                      {"title":"Otra","key":"k2"}]}"#;
        let p: AddonPayload = serde_json::from_str(json).unwrap();
        assert_eq!(p.id, None);
        assert_eq!(p.api, Some(1));
        assert_eq!(p.status, "ok");
        let alerts: Vec<_> = p.all_alerts().collect();
        assert_eq!(alerts.len(), 2);
        assert_eq!(alerts[0].key.as_deref(), Some("bateria_critica"));
        assert_eq!(alerts[1].key.as_deref(), Some("k2"));
        assert_eq!(alerts[1].severity, "warning");
        // alert y alerts a la vez
        let both = r#"{"title":"t","alert":{"title":"a"},"alerts":[{"title":"b"}]}"#;
        let p: AddonPayload = serde_json::from_str(both).unwrap();
        assert_eq!(p.all_alerts().count(), 2);
    }

    #[test]
    fn sanitize_strips_escapes_and_caps_lengths() {
        let mut p = AddonPayload {
            title: "evil\x1b[2J\x1b]0;pwn\x07".into(),
            metrics: vec![
                AddonMetric {
                    label: "l\r\n".into(),
                    value: "x".repeat(500),
                    status: AddonMetricStatus::Ok,
                    progress_percent: Some(f32::NAN),
                };
                40
            ],
            alerts: vec![AddonAlert {
                title: "a\u{202E}b".into(),
                message: "m\x1b".into(),
                severity: "critical".into(),
                key: Some("k\x07".into()),
            }],
            ..Default::default()
        };
        p.sanitize();
        assert_eq!(p.title, "evil[2J]0;pwn");
        assert_eq!(p.metrics.len(), MAX_METRICS);
        assert_eq!(p.metrics[0].label, "l");
        assert_eq!(p.metrics[0].value.chars().count(), MAX_VALUE_CHARS);
        assert!(p.metrics[0].value.ends_with('…'));
        assert_eq!(p.metrics[0].progress_percent, None);
        assert_eq!(p.alerts[0].title, "ab");
        assert_eq!(p.alerts[0].message, "m");
        assert_eq!(p.alerts[0].key.as_deref(), Some("k"));
    }

    #[test]
    fn alert_ids_are_stable() {
        let a = AddonAlert {
            title: "Batería al 9% ¡crítica!".into(),
            message: String::new(),
            severity: "critical".into(),
            key: None,
        };
        assert_eq!(addon_alert_id("ups", &a), "addon_ups_bater_a_al_9_cr_tica");
        let keyed = AddonAlert {
            key: Some("bat-low".into()),
            ..a.clone()
        };
        assert_eq!(addon_alert_id("ups", &keyed), "addon_ups_bat_low");
        // Con key, cambiar el título no cambia el id
        let other = AddonAlert {
            title: "Batería al 8%".into(),
            ..keyed.clone()
        };
        assert_eq!(addon_alert_id("ups", &other), addon_alert_id("ups", &keyed));
    }

    #[test]
    fn old_addon_data_json_without_new_fields() {
        let json = r#"{"id":"a","name":"A","source":"s","is_active":true,"last_execution":null,"payload":null,"error_message":null}"#;
        let d: AddonData = serde_json::from_str(json).unwrap();
        assert_eq!(d.consecutive_failures, 0);
        assert!(!d.rejected && !d.is_stale());
    }
}
