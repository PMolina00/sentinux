use chrono::{DateTime, Datelike, Local};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    Es,
    En,
}

impl Language {
    pub fn parse(lang: &str) -> Self {
        match lang.to_lowercase().as_str() {
            "en" | "english" | "ing" => Self::En,
            _ => Self::Es,
        }
    }
}

pub struct I18n {
    pub lang: Language,
}

impl I18n {
    pub fn new(lang_str: &str) -> Self {
        Self {
            lang: Language::parse(lang_str),
        }
    }

    pub fn format_date(&self, dt: &DateTime<Local>) -> String {
        match self.lang {
            Language::Es => {
                let day_name = match dt.weekday() {
                    chrono::Weekday::Mon => "Lunes",
                    chrono::Weekday::Tue => "Martes",
                    chrono::Weekday::Wed => "Miércoles",
                    chrono::Weekday::Thu => "Jueves",
                    chrono::Weekday::Fri => "Viernes",
                    chrono::Weekday::Sat => "Sábado",
                    chrono::Weekday::Sun => "Domingo",
                };
                let month_name = match dt.month() {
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
                };
                format!(
                    "{}, {} de {} de {}",
                    day_name,
                    dt.day(),
                    month_name,
                    dt.year()
                )
            }
            Language::En => dt.format("%A, %B %d, %Y").to_string(),
        }
    }

    pub fn format_day_short(&self, day_abbr: &str) -> String {
        if self.lang == Language::Es {
            match day_abbr.to_lowercase().as_str() {
                "mon" => "Lun",
                "tue" => "Mar",
                "wed" => "Mié",
                "thu" => "Jue",
                "fri" => "Vie",
                "sat" => "Sáb",
                "sun" => "Dom",
                other => other,
            }
            .to_string()
        } else {
            day_abbr.to_string()
        }
    }

