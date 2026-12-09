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
        // Returns (icon, description).
        match code {
            0 => {
                if nerd_fonts {
                    ("☀️", "Clear")
                } else {
                    ("[Sunny]", "Clear")
                }
            }
            1..=2 => {
                if nerd_fonts {
                    ("🌤️", "Partly cloudy")
                } else {
                    ("[Partly Cloudy]", "Partly cloudy")
                }
            }
            3 => {
                if nerd_fonts {
                    ("☁️", "Cloudy")
                } else {
                    ("[Cloudy]", "Cloudy")
                }
            }
            45 | 48 => {
                if nerd_fonts {
                    ("🌫️", "Fog")
                } else {
                    ("[Fog]", "Fog")
                }
            }
            51..=55 => {
                if nerd_fonts {
                    ("🌦️", "Drizzle")
                } else {
                    ("[Drizzle]", "Drizzle")
                }
            }
            61..=65 => {
                if nerd_fonts {
                    ("🌧️", "Rain")
                } else {
                    ("[Rain]", "Rain")
                }
            }
            71..=77 => {
                if nerd_fonts {
                    ("❄️", "Snow")
                } else {
                    ("[Snow]", "Snow")
                }
            }
            80..=82 => {
                if nerd_fonts {
                    ("🌧️", "Showers")
                } else {
                    ("[Showers]", "Showers")
                }
            }
            95..=99 => {
                if nerd_fonts {
                    ("⛈️", "Thunderstorm")
                } else {
                    ("[Storm]", "Thunderstorm")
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
