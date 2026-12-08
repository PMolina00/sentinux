use chrono::{DateTime, FixedOffset, Local, NaiveDate, TimeZone};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

use super::remote_node::strip_control;

/// Feed del asistente (generado por OpenClaw en otro servidor y servido en /api/feed).
/// Todo es opcional salvo `version` y `generated_at`; los campos que falten se
/// toman por defecto para tolerar versiones distintas del generador.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AssistantFeed {
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub generated_at: String,
    #[serde(default)]
    pub briefing: Option<String>,
    /// Quién redactó el resumen: "llm" (IA) o "rules" (reglas fijas)
    #[serde(default)]
    pub briefing_source: Option<String>,
    #[serde(default)]
    pub briefing_generated_at: Option<String>,
    #[serde(default)]
    pub weather: Option<FeedWeather>,
    #[serde(default)]
    pub health: Option<FeedHealth>,
    #[serde(default)]
    pub agenda: Vec<FeedAgendaItem>,
    #[serde(default)]
    pub tasks: Vec<FeedTask>,
    #[serde(default)]
    pub notifications: Vec<FeedNotification>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FeedWeather {
    #[serde(default)]
    pub location: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub temp_c: Option<f32>,
    #[serde(default)]
    pub min_c: Option<f32>,
    #[serde(default)]
    pub max_c: Option<f32>,
    #[serde(default)]
    pub rain_mm: Option<f32>,
    #[serde(default)]
    pub wind_kmh: Option<f32>,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FeedAgendaItem {
    #[serde(default)]
    pub time: String,
    /// Inicio exacto (ISO-8601 con zona); permite la cuenta regresiva
    #[serde(default)]
    pub start: Option<String>,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub all_day: bool,
    #[serde(default)]
    pub source: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FeedTask {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub due: Option<String>,
    #[serde(default)]
    pub done: bool,
    #[serde(default)]
    pub source: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FeedNotification {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub time: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub severity: String,
    #[serde(default)]
    pub source: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FeedHealth {
    #[serde(default)]
    pub items: Vec<FeedHealthItem>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FeedHealthItem {
    #[serde(default)]
    pub name: String,
    /// "ok", "warn" o "error"
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub detail: String,
}

/// Estado de un ítem de salud, ordenado de menor a mayor gravedad.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum HealthLevel {
    Ok,
    Warn,
    Error,
}

impl FeedHealthItem {
    /// Estados desconocidos se muestran como aviso (mejor que ocultarlos).
    pub fn level(&self) -> HealthLevel {
        match self.status.trim().to_lowercase().as_str() {
            "ok" | "up" | "healthy" => HealthLevel::Ok,
            "error" | "err" | "crit" | "critical" | "down" | "fail" => HealthLevel::Error,
            _ => HealthLevel::Warn,
        }
    }
}

/// Antigüedad a partir de la cual el feed se considera viejo
pub const FEED_STALE_SECS: i64 = 30 * 60;

impl AssistantFeed {
    /// Parsea el JSON del feed de forma tolerante y limpia todos los textos.
    pub fn parse(json: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str::<Self>(json).map(Self::sanitized)
    }

    /// Quita caracteres de control de todos los textos (vienen de otro servidor).
    pub fn sanitized(mut self) -> Self {
        strip_control(&mut self.generated_at);
        if let Some(b) = self.briefing.as_mut() {
            strip_control(b);
        }
        for opt in [&mut self.briefing_source, &mut self.briefing_generated_at]
            .into_iter()
            .flatten()
        {
            strip_control(opt);
        }
        if let Some(h) = self.health.as_mut() {
            for i in &mut h.items {
                strip_control(&mut i.name);
                strip_control(&mut i.status);
                strip_control(&mut i.detail);
            }
        }
        if let Some(w) = self.weather.as_mut() {
            strip_control(&mut w.location);
            strip_control(&mut w.summary);
            strip_control(&mut w.updated_at);
        }
        for a in &mut self.agenda {
            strip_control(&mut a.time);
            if let Some(st) = a.start.as_mut() {
                strip_control(st);
            }
            strip_control(&mut a.title);
            strip_control(&mut a.source);
        }
        for t in &mut self.tasks {
            sanitize_id(&mut t.id);
            strip_control(&mut t.title);
            strip_control(&mut t.source);
            if let Some(d) = t.due.as_mut() {
                strip_control(d);
            }
        }
        for n in &mut self.notifications {
            sanitize_id(&mut n.id);
            strip_control(&mut n.time);
            strip_control(&mut n.title);
            strip_control(&mut n.body);
            strip_control(&mut n.severity);
            strip_control(&mut n.source);
        }
        self
    }

    pub fn generated_at_time(&self) -> Option<DateTime<FixedOffset>> {
        parse_time(&self.generated_at)
    }

    /// Segundos desde que se generó el feed (None si la fecha no se puede leer).
    pub fn age_secs(&self, now: DateTime<Local>) -> Option<i64> {
        self.generated_at_time()
            .map(|t| (now.fixed_offset() - t).num_seconds())
    }
}

impl FeedAgendaItem {
    /// Momento de inicio: `start` si viene, si no `time` cuando es una fecha completa.
    pub fn when(&self) -> Option<DateTime<FixedOffset>> {
        self.start
            .as_deref()
            .and_then(parse_time)
            .or_else(|| parse_time(&self.time))
    }
}

impl AssistantFeed {
    /// Próximo evento con hora (no de día completo) que todavía no empezó.
    pub fn next_event(&self, now: DateTime<Local>) -> Option<(DateTime<Local>, &FeedAgendaItem)> {
        self.agenda
            .iter()
            .filter(|a| !a.all_day)
            .filter_map(|a| a.when().map(|t| (t.with_timezone(&Local), a)))
            .filter(|(t, _)| *t > now)
            .min_by_key(|(t, _)| *t)
    }
}

/// Un id válido es `^[a-z]-[0-9a-f]{12}$`; cualquier otra cosa se descarta
/// para no mandar basura al agente.
pub fn is_valid_id(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 14
        && b[0].is_ascii_lowercase()
        && b[1] == b'-'
        && b[2..]
            .iter()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(c))
}

fn sanitize_id(id: &mut Option<String>) {
    if id.as_deref().is_some_and(|i| !is_valid_id(i)) {
        *id = None;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemKind {
    Notification,
    Task,
}

/// Ítem seleccionable de la vista Asistente (notificación o tarea pendiente).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionItem {
    pub kind: ItemKind,
    /// Sin id (feed viejo) el ítem se ve pero no se puede confirmar
    pub id: Option<String>,
    /// Posición dentro de `feed.notifications` / `feed.tasks`
    pub feed_idx: usize,
    /// Identidad estable para conservar la selección entre refrescos
    pub key: String,
}

/// Prefijo de las claves de descarte local (no son ids del agente).
pub const LOCAL_PREFIX: &str = "local:";

/// Clave de descarte local de una notificación sin id (título + hora).
pub fn local_key(n: &FeedNotification) -> String {
    format!("{LOCAL_PREFIX}{}|{}", n.title, n.time)
}

/// Oculta por id confirmado o, si no tiene id, por descarte local de la sesión.
fn notif_hidden(n: &FeedNotification, hidden: &HashSet<String>) -> bool {
    match &n.id {
        Some(i) => hidden.contains(i),
        None => hidden.contains(&local_key(n)),
    }
}

pub fn is_critical(severity: &str) -> bool {
    severity_rank(severity) == 0
}

fn severity_rank(severity: &str) -> u8 {
    match severity.trim().to_lowercase().as_str() {
        "critical" | "critico" | "crítico" => 0,
        "warning" | "aviso" => 1,
        _ => 2,
    }
}

/// Lista ordenada tal como se dibuja: notificaciones (más graves primero) y
/// después tareas pendientes (vencidas primero). Excluye lo ya confirmado
/// localmente (`hidden`).
pub fn actionable_items(feed: &AssistantFeed, hidden: &HashSet<String>) -> Vec<ActionItem> {
    let is_hidden = |id: &Option<String>| id.as_ref().is_some_and(|i| hidden.contains(i));
    let mut notifs: Vec<_> = feed
        .notifications
        .iter()
        .enumerate()
        .filter(|(_, n)| !notif_hidden(n, hidden))
        .collect();
    notifs.sort_by_key(|(_, n)| severity_rank(&n.severity));
    let mut tasks: Vec<_> = feed
        .tasks
        .iter()
        .enumerate()
        .filter(|(_, t)| !t.done && !is_hidden(&t.id))
        .collect();
    tasks.sort_by_key(|(_, t)| {
        t.due
            .as_deref()
            .and_then(parse_date)
            .unwrap_or(NaiveDate::MAX)
    });

    let mut out = Vec::with_capacity(notifs.len() + tasks.len());
    for (idx, n) in notifs {
        out.push(ActionItem {
            kind: ItemKind::Notification,
            id: n.id.clone(),
            feed_idx: idx,
            key: n
                .id
                .clone()
                .unwrap_or_else(|| format!("n:{}|{}", n.title, n.time)),
        });
    }
    for (idx, t) in tasks {
        out.push(ActionItem {
            kind: ItemKind::Task,
            id: t.id.clone(),
            feed_idx: idx,
            key: t.id.clone().unwrap_or_else(|| format!("t:{}", t.title)),
        });
    }
    out
}

/// Notificaciones críticas todavía sin confirmar.
pub fn critical_unacked<'a>(
    feed: &'a AssistantFeed,
    hidden: &HashSet<String>,
) -> Vec<&'a FeedNotification> {
    feed.notifications
        .iter()
        .filter(|n| is_critical(&n.severity))
        .filter(|n| !notif_hidden(n, hidden))
        .collect()
}

/// Fecha y hora tolerante: RFC 3339 con o sin segundos
/// ("2026-10-25T21:00:00-03:00", "2026-10-25T21:00-03:00") o fecha sola
/// ("2026-10-25", se toma 00:00 hora local). None si no se puede leer.
pub fn parse_time(s: &str) -> Option<DateTime<FixedOffset>> {
    let s = s.trim();
    if let Ok(t) = DateTime::parse_from_rfc3339(s) {
        return Some(t);
    }
    if let Ok(t) = DateTime::parse_from_str(s, "%Y-%m-%dT%H:%M%:z") {
        return Some(t);
    }
    let date = parse_date(s)?;
    Local
        .from_local_datetime(&date.and_hms_opt(0, 0, 0)?)
        .single()
        .map(|t| t.fixed_offset())
}

/// Fecha de un campo `due` o similar: "2026-10-12" o el inicio de una fecha y hora.
pub fn parse_date(s: &str) -> Option<NaiveDate> {
    let s = s.trim();
    NaiveDate::parse_from_str(s.get(..10)?, "%Y-%m-%d").ok()
}

/// Estado del feed tal como lo ve la vista Asistente.
#[derive(Debug, Clone, Default)]
pub struct AssistantState {
    pub feed: Option<AssistantFeed>,
    /// Último error al pedir el feed (se conserva el último feed válido)
    pub error: Option<String>,
    pub last_fetch: Option<DateTime<Local>>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_full_contract() {
        let json = r#"{"version":1,"generated_at":"2026-10-25T21:00:00-03:00","briefing":"Hoy despejado",
 "weather":{"location":"Madrid","summary":"Soleado","temp_c":21.5,"min_c":12.0,"max_c":27.0,"rain_mm":0.0,"wind_kmh":15.0,"updated_at":"2026-10-25T20:00:00-03:00"},
 "agenda":[{"time":"2026-10-26T09:00:00-03:00","title":"Dentista","all_day":false,"source":"vault"}],
 "tasks":[{"title":"Backup","due":"2026-10-25","done":false,"source":"Tareas del día"}],
 "notifications":[{"time":"2026-10-25T20:59:00-03:00","title":"Disco","body":"nodo3 85%","severity":"warning","source":"server"}]}"#;
        let feed = AssistantFeed::parse(json).unwrap();
        assert_eq!(feed.version, 1);
        assert_eq!(feed.briefing.as_deref(), Some("Hoy despejado"));
        assert_eq!(feed.weather.as_ref().unwrap().temp_c, Some(21.5));
        assert_eq!(feed.agenda[0].title, "Dentista");
        assert_eq!(feed.tasks[0].due.as_deref(), Some("2026-10-25"));
        assert_eq!(feed.notifications[0].severity, "warning");
        assert!(feed.generated_at_time().is_some());
    }

    #[test]
    fn parse_is_tolerant_to_missing_and_unknown_fields() {
        let feed =
            AssistantFeed::parse(r#"{"version":2,"generated_at":"x","extra":{"a":1}}"#).unwrap();
        assert!(feed.briefing.is_none());
        assert!(feed.weather.is_none());
        assert!(feed.agenda.is_empty() && feed.tasks.is_empty() && feed.notifications.is_empty());
        assert!(feed.generated_at_time().is_none());
        assert!(AssistantFeed::parse("{}").is_ok());
        assert!(AssistantFeed::parse("no es json").is_err());
    }

    #[test]
    fn parse_strips_control_characters() {
        let feed = AssistantFeed::parse(
            r#"{"version":1,"generated_at":"","briefing":"a\u001b[2Jb","notifications":[{"title":"t\u0007"}]}"#,
        )
        .unwrap();
        assert_eq!(feed.briefing.as_deref(), Some("a[2Jb"));
        assert_eq!(feed.notifications[0].title, "t");
    }

    #[test]
    fn parse_time_accepts_variants() {
        assert!(parse_time("2026-10-25T21:00:00-03:00").is_some());
        assert!(parse_time("2026-10-25T21:00-03:00").is_some());
        assert!(parse_time("2026-10-12").is_some());
        assert!(parse_time("mañana a la tarde").is_none());
        assert_eq!(
            parse_date("2026-10-12"),
            NaiveDate::from_ymd_opt(2026, 10, 12)
        );
        assert!(parse_date("12/10").is_none());
    }

    const V2: &str = r#"{"version":2,"generated_at":"2026-10-26T18:00:00-03:00",
 "briefing":"hola","briefing_source":"llm","briefing_generated_at":"2026-10-26T17:55:00-03:00",
 "notifications":[
  {"id":"n-3f2a9c1b7d0e","title":"Disco","severity":"warning"},
  {"id":"n-aaaaaaaaaaaa","title":"Caido","severity":"critical"},
  {"id":"MALO","title":"Sin id valido","severity":"info"}],
 "tasks":[
  {"id":"t-9a8b7c6d5e4f","title":"Backup","due":"2026-10-27","done":false},
  {"id":"t-111111111111","title":"Vieja","due":"2026-10-01","done":false},
  {"id":"t-222222222222","title":"Hecha","done":true}],
 "agenda":[{"time":"09:00","title":"Dentista","start":"2026-10-27T09:00:00-03:00"},
           {"time":"08:00","title":"Todo el dia","all_day":true,"start":"2026-10-27T00:00:00-03:00"}],
 "health":{"items":[{"name":"OpenClaw","status":"ok","detail":""},{"name":"Disco","status":"warn","detail":"85%"},{"name":"X","status":"raro"}]}}"#;

    #[test]
    fn parse_v2_fields() {
        let feed = AssistantFeed::parse(V2).unwrap();
        assert_eq!(feed.briefing_source.as_deref(), Some("llm"));
        assert!(feed.briefing_generated_at.is_some());
        assert_eq!(feed.notifications[0].id.as_deref(), Some("n-3f2a9c1b7d0e"));
        assert_eq!(feed.notifications[2].id, None, "id inválido se descarta");
        assert_eq!(feed.tasks[0].id.as_deref(), Some("t-9a8b7c6d5e4f"));
        let health = feed.health.as_ref().unwrap();
        assert_eq!(health.items.len(), 3);
        assert_eq!(health.items[0].level(), HealthLevel::Ok);
        assert_eq!(health.items[1].level(), HealthLevel::Warn);
        assert_eq!(health.items[2].level(), HealthLevel::Warn, "desconocido");
        assert!(feed.agenda[0].when().is_some());
    }

    #[test]
    fn parse_v1_feed_without_ids_still_works() {
        let feed = AssistantFeed::parse(
            r#"{"version":1,"generated_at":"x","notifications":[{"title":"a","severity":"info"}],"tasks":[{"title":"b"}]}"#,
        )
        .unwrap();
        assert!(feed.notifications[0].id.is_none() && feed.tasks[0].id.is_none());
        assert!(feed.health.is_none() && feed.briefing_source.is_none());
        let items = actionable_items(&feed, &HashSet::new());
        assert_eq!(items.len(), 2);
        assert!(items.iter().all(|i| i.id.is_none()));
    }

    #[test]
    fn actionable_items_order_and_hidden() {
        let feed = AssistantFeed::parse(V2).unwrap();
        let mut hidden = HashSet::new();
        let items = actionable_items(&feed, &hidden);
        let titles: Vec<_> = items
            .iter()
            .map(|i| match i.kind {
                ItemKind::Notification => feed.notifications[i.feed_idx].title.as_str(),
                ItemKind::Task => feed.tasks[i.feed_idx].title.as_str(),
            })
            .collect();
        // críticas primero, luego aviso e info; tareas por vencimiento, sin las hechas
        assert_eq!(
            titles,
            vec!["Caido", "Disco", "Sin id valido", "Vieja", "Backup"]
        );
        assert_eq!(critical_unacked(&feed, &hidden).len(), 1);
        hidden.insert("n-aaaaaaaaaaaa".to_string());
        assert!(critical_unacked(&feed, &hidden).is_empty());
        assert_eq!(actionable_items(&feed, &hidden).len(), 4);
    }

    #[test]
    fn next_event_uses_start_and_skips_all_day_and_past() {
        let feed = AssistantFeed::parse(V2).unwrap();
        let now = parse_time("2026-10-26T20:00:00-03:00")
            .unwrap()
            .with_timezone(&Local);
        let (when, ev) = feed.next_event(now).unwrap();
        assert_eq!(ev.title, "Dentista");
        assert_eq!((when - now).num_hours(), 13);
        let later = parse_time("2026-10-27T10:00:00-03:00")
            .unwrap()
            .with_timezone(&Local);
        assert!(feed.next_event(later).is_none());
    }

    #[test]
    fn valid_ids() {
        assert!(is_valid_id("n-3f2a9c1b7d0e"));
        assert!(!is_valid_id("n-3F2a9c1b7d0e"));
        assert!(!is_valid_id("n-3f2a9c1b7d0"));
        assert!(!is_valid_id("../etc/passwd"));
    }

    #[test]
    fn age_secs_from_generated_at() {
        let feed = AssistantFeed {
            generated_at: "2026-10-25T21:00:00-03:00".into(),
            ..Default::default()
        };
        let now = parse_time("2026-10-25T21:10:00-03:00")
            .unwrap()
            .with_timezone(&Local);
        assert_eq!(feed.age_secs(now), Some(600));
    }
}
