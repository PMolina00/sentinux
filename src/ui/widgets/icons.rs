#[derive(Debug, Clone, Copy)]
pub struct Icons {
    pub clock: &'static str,
    pub sun: &'static str,
    pub cloud: &'static str,
    pub rain: &'static str,
    pub snow: &'static str,
    pub storm: &'static str,
    pub fog: &'static str,
    pub temp: &'static str,
    pub humidity: &'static str,
    pub wind: &'static str,
    pub calendar: &'static str,
    pub server: &'static str,
    pub cpu: &'static str,
    pub ram: &'static str,
    pub disk: &'static str,
    pub net: &'static str,
    pub net_up: &'static str,
    pub net_down: &'static str,
    pub docker: &'static str,
    pub brightness: &'static str,
    pub alert_crit: &'static str,
    pub alert_warn: &'static str,
    pub key: &'static str,
    pub bullet: &'static str,
    pub online: &'static str,
    pub offline: &'static str,
}

impl Icons {
    pub fn from_style(style_str: &str) -> Self {
        match style_str.to_lowercase().as_str() {
            "nerd_fonts" | "nerd" => Self {
                clock: "\u{f017} ",      // 
                sun: "\u{e30d} ",        // 󰖙
                cloud: "\u{e302} ",      // 󰖐
                rain: "\u{e318} ",       // 󰖖
                snow: "\u{e31a} ",       // 󰖘
                storm: "\u{e31d} ",      // 󰖓
                fog: "\u{e313} ",        // 󰖑
                temp: "\u{f2c9} ",       // 
                humidity: "\u{f043} ",   // 
                wind: "\u{f72e} ",       // 
                calendar: "\u{f073} ",   // 
                server: "\u{f233} ",     // 
                cpu: "\u{f4bc} ",        // 󰍛
                ram: "\u{e266} ",        // 󰘚
                disk: "\u{f0a0} ",       // 
                net: "\u{f0ec} ",        // 
                net_up: "\u{f062} ",     // 
                net_down: "\u{f063} ",   // 
                docker: "\u{f308} ",     // 
                brightness: "\u{f185} ", // 
                alert_crit: "\u{f06d} ", // 
                alert_warn: "\u{f071} ", // 
                online: "\u{f111} ",     // círculo lleno
                offline: "\u{f10c} ",    // círculo vacío
                key: "\u{f11c} ",        // 
                bullet: "\u{f111} ",     // 
            },
            "unicode" => Self {
                clock: "🕒 ",
                sun: "☀ ",
                cloud: "☁ ",
                rain: "☂ ",
                snow: "❄ ",
                storm: "⚡ ",
                fog: "≡ ",
                temp: "T: ",
                humidity: "Hum: ",
                wind: "Viento: ",
                calendar: "📅 ",
                server: "🖥 ",
                cpu: "⚡ ",
                ram: "RAM: ",
                disk: "💾 ",
                net: "🌐 ",
                net_up: "↑ ",
                net_down: "↓ ",
                docker: "🐳 ",
                brightness: "☼ ",
                alert_crit: "[!] ",
                alert_warn: "[?] ",
                key: ">> ",
                bullet: "• ",
                online: "● ",
                offline: "○ ",
            },
            _ => Self {
                // ascii puro
                clock: "",
                sun: "[Sol] ",
                cloud: "[Nub] ",
                rain: "[Lluvia] ",
                snow: "[Nieve] ",
                storm: "[Rayo] ",
                fog: "[Niebla] ",
                temp: "Temp: ",
                humidity: "Hum: ",
                wind: "Viento: ",
                calendar: "[Agenda] ",
                server: "[HOST] ",
                cpu: "CPU: ",
                ram: "RAM: ",
                disk: "DISCO: ",
                net: "RED: ",
                net_up: "TX: ",
                net_down: "RX: ",
                docker: "Docker: ",
                brightness: "Brillo: ",
                alert_crit: "[CRITICO] ",
                alert_warn: "[AVISO] ",
                key: ">> ",
                bullet: "- ",
                online: "[ON] ",
                offline: "[OFF] ",
            },
        }
    }

    pub fn weather_icon(&self, code: i32) -> &'static str {
        match code {
            0 => self.sun,
            1..=3 => self.cloud,
            45 | 48 => self.fog,
            51..=67 | 80..=82 => self.rain,
            71..=77 | 85..=86 => self.snow,
            95..=99 => self.storm,
            _ => self.cloud,
        }
    }
}
