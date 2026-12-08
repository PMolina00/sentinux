use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalendarEventItem {
    pub title: String,
    pub date: String,
    #[serde(default)]
    pub tag: String,
    #[serde(default = "default_priority")]
    pub priority: String,
}

fn default_priority() -> String {
    "normal".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct EventsFile {
    #[serde(default)]
    pub events: Vec<CalendarEventItem>,
}

#[derive(Debug, Clone, Default)]
pub struct CalendarData {
    pub upcoming_events: Vec<CalendarEventItem>,
    pub current_month_days: Vec<u8>,
    pub current_day: u32,
    pub current_month_name: String,
    pub current_year: i32,
}
