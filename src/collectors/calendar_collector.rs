use crate::config::CalendarConfig;
use crate::models::{CalendarData, CalendarEventItem, EventsFile};
use chrono::{Datelike, Local};
use std::fs;
use std::path::Path;

pub struct CalendarCollector {
    config: CalendarConfig,
}

impl CalendarCollector {
    pub fn new(config: CalendarConfig) -> Self {
        Self { config }
    }

    pub fn collect(&self) -> CalendarData {
        let now = Local::now();
        let current_day = now.day();
        let current_year = now.year();
        let current_month_name = match now.month() {
            1 => "Enero",
            2 => "Febrero",
            3 => "Marzo",
            4 => "Abril",
            5 => "Mayo",
            6 => "Junio",
            7 => "Julio",
            8 => "Agosto",
            9 => "Septiembre",
            10 => "Octubre",
            11 => "Noviembre",
            12 => "Diciembre",
            _ => "",
        }
        .to_string();

        let mut events: Vec<CalendarEventItem> = Vec::new();
        let path = Path::new(&self.config.events_file);
        if path.exists() {
            if let Ok(content) = fs::read_to_string(path) {
                if let Ok(parsed) = serde_yaml::from_str::<EventsFile>(&content) {
                    events = parsed.events;
                }
            }
        }

        // Ordenar eventos por fecha
        events.sort_by(|a, b| a.date.cmp(&b.date));

        CalendarData {
            upcoming_events: events,
            current_month_days: (1..=31).collect(),
            current_day,
            current_month_name,
            current_year,
        }
    }
}