    // Header and menu texts
    pub fn standby_title(&self) -> &'static str {
        match self.lang {
            Language::Es => "MODO AMBIENTAL / STANDBY",
            Language::En => "AMBIENT / STANDBY MODE",
        }
    }

    pub fn header_help(&self) -> &'static str {
        match self.lang {
            Language::Es => "[c: Config | Tab: Nodos | +/-: Brillo | s: Standby | q: Salir]",
            Language::En => "[c: Config | Tab: Nodes | +/-: Brightness | s: Standby | q: Quit]",
        }
    }

    pub fn standby_wakeup_footer(&self) -> &'static str {
        match self.lang {
            Language::Es => {
                "Presione CUALQUIER tecla para acceder al monitor completo del servidor"
            }
            Language::En => "Press ANY key to access the full server monitor dashboard",
        }
    }

    // Dashboard cards
    pub fn title_system(&self) -> &'static str {
        match self.lang {
            Language::Es => "RECURSOS Y HARDWARE",
            Language::En => "SYSTEM & HARDWARE",
        }
    }

    pub fn title_storage(&self) -> &'static str {
        match self.lang {
            Language::Es => "ALMACENAMIENTO (LOCAL Y RED)",
            Language::En => "STORAGE (LOCAL & NETWORK)",
        }
    }

    pub fn title_network(&self) -> &'static str {
        match self.lang {
            Language::Es => "RED Y CONECTIVIDAD",
            Language::En => "NETWORK & TRAFFIC",
        }
    }

    pub fn title_weather(&self) -> &'static str {
        match self.lang {
            Language::Es => "CLIMA Y PRONÓSTICO",
            Language::En => "WEATHER & FORECAST",
        }
    }

    pub fn title_calendar(&self) -> &'static str {
        match self.lang {
            Language::Es => "AGENDA Y ACTIVIDADES",
            Language::En => "SCHEDULE & TASKS",
        }
    }

    pub fn title_processes(&self) -> &'static str {
        match self.lang {
            Language::Es => "TOP PROCESOS ACTIVOS",
            Language::En => "TOP ACTIVE PROCESSES",
        }
    }

    pub fn title_docker(&self) -> &'static str {
        match self.lang {
            Language::Es => "CONTENEDORES DOCKER COMPOSE",
            Language::En => "DOCKER COMPOSE CONTAINERS",
        }
    }

    pub fn title_alerts(&self) -> &'static str {
        match self.lang {
            Language::Es => "ESTADO DE ALERTA DEL SERVIDOR",
            Language::En => "SERVER ALERT STATUS",
        }
    }

    // Individual labels
    pub fn label_cores(&self) -> &'static str {
        match self.lang {
            Language::Es => "Núcleos",
            Language::En => "Cores",
        }
    }

    pub fn label_temp(&self) -> &'static str {
        match self.lang {
            Language::Es => "Temp",
            Language::En => "Temp",
        }
    }

    pub fn label_free(&self) -> &'static str {
        match self.lang {
            Language::Es => "Libre",
            Language::En => "Free",
        }
    }

    pub fn label_used(&self) -> &'static str {
        match self.lang {
            Language::Es => "Usado",
            Language::En => "Used",
        }
    }

    pub fn label_brightness(&self) -> &'static str {
        match self.lang {
            Language::Es => "Brillo",
            Language::En => "Brightness",
        }
    }

    pub fn label_humidity(&self) -> &'static str {
        match self.lang {
            Language::Es => "Humedad",
            Language::En => "Humidity",
        }
    }

    pub fn label_wind(&self) -> &'static str {
        match self.lang {
            Language::Es => "Viento",
            Language::En => "Wind",
        }
    }

    pub fn label_feels_like(&self) -> &'static str {
        match self.lang {
            Language::Es => "Sensación",
            Language::En => "Feels like",
        }
    }

    pub fn label_active(&self) -> &'static str {
        match self.lang {
            Language::Es => "activos",
            Language::En => "active",
        }
    }

    pub fn label_no_events(&self) -> &'static str {
        match self.lang {
            Language::Es => "Sin tareas pendientes en events.yaml",
            Language::En => "No upcoming tasks in events.yaml",
        }
    }

    pub fn weather_condition(&self, code: i32) -> &'static str {
        match self.lang {
            Language::Es => match code {
                0 => "Despejado",
                1..=2 => "Parcialmente nublado",
                3 => "Nublado",
                45 | 48 => "Niebla",
                51..=55 => "Llovizna",
                61..=65 => "Lluvia",
                71..=77 => "Nieve",
                80..=82 => "Chubascos",
                95..=99 => "Tormenta eléctrica",
                _ => "Variable",
            },
            Language::En => match code {
                0 => "Clear sky",
                1..=2 => "Partly cloudy",
                3 => "Overcast",
                45 | 48 => "Fog",
                51..=55 => "Drizzle",
                61..=65 => "Rain",
                71..=77 => "Snow",
                80..=82 => "Showers",
                95..=99 => "Thunderstorm",
                _ => "Variable",
            },
        }
    }

    pub fn title_remote_nodes(&self) -> &'static str {
        match self.lang {
            Language::Es => "NODOS Y SERVIDORES REMOTOS",
            Language::En => "REMOTE NODES & SERVERS",
        }
    }

    pub fn status_online(&self) -> &'static str {
        match self.lang {
            Language::Es => "EN LÍNEA",
            Language::En => "ONLINE",
        }
    }

    pub fn status_offline(&self) -> &'static str {
        match self.lang {
            Language::Es => "DESCONECTADO",
            Language::En => "OFFLINE",
        }
    }

    pub fn label_latency(&self) -> &'static str {
        match self.lang {
            Language::Es => "Latencia",
            Language::En => "Latency",
        }
    }

    pub fn label_disk(&self) -> &'static str {
        match self.lang {
            Language::Es => "Disco",
            Language::En => "Disk",
        }
    }

    pub fn no_remote_nodes(&self) -> &'static str {
        match self.lang {
            Language::Es => "No hay servidores remotos configurados.",
            Language::En => "No remote servers configured.",
        }
    }

    pub fn no_response(&self) -> &'static str {
        match self.lang {
            Language::Es => "Sin respuesta",
            Language::En => "No response",
        }
    }

    /// Age of the last data received from a node ("seen 3 min ago").
    pub fn last_seen_ago(&self, secs: i64) -> String {
        let amount = format_age(secs);
        match self.lang {
            Language::Es => format!("visto hace {amount}"),
            Language::En => format!("seen {amount} ago"),
        }
    }

    /// Age of the assistant feed ("generated 4 min ago").
    pub fn generated_ago(&self, secs: i64) -> String {
        let amount = format_age(secs);
        match self.lang {
            Language::Es => format!("generado hace {amount}"),
            Language::En => format!("generated {amount} ago"),
        }
    }

    pub fn tab_nodes(&self) -> &'static str {
        match self.lang {
            Language::Es => "Nodos",
            Language::En => "Nodes",
        }
    }

    pub fn tab_assistant(&self) -> &'static str {
        match self.lang {
            Language::Es => "Asistente",
            Language::En => "Assistant",
        }
    }

    pub fn title_trends(&self) -> &'static str {
        match self.lang {
            Language::Es => "TENDENCIAS (15 MIN)",
            Language::En => "TRENDS (15 MIN)",
        }
    }

    pub fn title_nodes_grid(&self) -> &'static str {
        match self.lang {
            Language::Es => "NODOS DEL CLÚSTER",
            Language::En => "CLUSTER NODES",
        }
    }

    pub fn title_assistant(&self) -> &'static str {
        match self.lang {
            Language::Es => "ASISTENTE",
            Language::En => "ASSISTANT",
        }
    }

    pub fn title_notifications(&self) -> &'static str {
        match self.lang {
            Language::Es => "NOTIFICACIONES",
            Language::En => "NOTIFICATIONS",
        }
    }

    pub fn title_agenda(&self) -> &'static str {
        match self.lang {
            Language::Es => "AGENDA",
            Language::En => "AGENDA",
        }
    }

    pub fn title_tasks(&self) -> &'static str {
        match self.lang {
            Language::Es => "TAREAS",
            Language::En => "TASKS",
        }
    }

    pub fn title_briefing(&self) -> &'static str {
        match self.lang {
            Language::Es => "RESUMEN DEL DÍA",
            Language::En => "DAILY BRIEFING",
        }
    }

    pub fn feed_missing(&self) -> &'static str {
        match self.lang {
            Language::Es => "Todavía no hay feed del asistente",
            Language::En => "No assistant feed yet",
        }
    }

    pub fn feed_stale(&self) -> &'static str {
        match self.lang {
            Language::Es => "FEED VIEJO",
            Language::En => "STALE FEED",
        }
    }

    pub fn no_notifications(&self) -> &'static str {
        match self.lang {
            Language::Es => "Sin notificaciones",
            Language::En => "No notifications",
        }
    }

    pub fn no_tasks(&self) -> &'static str {
        match self.lang {
            Language::Es => "Sin tareas pendientes",
            Language::En => "No pending tasks",
        }
    }

    pub fn no_agenda(&self) -> &'static str {
        match self.lang {
            Language::Es => "Sin eventos hoy ni mañana",
            Language::En => "No events today or tomorrow",
        }
    }

    pub fn label_overdue(&self) -> &'static str {
        match self.lang {
            Language::Es => "VENCIDA",
            Language::En => "OVERDUE",
        }
    }

    pub fn label_today(&self) -> &'static str {
        match self.lang {
            Language::Es => "Hoy",
            Language::En => "Today",
        }
    }

    pub fn label_tomorrow(&self) -> &'static str {
        match self.lang {
            Language::Es => "Mañana",
            Language::En => "Tomorrow",
        }
    }

    pub fn label_all_day(&self) -> &'static str {
        match self.lang {
            Language::Es => "todo el día",
            Language::En => "all day",
        }
    }

    pub fn label_containers(&self) -> &'static str {
        match self.lang {
            Language::Es => "Contenedores",
            Language::En => "Containers",
        }
    }

    pub fn label_rain(&self) -> &'static str {
        match self.lang {
            Language::Es => "Lluvia",
            Language::En => "Rain",
        }
    }

    pub fn label_no_data(&self) -> &'static str {
        match self.lang {
            Language::Es => "sin datos",
            Language::En => "no data",
        }
    }

    /// (key, action) pairs for the dashboard footer.
    pub fn footer_keys(&self) -> Vec<(&'static str, &'static str)> {
        vec![
            ("Tab/1-9", self.pick("Pestañas", "Tabs")),
            ("n", self.pick("Ir a", "Go to")),
            ("w", self.pick("Pared", "Wall")),
            ("L", self.pick("Avisos", "Notices")),
            ("s", self.pick("Salvapantallas", "Screensaver")),
            ("+/-", self.pick("Brillo", "Brightness")),
            ("p", self.pick("Preguntar", "Ask")),
            ("c", self.pick("Config", "Config")),
            ("?", self.pick("Ayuda", "Help")),
            ("q", self.pick("Salir", "Quit")),
        ]
    }

    pub fn help_title(&self) -> &'static str {
        match self.lang {
            Language::Es => "AYUDA - TECLAS",
            Language::En => "HELP - KEYS",
        }
    }

    /// (key, description) rows of the help panel. Must fit in 80x24 (22 rows).
    pub fn help_rows(&self) -> Vec<(&'static str, &'static str)> {
        let p = |es, en| self.pick(es, en);
        vec![
            (
                "Tab / ← →",
                p("Pestaña siguiente / anterior", "Next / previous tab"),
            ),
            (
                "1-9  0",
                p(
                    "Ir a una pestaña (0 = la décima)",
                    "Jump to a tab (0 = the tenth)",
                ),
            ),
            (
                p("n + inicial", "n + initial"),
                p(
                    "Saltar a un nodo o vista por su inicial",
                    "Jump to a node or view by initial",
                ),
            ),
            (
                "w",
                p(
                    "Vista pared: números grandes por nodo",
                    "Wall view: big numbers per node",
                ),
            ),
            (
                "L / F2",
                p(
                    "Historial de avisos y acciones",
                    "Notice and action history",
                ),
            ),
            (
                p("s / Espacio", "s / Space"),
                p(
                    "Salvapantallas (cualquier tecla vuelve)",
                    "Screensaver (any key wakes up)",
                ),
            ),
            (
                "+ / -",
                p("Subir / bajar el brillo", "Brightness up / down"),
            ),
            (
                "p  o  /",
                p(
                    "Preguntar al asistente (Esc cancela)",
                    "Ask the assistant (Esc cancels)",
                ),
            ),
            ("c", p("Editor de configuración", "Configuration editor")),
            (
                "S / W / Ctrl+S",
                p("En Config: guardar y aplicar", "In Config: save and apply"),
            ),
            (
                "R / L / Ctrl+R x2",
                p(
                    "En Config: releer / registro / reiniciar",
                    "In Config: re-read / log / restart",
                ),
            ),
            (
                "? / F1",
                p(
                    "Mostrar esta ayuda (también al preguntar)",
                    "Show this help (also while asking)",
                ),
            ),
            (
                "q / Esc",
                p(
                    "Salir: pide confirmar con otra q",
                    "Quit: asks to confirm with another q",
                ),
            ),
            ("", ""),
            (p("ASISTENTE", "ASSISTANT"), ""),
            (
                "↑↓ / j k",
                p("Elegir notificación o tarea", "Pick a notification or task"),
            ),
            (
                "Enter / a",
                p(
                    "Confirmar la notificación elegida",
                    "Acknowledge the picked notification",
                ),
            ),
            (
                "Enter / x",
                p(
                    "Marcar hecha la tarea elegida",
                    "Mark the picked task as done",
                ),
            ),
            (
                "Alt+1-4",
                p(
                    "Al preguntar: sugerencia directa",
                    "While asking: send a suggestion",
                ),
            ),
            (
                "",
                p(
                    "Una crítica sin confirmar avisa en todas las pantallas",
                    "An unacknowledged critical alert shows on every screen",
                ),
            ),
            (
                "",
                p(
                    "Cualquier tecla cierra esta ayuda",
                    "Any key closes this help",
                ),
            ),
        ]
    }

    // ---------------------------------------------------------------- interactive assistant

    /// Footer of the Assistant tab. `kind` is the highlighted item
    /// (None if there is none) and decides which action is offered.
    pub fn assistant_footer_keys(
        &self,
        kind: Option<crate::models::ItemKind>,
    ) -> Vec<(&'static str, &'static str)> {
        use crate::models::ItemKind;
        let es = self.lang == Language::Es;
        let mut keys = vec![("↑↓", if es { "Elegir" } else { "Select" })];
        match kind {
            Some(ItemKind::Notification) => {
                keys.push(("Enter/a", if es { "Confirmar" } else { "Ack" }));
            }
            Some(ItemKind::Task) => {
                keys.push(("Enter/x", if es { "Hecha" } else { "Done" }));
            }
            None => {}
        }
        keys.push(("p", if es { "Preguntar" } else { "Ask" }));
        keys.push(("Tab", if es { "Pestañas" } else { "Tabs" }));
        keys.push(("c", "Config"));
        keys.push(("?", if es { "Ayuda" } else { "Help" }));
        keys.push(("q", if es { "Salir" } else { "Quit" }));
        keys
    }

    pub fn ask_presets(&self) -> [&'static str; 4] {
        match self.lang {
            Language::Es => [
                "¿Cómo está el homelab?",
                "Resumime el día",
                "¿Qué pasó anoche?",
                "¿Qué tengo pendiente?",
            ],
            Language::En => [
                "How is the homelab doing?",
                "Summarize my day",
                "What happened last night?",
                "What is pending for me?",
            ],
        }
    }

    pub fn ask_title(&self) -> &'static str {
        match self.lang {
            Language::Es => "PREGUNTAR AL ASISTENTE",
            Language::En => "ASK THE ASSISTANT",
        }
    }

    pub fn ask_placeholder(&self) -> &'static str {
        match self.lang {
            Language::Es => "Escribí tu pregunta...",
            Language::En => "Type your question...",
        }
    }

    pub fn ask_quick(&self) -> &'static str {
        match self.lang {
            Language::Es => "Preguntas rápidas",
            Language::En => "Quick questions",
        }
    }

    pub fn ask_hint_input(&self) -> [(&'static str, &'static str); 4] {
        match self.lang {
            Language::Es => [
                ("Enter", "Enviar"),
                ("↑↓", "Sugerencias"),
                ("Alt+1-4", "Directo"),
                ("Esc", "Cancelar"),
            ],
            Language::En => [
                ("Enter", "Send"),
                ("Up/Down", "Suggestions"),
                ("Alt+1-4", "Instant"),
                ("Esc", "Cancel"),
            ],
        }
    }

    pub fn ask_thinking(&self, secs: u64) -> String {
        match self.lang {
            Language::Es => format!("pensando... {secs} s (máx. 100 s)"),
            Language::En => format!("thinking... {secs} s (max 100 s)"),
        }
    }

    pub fn ask_hint_waiting(&self) -> [(&'static str, &'static str); 1] {
        match self.lang {
            Language::Es => [("Esc", "Cancelar")],
            Language::En => [("Esc", "Cancel")],
        }
    }

    pub fn ask_answer_title(&self) -> &'static str {
        match self.lang {
            Language::Es => "RESPUESTA DEL ASISTENTE",
            Language::En => "ASSISTANT ANSWER",
        }
    }

    pub fn ask_hint_answer(&self) -> [(&'static str, &'static str); 3] {
        match self.lang {
            Language::Es => [
                ("↑↓ PgUp/PgDn", "Desplazar"),
                ("p", "Otra pregunta"),
                ("Esc", "Cerrar"),
            ],
            Language::En => [
                ("Up/Down PgUp/PgDn", "Scroll"),
                ("p", "Another question"),
                ("Esc", "Close"),
            ],
        }
    }

    pub fn ask_failed_title(&self) -> &'static str {
        match self.lang {
            Language::Es => "NO SE PUDO RESPONDER",
            Language::En => "COULD NOT ANSWER",
        }
    }

    pub fn ask_hint_failed(&self) -> [(&'static str, &'static str); 2] {
        match self.lang {
            Language::Es => [("Enter", "Reintentar"), ("Esc", "Cerrar")],
            Language::En => [("Enter", "Retry"), ("Esc", "Close")],
        }
    }

    pub fn action_no_id(&self) -> &'static str {
        match self.lang {
            Language::Es => "Este ítem no tiene id (feed viejo): no se puede confirmar",
            Language::En => "This item has no id (old feed): cannot be acknowledged",
        }
    }

    pub fn confirm_done(&self) -> &'static str {
        match self.lang {
            Language::Es => "x de nuevo para confirmar",
            Language::En => "press x again to confirm",
        }
    }

    pub fn critical_dismissed_local(&self) -> &'static str {
        match self.lang {
            Language::Es => {
                "Crítica descartada solo en este kiosk (sin id, no se confirma en el agente)"
            }
            Language::En => {
                "Critical dismissed on this kiosk only (no id, not acknowledged on the agent)"
            }
        }
    }

    pub fn action_failed(&self, reason: &str) -> String {
        match self.lang {
            Language::Es => format!("No se pudo confirmar, vuelve a aparecer: {reason}"),
            Language::En => format!("Could not confirm, item restored: {reason}"),
        }
    }

    pub fn label_health(&self) -> &'static str {
        match self.lang {
            Language::Es => "Salud",
            Language::En => "Health",
        }
    }

    /// Who wrote the briefing: "llm" -> AI, "rules" -> rules.
    pub fn briefing_source_label(&self, source: &str) -> String {
        match (source.trim().to_lowercase().as_str(), self.lang) {
            ("llm" | "ai" | "ia", Language::Es) => "IA".to_string(),
            ("llm" | "ai" | "ia", Language::En) => "AI".to_string(),
            ("rules" | "reglas", Language::Es) => "reglas".to_string(),
            ("rules" | "reglas", Language::En) => "rules".to_string(),
            (other, _) => other.chars().take(10).collect(),
        }
    }

    pub fn critical_title(&self) -> &'static str {
        match self.lang {
            Language::Es => "CRÍTICO",
            Language::En => "CRITICAL",
        }
    }

    pub fn critical_hint_here(&self) -> &'static str {
        match self.lang {
            Language::Es => "Enter: confirmar",
            Language::En => "Enter: acknowledge",
        }
    }

    pub fn critical_hint_elsewhere(&self) -> &'static str {
        match self.lang {
            Language::Es => "Pestaña Asistente: Enter confirma",
            Language::En => "Assistant tab: Enter acknowledges",
        }
    }

    pub fn title_next_event(&self) -> &'static str {
        match self.lang {
            Language::Es => "PRÓXIMO EVENTO",
            Language::En => "NEXT EVENT",
        }
    }

    /// Countdown: "in 1 h 20 min", "in 5 min", "now".
    pub fn in_duration(&self, secs: i64) -> String {
        let mins = (secs.max(0) + 30) / 60; // round to the nearest minute
        let (h, m) = (mins / 60, mins % 60);
        let amount = match (h, m) {
            (0, 0) => {
                return match self.lang {
                    Language::Es => "ahora".to_string(),
                    Language::En => "now".to_string(),
                }
            }
            (0, m) => format!("{m} min"),
            (h, 0) => format!("{h} h"),
            (h, m) => format!("{h} h {m} min"),
        };
        match self.lang {
            Language::Es => format!("en {amount}"),
            Language::En => format!("in {amount}"),
        }
    }

    pub fn never_seen(&self) -> &'static str {
        match self.lang {
            Language::Es => "sin datos desde el arranque",
            Language::En => "no data since startup",
        }
    }

    pub fn tab_local(&self) -> &'static str {
        match self.lang {
            Language::Es => "Local",
            Language::En => "Local",
        }
    }

    pub fn tab_hint(&self) -> &'static str {
        match self.lang {
            Language::Es => "[Tab / 1-9: Cambiar Pestaña]",
            Language::En => "[Tab / 1-9: Switch Tab]",
        }
    }

    // Built-in config editor
    pub fn title_config_editor(&self) -> &'static str {
        match self.lang {
            Language::Es => "CONFIGURACIÓN DEL SISTEMA",
            Language::En => "SYSTEM CONFIGURATION",
        }
    }

    pub fn config_help_nav(&self) -> &'static str {
        match self.lang {
            Language::Es => "[↑/↓: Navegar | ←/→/Enter: Cambiar valor | s: Guardar | Esc: Volver]",
            Language::En => "[↑/↓: Navigate | ←/→/Enter: Change value | s: Save | Esc: Exit]",
        }
    }

    pub fn label_cfg_language(&self) -> &'static str {
        match self.lang {
            Language::Es => "Idioma de la interfaz",
            Language::En => "Interface Language",
        }
    }

    pub fn label_cfg_theme(&self) -> &'static str {
        match self.lang {
            Language::Es => "Tema visual de colores",
            Language::En => "Color Theme",
        }
    }

    pub fn label_cfg_icon_style(&self) -> &'static str {
        match self.lang {
            Language::Es => "Estilo de iconos",
            Language::En => "Icon Style",
        }
    }

    pub fn label_cfg_border_style(&self) -> &'static str {
        match self.lang {
            Language::Es => "Estilo de bordes de cajas",
            Language::En => "Box Border Style",
        }
    }

    pub fn label_cfg_clock_size(&self) -> &'static str {
        match self.lang {
            Language::Es => "Tamaño reloj en salvapantalla",
            Language::En => "Standby Clock Size",
        }
    }

    pub fn label_cfg_standby_timeout(&self) -> &'static str {
        match self.lang {
            Language::Es => "Tiempo para salvapantalla",
            Language::En => "Screensaver Timeout",
        }
    }

    pub fn label_cfg_brightness_enabled(&self) -> &'static str {
        match self.lang {
            Language::Es => "Control de brillo activo",
            Language::En => "Brightness Control Enabled",
        }
    }

    pub fn label_cfg_brightness_active(&self) -> &'static str {
        match self.lang {
            Language::Es => "Brillo en modo activo",
            Language::En => "Active Brightness Level",
        }
    }

    pub fn label_cfg_brightness_standby(&self) -> &'static str {
        match self.lang {
            Language::Es => "Brillo en salvapantalla",
            Language::En => "Standby Brightness Level",
        }
    }

    pub fn label_cfg_auto_dim(&self) -> &'static str {
        match self.lang {
            Language::Es => "Atenuación automática en standby",
            Language::En => "Auto-Dimming in Standby",
        }
    }

    pub fn label_cfg_remote_enabled(&self) -> &'static str {
        match self.lang {
            Language::Es => "Monitoreo multi-servidor (Nodos)",
            Language::En => "Multi-Server Monitoring (Nodes)",
        }
    }

    pub fn label_cfg_addons_enabled(&self) -> &'static str {
        match self.lang {
            Language::Es => "Ejecutar scripts addons (addons.d/)",
            Language::En => "Run Addon Scripts (addons.d/)",
        }
    }

    pub fn btn_save_config(&self) -> &'static str {
        match self.lang {
            Language::Es => "[ GUARDAR Y APLICAR CAMBIOS (Enter / 's') ]",
            Language::En => "[ SAVE AND APPLY CHANGES (Enter / 's') ]",
        }
    }

    pub fn btn_discard_config(&self) -> &'static str {
        match self.lang {
            Language::Es => "[ DESCARTAR Y SALIR (Esc) ]",
            Language::En => "[ DISCARD AND EXIT (Esc) ]",
        }
    }

    pub fn msg_config_saved(&self) -> &'static str {
        match self.lang {
            Language::Es => "Configuración guardada en config.yaml con éxito!",
            Language::En => "Configuration saved to config.yaml successfully!",
        }
    }

    // ---------------------------------------------------------------- HUD labels (DENNŌ)

    /// Short label of the help panel.
    pub fn hud_help_label(&self) -> &'static str {
        match self.lang {
            Language::Es => "AYUDA",
            Language::En => "HELP",
        }
    }

    /// Short label of the server alerts banner.
    pub fn hud_alerts_label(&self) -> &'static str {
        match self.lang {
            Language::Es => "ALERTAS",
            Language::En => "ALERTS",
        }
    }

    /// Fixed word for an alert severity (colour is never the only cue).
    pub fn hud_severity_word(&self, sev: &crate::models::AlertSeverity) -> &'static str {
        use crate::models::AlertSeverity;
        match (sev, self.lang) {
            (AlertSeverity::Critical, Language::Es) => "CRÍTICA",
            (AlertSeverity::Critical, Language::En) => "CRITICAL",
            (AlertSeverity::Warning, Language::Es) => "AVISO",
            (AlertSeverity::Warning, Language::En) => "WARNING",
            (AlertSeverity::Info, _) => "INFO",
        }
    }

    /// Label of the uptime readout in the header.
    pub fn hud_uptime_label(&self) -> &'static str {
        match self.lang {
            Language::Es => "UPTIME",
            Language::En => "UPTIME",
        }
    }
}

