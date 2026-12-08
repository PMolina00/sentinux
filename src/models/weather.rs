use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DailyForecast {
    pub day_name: String,
    pub date_str: String,
    pub temp_min: f32,
    pub temp_max: f32,
    pub weather_code: i32,
    pub condition_text: String,
    pub icon: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct WeatherData {
    pub city_name: String,
    pub current_temp: f32,
    pub apparent_temp: f32,
    pub humidity_percent: u8,
    pub wind_speed_kmh: f32,
    pub precipitation_probability: u8,
    pub weather_code: i32,
    pub condition_text: String,
    pub icon: String,
    pub daily_forecast: Vec<DailyForecast>,
    pub last_updated_str: String,
    pub is_stale: bool,
}

impl WeatherData {
    pub fn weather_code_to_info(code: i32, nerd_fonts: bool) -> (&'static str, &'static str) {
        // Devuelve (Icono, Texto descriptivo)
        match code {
            0 => {
                if nerd_fonts {
                    ("☀️", "Despejado")
                } else {
                    ("[Soleado]", "Despejado")
                }
            }
            1..=2 => {
                if nerd_fonts {
                    ("🌤️", "Parcialmente nublado")
                } else {
                    ("[Parc. Nublado]", "Parcialmente nublado")
                }
            }
            3 => {
                if nerd_fonts {
                    ("☁️", "Nublado")
                } else {
                    ("[Nublado]", "Nublado")
                }
            }
            45 | 48 => {
                if nerd_fonts {
                    ("🌫️", "Niebla")
                } else {
                    ("[Niebla]", "Niebla")
                }
            }
            51..=55 => {
                if nerd_fonts {
                    ("🌦️", "Llovizna")
                } else {
                    ("[Llovizna]", "Llovizna")
                }
            }
            61..=65 => {
                if nerd_fonts {
                    ("🌧️", "Lluvia")
                } else {
                    ("[Lluvia]", "Lluvia")
                }
            }
            71..=77 => {
                if nerd_fonts {
                    ("❄️", "Nieve")
                } else {
                    ("[Nieve]", "Nieve")
                }
            }
            80..=82 => {
                if nerd_fonts {
                    ("🌧️", "Chubascos")
                } else {
                    ("[Chubascos]", "Chubascos")
                }
            }
            95..=99 => {
                if nerd_fonts {
                    ("⛈️", "Tormenta eléctrica")
                } else {
                    ("[Tormenta]", "Tormenta eléctrica")
                }
            }
            _ => {
                if nerd_fonts {
                    ("⛅", "Variable")
                } else {
                    ("[Variable]", "Variable")
                }
            }
        }
    }
}
