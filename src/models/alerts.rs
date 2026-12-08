use chrono::{DateTime, Local};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AlertSeverity {
    Info,
    Warning,
    Critical,
}

#[derive(Debug, Clone)]
pub struct Alert {
    pub id: String,
    pub title: String,
    pub message: String,
    pub severity: AlertSeverity,
    pub timestamp: DateTime<Local>,
}

#[derive(Debug, Clone, Default)]
pub struct AlertManager {
    pub active_alerts: Vec<Alert>,
}

impl AlertManager {
    pub fn new() -> Self {
        Self {
            active_alerts: Vec::new(),
        }
    }

    pub fn set_alerts(&mut self, alerts: Vec<Alert>) {
        self.active_alerts = alerts;
    }

    pub fn has_critical(&self) -> bool {
        self.active_alerts
            .iter()
            .any(|a| a.severity == AlertSeverity::Critical)
    }

    pub fn is_empty(&self) -> bool {
        self.active_alerts.is_empty()
    }
}