// ---------------------------------------------------------------- HUD cards (DENNŌ)

impl I18n {
    /// HUD label of the CPU/RAM card
    pub fn hud_label_system(&self) -> &'static str {
        match self.lang {
            Language::Es => "SISTEMA",
            Language::En => "SYSTEM",
        }
    }

    /// HUD label of the disks card
    pub fn hud_label_storage(&self) -> &'static str {
        match self.lang {
            Language::Es => "ALMACENAMIENTO",
            Language::En => "STORAGE",
        }
    }

    /// HUD label of the network card
    pub fn hud_label_network(&self) -> &'static str {
        match self.lang {
            Language::Es => "RED",
            Language::En => "NETWORK",
        }
    }

    /// HUD label of the remote nodes card
    pub fn hud_label_nodes(&self) -> &'static str {
        match self.lang {
            Language::Es => "NODOS REMOTOS",
            Language::En => "REMOTE NODES",
        }
    }

    /// HUD label of the addons card
    pub fn hud_label_addons(&self) -> &'static str {
        match self.lang {
            Language::Es => "ADDONS Y SERVICIOS",
            Language::En => "ADDONS & SERVICES",
        }
    }

    /// HUD label of the weather card
    pub fn hud_label_weather(&self) -> &'static str {
        match self.lang {
            Language::Es => "CLIMA",
            Language::En => "WEATHER",
        }
    }

    /// HUD label of the calendar card
    pub fn hud_label_calendar(&self) -> &'static str {
        match self.lang {
            Language::Es => "AGENDA",
            Language::En => "SCHEDULE",
        }
    }

    /// System load average
    pub fn label_load(&self) -> &'static str {
        match self.lang {
            Language::Es => "CARGA",
            Language::En => "LOAD",
        }
    }

    /// Cached memory
    pub fn label_cache(&self) -> &'static str {
        match self.lang {
            Language::Es => "CACHÉ",
            Language::En => "CACHE",
        }
    }

    /// Network latency
    pub fn label_ping(&self) -> &'static str {
        match self.lang {
            Language::Es => "PING",
            Language::En => "PING",
        }
    }

    /// Docker not available
    pub fn label_docker_inactive(&self) -> &'static str {
        match self.lang {
            Language::Es => "inactivo",
            Language::En => "inactive",
        }
    }

    /// Disks card with no mounts
    pub fn no_mounts(&self) -> &'static str {
        match self.lang {
            Language::Es => "Sin puntos de montaje configurados.",
            Language::En => "No mounts configured.",
        }
    }

    /// Disk that does not respond
    pub fn label_disk_inaccessible(&self) -> &'static str {
        match self.lang {
            Language::Es => "SIN ACCESO",
            Language::En => "OFFLINE / INACCESSIBLE",
        }
    }

    /// Empty addons card
    pub fn no_addons(&self) -> &'static str {
        match self.lang {
            Language::Es => "No hay addons activos en addons.d/",
            Language::En => "No active addons in addons.d/",
        }
    }

    /// Addon with neither data nor error
    pub fn label_addon_inactive(&self) -> &'static str {
        match self.lang {
            Language::Es => "Inactivo",
            Language::En => "Inactive",
        }
    }

    /// High temperature (warning)
    pub fn label_temp_high(&self) -> &'static str {
        match self.lang {
            Language::Es => "CALIENTE",
            Language::En => "HOT",
        }
    }

    /// Critical temperature (alert)
    pub fn label_temp_critical(&self) -> &'static str {
        match self.lang {
            Language::Es => "CRÍTICA",
            Language::En => "CRITICAL",
        }
    }
}

// ---------------------------------------------------------------- assistant and questions (DENNŌ)

impl I18n {
    /// Label of the question box (operator console)
    pub fn hud_label_ask(&self) -> &'static str {
        match self.lang {
            Language::Es => "PREGUNTAR",
            Language::En => "ASK",
        }
    }

    /// Label of the answer well
    pub fn hud_label_answer(&self) -> &'static str {
        match self.lang {
            Language::Es => "RESPUESTA",
            Language::En => "ANSWER",
        }
    }

    /// Task due before today
    pub fn task_due_overdue(&self) -> &'static str {
        match self.lang {
            Language::Es => "ATRASADA",
            Language::En => "OVERDUE",
        }
    }

    /// Task due today
    pub fn task_due_today(&self) -> &'static str {
        match self.lang {
            Language::Es => "VENCE HOY",
            Language::En => "DUE TODAY",
        }
    }

    /// Task due tomorrow
    pub fn task_due_tomorrow(&self) -> &'static str {
        match self.lang {
            Language::Es => "MAÑANA",
            Language::En => "TOMORROW",
        }
    }

    /// Severity word of a notification
    pub fn severity_word(&self, critical: bool, warning: bool) -> &'static str {
        match (critical, warning, self.lang) {
            (true, _, Language::Es) => "CRÍTICO",
            (true, _, Language::En) => "CRITICAL",
            (false, true, Language::Es) => "AVISO",
            (false, true, Language::En) => "WARNING",
            _ => "INFO",
        }
    }

    /// Title of the strip asking to confirm a task as done
    pub fn confirm_task_title(&self, task: &str) -> String {
        match self.lang {
            Language::Es => format!("¿MARCAR COMO HECHA? {task}"),
            Language::En => format!("MARK AS DONE? {task}"),
        }
    }

    pub fn word_confirm(&self) -> &'static str {
        match self.lang {
            Language::Es => "CONFIRMAR",
            Language::En => "CONFIRM",
        }
    }

    pub fn word_cancel(&self) -> &'static str {
        match self.lang {
            Language::Es => "CANCELAR",
            Language::En => "CANCEL",
        }
    }

    /// Wait limit of a question (shown next to the elapsed time)
    pub fn ask_wait_limit(&self) -> &'static str {
        match self.lang {
            Language::Es => "máx. 01:40",
            Language::En => "max 01:40",
        }
    }
}

// Node views (grid and remote node tab)
impl I18n {
    /// Tag of the local node in the grid
    pub fn hud_tag_local(&self) -> &'static str {
        "LOCAL"
    }

    /// Tag of a remote node in the grid
    pub fn hud_tag_remote(&self) -> &'static str {
        match self.lang {
            Language::Es => "REMOTO",
            Language::En => "REMOTE",
        }
    }

    /// HUD label of a node's process list
    pub fn hud_label_processes(&self) -> &'static str {
        match self.lang {
            Language::Es => "PROCESOS",
            Language::En => "PROCESSES",
        }
    }

    /// HUD label of a node's containers
    pub fn hud_label_containers(&self) -> &'static str {
        match self.lang {
            Language::Es => "CONTENEDORES",
            Language::En => "CONTAINERS",
        }
    }

    /// Title of the remote-node-down notice
    pub fn remote_offline_title(&self) -> &'static str {
        match self.lang {
            Language::Es => "SERVIDOR REMOTO FUERA DE LÍNEA",
            Language::En => "REMOTE SERVER OFFLINE",
        }
    }

    pub fn label_address(&self) -> &'static str {
        match self.lang {
            Language::Es => "DIRECCIÓN",
            Language::En => "ADDRESS",
        }
    }

    pub fn label_diagnosis(&self) -> &'static str {
        match self.lang {
            Language::Es => "DIAGNÓSTICO",
            Language::En => "DIAGNOSIS",
        }
    }

    pub fn label_host(&self) -> &'static str {
        "HOST"
    }

    /// What to check on the down server (the next line is the command)
    pub fn remote_offline_hint(&self) -> &'static str {
        match self.lang {
            Language::Es => "Verificá que 'sentinux --agent' esté corriendo en ese servidor:",
            Language::En => "Check that 'sentinux --agent' is running on that server:",
        }
    }

    /// After the `[Tab]` `[1]` keys
    pub fn remote_back_hint(&self) -> &'static str {
        match self.lang {
            Language::Es => "volver al servidor local",
            Language::En => "back to the local server",
        }
    }

    pub fn remote_no_containers(&self) -> &'static str {
        match self.lang {
            Language::Es => "Sin contenedores activos en este nodo.",
            Language::En => "No active containers on this node.",
        }
    }
}

// ---------------------------------------------------------------- screensaver and editor (DENNŌ)

impl I18n {
    /// Label of the screensaver title card ("SESSION 304")
    pub fn label_session(&self) -> &'static str {
        match self.lang {
            Language::Es => "SESIÓN",
            Language::En => "SESSION",
        }
    }

    /// Full weekday name in UPPERCASE
    pub fn weekday_upper(&self, day: chrono::Weekday) -> &'static str {
        use chrono::Weekday::*;
        match (self.lang, day) {
            (Language::Es, Mon) => "LUNES",
            (Language::Es, Tue) => "MARTES",
            (Language::Es, Wed) => "MIÉRCOLES",
            (Language::Es, Thu) => "JUEVES",
            (Language::Es, Fri) => "VIERNES",
            (Language::Es, Sat) => "SÁBADO",
            (Language::Es, Sun) => "DOMINGO",
            (Language::En, Mon) => "MONDAY",
            (Language::En, Tue) => "TUESDAY",
            (Language::En, Wed) => "WEDNESDAY",
            (Language::En, Thu) => "THURSDAY",
            (Language::En, Fri) => "FRIDAY",
            (Language::En, Sat) => "SATURDAY",
            (Language::En, Sun) => "SUNDAY",
        }
    }

    /// Three-letter month abbreviation in UPPERCASE (1 = January)
    pub fn month_abbr_upper(&self, month: u32) -> &'static str {
        const ES: [&str; 12] = [
            "ENE", "FEB", "MAR", "ABR", "MAY", "JUN", "JUL", "AGO", "SEP", "OCT", "NOV", "DIC",
        ];
        const EN: [&str; 12] = [
            "JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC",
        ];
        let i = (month.clamp(1, 12) - 1) as usize;
        match self.lang {
            Language::Es => ES[i],
            Language::En => EN[i],
        }
    }

    /// Short date of the session label: "SATURDAY 31 OCT"
    pub fn session_date(&self, dt: &DateTime<Local>) -> String {
        format!(
            "{} {} {}",
            self.weekday_upper(dt.weekday()),
            dt.day(),
            self.month_abbr_upper(dt.month())
        )
    }

    /// Own node on the screensaver nodes page
    pub fn label_local(&self) -> &'static str {
        "LOCAL"
    }

    /// Label of the config editor badge
    pub fn hud_label_config(&self) -> &'static str {
        match self.lang {
            Language::Es => "CONFIGURACIÓN",
            Language::En => "SETTINGS",
        }
    }

    /// Words of the editor key bar: navigate, change, apply, save, back, reload
    pub fn config_key_words(&self) -> [&'static str; 6] {
        match self.lang {
            Language::Es => [
                "NAVEGAR", "CAMBIAR", "APLICAR", "GUARDAR", "VOLVER", "RECARGAR",
            ],
            Language::En => ["NAVIGATE", "CHANGE", "APPLY", "SAVE", "BACK", "RELOAD"],
        }
    }

    // ---------------------------------------------------------------- config reload

    pub fn cfg_applied(&self, path: &str) -> String {
        match self.lang {
            Language::Es => format!("✓ Configuración aplicada (guardada en {path})"),
            Language::En => format!("✓ Configuration applied (saved to {path})"),
        }
    }

    pub fn cfg_save_error(&self, err: &str) -> String {
        match self.lang {
            Language::Es => format!("✗ Error al guardar: {err}"),
            Language::En => format!("✗ Error saving: {err}"),
        }
    }

    pub fn cfg_reloaded(&self, path: &str) -> String {
        match self.lang {
            Language::Es => format!("✓ Configuración recargada desde {path}"),
            Language::En => format!("✓ Configuration reloaded from {path}"),
        }
    }

    pub fn cfg_reload_error(&self, err: &str) -> String {
        match self.lang {
            Language::Es => format!("✗ Error en config.yaml (se mantiene la actual): {err}"),
            Language::En => format!("✗ Error in config.yaml (keeping current one): {err}"),
        }
    }

    /// Save blocked because the file on disk does not parse.
    pub fn cfg_save_blocked(&self) -> &'static str {
        match self.lang {
            Language::Es => "✗ config.yaml en disco es inválido: corrígelo y pulsa R (no se guarda para no pisarlo)",
            Language::En => "✗ config.yaml on disk is invalid: fix it and press R (not saving to avoid overwriting it)",
        }
    }

    pub fn cfg_reexec_unsupported(&self) -> &'static str {
        match self.lang {
            Language::Es => "✗ Reiniciar el proceso solo está disponible en Linux",
            Language::En => "✗ Restarting the process is only available on Linux",
        }
    }

    /// Title of the persistent alert when config.yaml does not parse at startup.
    pub fn alert_config_invalid(&self) -> &'static str {
        match self.lang {
            Language::Es => "config.yaml inválido: usando valores por defecto",
            Language::En => "Invalid config.yaml: using defaults",
        }
    }

    pub fn alert_input_failed(&self) -> &'static str {
        match self.lang {
            Language::Es => "Fallo del teclado (reintentando)",
            Language::En => "Keyboard failure (retrying)",
        }
    }

    // --- Alerts generated by the evaluator (collectors/alert_evaluator.rs) ---

    pub fn alert_disk_unavailable_title(&self, label: &str, is_network: bool) -> String {
        match (self.lang, is_network) {
            (Language::Es, true) => format!("Almacenamiento de red desconectado: {label}"),
            (Language::Es, false) => format!("Disco inaccesible: {label}"),
            (Language::En, true) => format!("Network Storage Disconnected: {label}"),
            (Language::En, false) => format!("Disk Unreachable: {label}"),
        }
    }

    pub fn alert_disk_unavailable_msg(&self, mount: &str) -> String {
        match self.lang {
            Language::Es => {
                format!("El punto de montaje '{mount}' no responde o está desconectado.")
            }
            Language::En => {
                format!("Mount point '{mount}' is not responding or is disconnected.")
            }
        }
    }

    pub fn alert_disk_full_title(&self, label: &str) -> String {
        match self.lang {
            Language::Es => format!("Espacio en disco crítico: {label}"),
            Language::En => format!("Critical Disk Space: {label}"),
        }
    }

    pub fn alert_disk_full_msg(&self, pct: f64, used: &str, total: &str, free: &str) -> String {
        match self.lang {
            Language::Es => format!("Uso al {pct:.1}% ({used}/{total}). Quedan solo {free}."),
            Language::En => format!("Usage at {pct:.1}% ({used}/{total}). Only {free} left."),
        }
    }

    pub fn alert_cpu_temp_title(&self) -> &'static str {
        match self.lang {
            Language::Es => "Procesador sobrecalentado",
            Language::En => "Processor Overheating",
        }
    }

    pub fn alert_cpu_temp_msg(&self, temp: f32, threshold: f32) -> String {
        match self.lang {
            Language::Es => {
                format!("La temperatura de la CPU llegó a {temp:.1}°C (umbral: {threshold:.1}°C).")
            }
            Language::En => {
                format!("CPU temperature reached {temp:.1}°C (threshold: {threshold:.1}°C).")
            }
        }
    }

    pub fn alert_cpu_high_title(&self) -> &'static str {
        match self.lang {
            Language::Es => "Uso alto de CPU",
            Language::En => "High CPU Usage",
        }
    }

    pub fn alert_cpu_high_msg(&self, pct: f32) -> String {
        match self.lang {
            Language::Es => format!("El procesador está al {pct:.1}% de carga sostenida."),
            Language::En => format!("The processor is at {pct:.1}% sustained load."),
        }
    }

    pub fn alert_ram_high_title(&self) -> &'static str {
        match self.lang {
            Language::Es => "RAM saturada",
            Language::En => "RAM Saturated",
        }
    }

    pub fn alert_ram_high_msg(&self, pct: f32, used_gb: f64) -> String {
        match self.lang {
            Language::Es => format!("Uso de RAM al {pct:.1}% ({used_gb:.1} GB usados)."),
            Language::En => format!("RAM usage at {pct:.1}% ({used_gb:.1} GB used)."),
        }
    }

    pub fn alert_net_offline_title(&self) -> &'static str {
        match self.lang {
            Language::Es => "Sin conexión a Internet",
            Language::En => "No Internet Connection",
        }
    }

    pub fn alert_net_offline_msg(&self, target: &str) -> String {
        match self.lang {
            Language::Es => format!(
                "Sin respuesta de ping de {target} (posible caída de red o puerta de enlace inalcanzable)."
            ),
            Language::En => format!(
                "No ping reply from {target} (possible network outage or unreachable gateway)."
            ),
        }
    }

    pub fn alert_docker_unhealthy_title(&self, name: &str) -> String {
        match self.lang {
            Language::Es => format!("Contenedor Docker con problemas: {name}"),
            Language::En => format!("Unhealthy Docker Container: {name}"),
        }
    }

    pub fn alert_docker_unhealthy_msg(&self, status: &str) -> String {
        match self.lang {
            Language::Es => format!("El contenedor informa el estado '{status}'."),
            Language::En => format!("The container reports status '{status}'."),
        }
    }

    pub fn alert_node_offline_title(&self, name: &str) -> String {
        match self.lang {
            Language::Es => format!("Servidor remoto desconectado: {name}"),
            Language::En => format!("Remote Server Disconnected: {name}"),
        }
    }

    pub fn alert_node_offline_msg(&self, address: &str, reason: Option<&str>) -> String {
        match self.lang {
            Language::Es => format!(
                "El servidor remoto en '{address}' no responde ({}).",
                reason.unwrap_or("Sin respuesta")
            ),
            Language::En => format!(
                "The remote server at '{address}' is not responding ({}).",
                reason.unwrap_or("No response")
            ),
        }
    }

    pub fn alert_node_disk_title(&self, node: &str, label: &str) -> String {
        match self.lang {
            Language::Es => format!("Espacio en disco de {node} ({label})"),
            Language::En => format!("Disk Space on {node} ({label})"),
        }
    }

    pub fn alert_node_disk_msg(&self, mount: &str, pct: f64, free: &str) -> String {
        match self.lang {
            Language::Es => format!("Disco '{mount}' al {pct:.1}% de uso. Quedan {free}."),
            Language::En => format!("Disk '{mount}' at {pct:.1}% usage. {free} left."),
        }
    }

    pub fn alert_node_cpu_title(&self, node: &str) -> String {
        match self.lang {
            Language::Es => format!("CPU alta en {node}"),
            Language::En => format!("High CPU on {node}"),
        }
    }

    pub fn alert_node_cpu_msg(&self, pct: f32) -> String {
        match self.lang {
            Language::Es => format!("Uso de CPU al {pct:.1}%."),
            Language::En => format!("CPU usage at {pct:.1}%."),
        }
    }

    pub fn alert_node_ram_title(&self, node: &str) -> String {
        match self.lang {
            Language::Es => format!("RAM saturada en {node}"),
            Language::En => format!("RAM Saturated on {node}"),
        }
    }

    pub fn alert_node_ram_msg(&self, pct: f32) -> String {
        match self.lang {
            Language::Es => format!("Uso de RAM al {pct:.1}%."),
            Language::En => format!("RAM usage at {pct:.1}%."),
        }
    }
}

/// "45 s", "3 min", "2 h", "1 d"
fn format_age(secs: i64) -> String {
    let secs = secs.max(0);
    if secs < 60 {
        format!("{secs} s")
    } else if secs < 3600 {
        format!("{} min", secs / 60)
    } else if secs < 86_400 {
        format!("{} h", secs / 3600)
    } else {
        format!("{} d", secs / 86_400)
    }
}

// ------------------------------------------------------------- themes, stateful config editor,
// freshness, wall view
impl I18n {
    fn pick(&self, es: &'static str, en: &'static str) -> &'static str {
        match self.lang {
            Language::Es => es,
            Language::En => en,
        }
    }

    pub fn label_cfg_color_mode(&self) -> &'static str {
        self.pick("Profundidad de color", "Color depth")
    }
    pub fn label_cfg_night_mode(&self) -> &'static str {
        self.pick("Modo noche (paleta ámbar)", "Night mode (amber palette)")
    }
    pub fn label_cfg_layout(&self) -> &'static str {
        self.pick("Vista de la pestaña Local", "Local tab layout")
    }
    pub fn cfg_err_standby_above_active(&self) -> &'static str {
        self.pick(
            "el brillo en salvapantalla no puede superar al activo",
            "standby brightness cannot exceed active brightness",
        )
    }
    pub fn cfg_warn_no_servers(&self) -> &'static str {
        self.pick(
            "no hay servidores en remote_nodes.servers (config.yaml)",
            "no servers in remote_nodes.servers (config.yaml)",
        )
    }
    pub fn cfg_warn_night_hours(&self) -> &'static str {
        self.pick(
            "night_from/night_to inválidos (HH:MM): el modo noche no se activará",
            "invalid night_from/night_to (HH:MM): night mode will not turn on",
        )
    }

    pub fn cfg_confirm_discard(&self, n: usize) -> String {
        match self.lang {
            Language::Es => format!("{n} cambio(s) sin guardar: Esc otra vez descarta, S guarda"),
            Language::En => format!("{n} unsaved change(s): Esc again discards, S saves"),
        }
    }
    pub fn cfg_confirm_reexec(&self) -> &'static str {
        self.pick(
            "Ctrl+R otra vez para reiniciar Sentinux (recarga completa)",
            "Ctrl+R again to restart Sentinux (full reload)",
        )
    }
    pub fn cfg_reexecuting(&self) -> &'static str {
        self.pick("RECARGANDO…", "RELOADING…")
    }
    pub fn cfg_saving(&self) -> &'static str {
        self.pick("Guardando y aplicando…", "Saving and applying…")
    }
    pub fn cfg_invalid(&self, msg: &str) -> String {
        match self.lang {
            Language::Es => format!("✗ No se guardó: {msg}"),
            Language::En => format!("✗ Not saved: {msg}"),
        }
    }
    pub fn cfg_toast_applied(&self) -> &'static str {
        self.pick(
            "APLICADO: configuración nueva en uso",
            "APPLIED: new configuration in use",
        )
    }

    pub fn btn_reload_config(&self) -> &'static str {
        self.pick(
            "[ RELEER CONFIG.YAML DE DISCO (R) ]",
            "[ RELOAD CONFIG.YAML FROM DISK (R) ]",
        )
    }
    pub fn btn_reexec(&self) -> &'static str {
        self.pick(
            "[ RECARGA COMPLETA: REINICIAR (Ctrl+R ×2) ]",
            "[ FULL RELOAD: RESTART (Ctrl+R ×2) ]",
        )
    }
    /// Short tag describing how a field is applied.
    pub fn cfg_apply_tag(&self, apply: crate::ui::config_form::Apply) -> &'static str {
        use crate::ui::config_form::Apply;
        match apply {
            Apply::Live => self.pick("VIVO", "LIVE"),
            Apply::OnSave => self.pick("AL GUARDAR", "ON SAVE"),
            Apply::Reexec => self.pick("CTRL+R", "CTRL+R"),
        }
    }
    /// Explanation of the selected field (status line when there is no other message).
    pub fn cfg_apply_hint(&self, apply: crate::ui::config_form::Apply) -> &'static str {
        use crate::ui::config_form::Apply;
        match apply {
            Apply::Live => self.pick(
                "se ve ya en esta pantalla; se aplica a todo al guardar",
                "previewed here right away; applied everywhere on save",
            ),
            Apply::OnSave => self.pick(
                "se aplica al guardar, sin reiniciar (colectores incluidos)",
                "applied on save, no restart (collectors included)",
            ),
            Apply::Reexec => self.pick(
                "requiere recarga completa (Ctrl+R) tras guardar",
                "requires a full reload (Ctrl+R) after saving",
            ),
        }
    }
    pub fn cfg_dirty(&self, n: usize) -> String {
        match (self.lang, n) {
            (_, 0) => self.pick("SIN CAMBIOS", "NO CHANGES").to_string(),
            (Language::Es, 1) => "1 CAMBIO SIN GUARDAR".to_string(),
            (Language::Es, n) => format!("{n} CAMBIOS SIN GUARDAR"),
            (Language::En, 1) => "1 UNSAVED CHANGE".to_string(),
            (Language::En, n) => format!("{n} UNSAVED CHANGES"),
        }
    }
    pub fn cfg_was(&self) -> &'static str {
        self.pick("era", "was")
    }
    pub fn cfg_lamp_saving(&self) -> &'static str {
        self.pick("GUARDANDO", "SAVING")
    }
    pub fn cfg_lamp_applied(&self) -> &'static str {
        self.pick("APLICADO", "APPLIED")
    }
    pub fn cfg_lamp_error(&self) -> &'static str {
        self.pick("ERROR", "ERROR")
    }
    pub fn cfg_lamp_confirm(&self) -> &'static str {
        self.pick("CONFIRMAR", "CONFIRM")
    }
    pub fn cfg_lamp_warning(&self) -> &'static str {
        self.pick("AVISO", "WARNING")
    }
    // ---------------------------------------------------------------- global status and notices

    pub fn status_nominal(&self) -> &'static str {
        self.pick("TODO NOMINAL", "ALL NOMINAL")
    }
    pub fn status_attention(&self, n: usize) -> String {
        format!("{n} {}", self.pick("ATENCIÓN", "WARNING"))
    }
    pub fn status_critical(&self, n: usize) -> String {
        format!("{n} {}", self.pick("CRÍTICO", "CRITICAL"))
    }
    pub fn status_nodes(&self) -> &'static str {
        self.pick("NODOS", "NODES")
    }
    pub fn status_data_age(&self, age: &str) -> String {
        match self.lang {
            Language::Es => format!("DATOS hace {age}"),
            Language::En => format!("DATA {age} old"),
        }
    }
    pub fn status_data_none(&self) -> &'static str {
        self.pick("DATOS --", "DATA --")
    }
    pub fn quit_prompt(&self) -> &'static str {
        self.pick(
            "¿Salir? q confirma, otra tecla cancela",
            "Quit? q confirms, any other key cancels",
        )
    }
    pub fn jump_prompt(&self) -> &'static str {
        self.pick(
            "Ir a: pulse la inicial de la pestaña (otra tecla cancela)",
            "Go to: press the tab's initial (any other key cancels)",
        )
    }
    pub fn history_title(&self) -> &'static str {
        self.pick("HISTORIAL DE AVISOS", "NOTICE HISTORY")
    }
    pub fn history_alerts(&self) -> &'static str {
        self.pick("ALERTAS ACTIVAS", "ACTIVE ALERTS")
    }
    pub fn history_recent(&self) -> &'static str {
        self.pick("AVISOS Y ACCIONES RECIENTES", "RECENT NOTICES AND ACTIONS")
    }
    pub fn history_keys(&self) -> &'static str {
        self.pick(
            "↑↓ desplazar  ·  otra tecla cierra",
            "↑↓ scroll  ·  any other key closes",
        )
    }
    pub fn opening_view(&self, name: &str) -> String {
        match self.lang {
            Language::Es => format!("Abriendo {name}…"),
            Language::En => format!("Opening {name}…"),
        }
    }
    pub fn wall_offline(&self) -> &'static str {
        self.pick("SIN CONEXIÓN", "OFFLINE")
    }
    pub fn wall_worst_disk(&self) -> &'static str {
        self.pick("DISCO", "DISK")
    }
    pub fn wall_title(&self) -> &'static str {
        self.pick("PARED", "WALL")
    }

    pub fn notices_title(&self) -> &'static str {
        self.pick("REGISTRO DE AVISOS", "NOTICE LOG")
    }
    pub fn notices_empty(&self) -> &'static str {
        self.pick("sin avisos desde el arranque", "no notices since startup")
    }
    /// Extra keys in the editor footer: restart and log.
    pub fn config_key_words_extra(&self) -> [&'static str; 2] {
        [
            self.pick("REINICIAR", "RESTART"),
            self.pick("REGISTRO", "LOG"),
        ]
    }
    pub fn reloading_title(&self) -> &'static str {
        self.pick("RECARGA COMPLETA", "FULL RELOAD")
    }
    pub fn reloading_body(&self) -> &'static str {
        self.pick(
            "Reiniciando Sentinux con la configuración de disco…",
            "Restarting Sentinux with the configuration on disk…",
        )
    }

    pub fn fresh_delayed(&self, secs: u64) -> String {
        let age = format_age(secs as i64);
        match self.lang {
            Language::Es => format!("RETRASADO {age}"),
            Language::En => format!("DELAYED {age}"),
        }
    }
    pub fn fresh_stale(&self, secs: u64) -> String {
        let age = format_age(secs as i64);
        match self.lang {
            Language::Es => format!("OBSOLETO {age}"),
            Language::En => format!("STALE {age}"),
        }
    }
    /// Chart scale: `max 12.4 MB/s`
    pub fn scale_max(&self, value: &str) -> String {
        match self.lang {
            Language::Es => format!("máx {value}"),
            Language::En => format!("max {value}"),
        }
    }
    pub fn fresh_nodata(&self) -> &'static str {
        self.pick("SIN DATOS", "NO DATA")
    }
    /// `42% of 4` (1-min load over the number of cores)
    pub fn load_of_cores(&self, pct: u32, cores: usize) -> String {
        match self.lang {
            Language::Es => format!("{pct}% de {cores}"),
            Language::En => format!("{pct}% of {cores}"),
        }
    }

    pub fn theme_missing(&self, name: &str) -> String {
        match self.lang {
            Language::Es => format!("tema «{name}» no existe; se usa sec9"),
            Language::En => format!("theme \"{name}\" does not exist; using sec9"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_seen_ago_formats_each_unit() {
        let es = I18n::new("es");
        assert_eq!(es.last_seen_ago(-5), "visto hace 0 s");
        assert_eq!(es.last_seen_ago(59), "visto hace 59 s");
        assert_eq!(es.last_seen_ago(125), "visto hace 2 min");
        assert_eq!(es.last_seen_ago(7_200), "visto hace 2 h");
        assert_eq!(es.last_seen_ago(200_000), "visto hace 2 d");
        let en = I18n::new("en");
        assert_eq!(en.last_seen_ago(90), "seen 1 min ago");
        assert_eq!(en.generated_ago(30), "generated 30 s ago");
    }

    #[test]
    fn in_duration_formats_countdown() {
        let es = I18n::new("es");
        assert_eq!(es.in_duration(4_800), "en 1 h 20 min");
        assert_eq!(es.in_duration(300), "en 5 min");
        assert_eq!(es.in_duration(7_200), "en 2 h");
        assert_eq!(es.in_duration(10), "ahora");
        assert_eq!(I18n::new("en").in_duration(4_800), "in 1 h 20 min");
    }

    #[test]
    fn help_key_labels_follow_the_language() {
        let keys = |lang| -> Vec<&'static str> {
            I18n::new(lang)
                .help_rows()
                .into_iter()
                .map(|(k, _)| k)
                .collect()
        };
        assert!(keys("en").contains(&"n + initial"));
        assert!(keys("en").contains(&"s / Space"));
        assert!(keys("es").contains(&"n + inicial"));
        assert!(keys("es").contains(&"s / Espacio"));
    }
}
