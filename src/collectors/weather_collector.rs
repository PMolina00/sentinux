use crate::config::WeatherConfig;
use crate::models::{DailyForecast, WeatherData};
use chrono::Local;
use serde::Deserialize;
use std::fs;

#[derive(Debug, Deserialize)]
struct OpenMeteoCurrent {
    temperature_2m: Option<f32>,
    apparent_temperature: Option<f32>,
    relative_humidity_2m: Option<u8>,

    weather_code: Option<i32>,
    wind_speed_10m: Option<f32>,
}

#[derive(Debug, Deserialize)]
struct OpenMeteoDaily {
    time: Vec<String>,
    weather_code: Vec<i32>,
    #[serde(default)]
    precipitation_probability_max: Vec<Option<f32>>,
    temperature_2m_max: Vec<f32>,
    temperature_2m_min: Vec<f32>,
}

#[derive(Debug, Deserialize)]
struct OpenMeteoResponse {
    current: Option<OpenMeteoCurrent>,
    daily: Option<OpenMeteoDaily>,
}

pub struct WeatherCollector {
    config: WeatherConfig,
    client: reqwest::Client,
    cache_path: String,
    nerd_fonts: bool,
}

/// Probabilidad de lluvia 0-100 desde `precipitation_probability_max` (None -> 0).
fn rain_percent(v: Option<f32>) -> u8 {
    v.filter(|p| p.is_finite())
        .map_or(0, |p| p.clamp(0.0, 100.0).round() as u8)
}

impl WeatherCollector {
    pub fn new(config: WeatherConfig, nerd_fonts: bool) -> Self {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(8))
            .build()
            .unwrap_or_default();

        Self {
            config,
            client,
            cache_path: "weather_cache.json".to_string(),
            nerd_fonts,
        }
    }

    pub async fn fetch(&self) -> WeatherData {
        self.fetch_with_notice().await.0
    }

    /// Como [`WeatherCollector::fetch`], y además devuelve un aviso si no se pudo
    /// actualizar (para el registro de avisos del kiosk). Nunca escribe en
    /// stderr: eso se dibujaría encima de la pantalla alternativa.
    pub async fn fetch_with_notice(&self) -> (WeatherData, Option<String>) {
        if !self.config.enabled {
            return (WeatherData::default(), None);
        }

        let url = format!(
            "https://api.open-meteo.com/v1/forecast?latitude={}&longitude={}&current=temperature_2m,relative_humidity_2m,apparent_temperature,weather_code,wind_speed_10m&daily=weather_code,precipitation_probability_max,temperature_2m_max,temperature_2m_min&timezone=auto",
            self.config.latitude, self.config.longitude
        );

        let notice = match self.client.get(&url).send().await {
            Ok(response) => match response.text().await {
                Ok(json_text) => match serde_json::from_str::<OpenMeteoResponse>(&json_text) {
                    Ok(parsed) => {
                        let weather_data = self.convert_response(parsed);
                        // Guardar en caché
                        let _ = fs::write(&self.cache_path, &json_text);
                        return (weather_data, None);
                    }
                    Err(e) => format!("clima: respuesta inválida de Open-Meteo ({e})"),
                },
                Err(e) => format!("clima: error leyendo la respuesta ({e})"),
            },
            Err(e) => format!("clima: sin conexión con Open-Meteo ({e}); se usa la caché"),
        };

        // Si falló la red, intentar leer la caché guardada
        if let Ok(cached_text) = fs::read_to_string(&self.cache_path) {
            if let Ok(parsed) = serde_json::from_str::<OpenMeteoResponse>(&cached_text) {
                let mut data = self.convert_response(parsed);
                data.is_stale = true;
                return (data, Some(notice));
            }
        }

        let offline = WeatherData {
            city_name: self.config.city_name.clone(),
            condition_text: "Sin conexión".to_string(),
            icon: if self.nerd_fonts {
                "📡".to_string()
            } else {
                "[Offline]".to_string()
            },
            is_stale: true,
            ..Default::default()
        };
        (offline, Some(notice))
    }

    fn convert_response(&self, res: OpenMeteoResponse) -> WeatherData {
        let current = res.current.unwrap_or(OpenMeteoCurrent {
            temperature_2m: Some(0.0),
            apparent_temperature: Some(0.0),
            relative_humidity_2m: Some(0),
            weather_code: Some(0),
            wind_speed_10m: Some(0.0),
        });

        let weather_code = current.weather_code.unwrap_or(0);
        let (icon, cond_text) = WeatherData::weather_code_to_info(weather_code, self.nerd_fonts);

        let mut daily_list = Vec::new();
        let mut rain_today = 0;
        if let Some(daily) = res.daily {
            rain_today = rain_percent(
                daily
                    .precipitation_probability_max
                    .first()
                    .copied()
                    .flatten(),
            );
            let count = daily.time.len().min(7);
            for i in 0..count {
                let code = daily.weather_code.get(i).copied().unwrap_or(0);
                let (d_icon, d_text) = WeatherData::weather_code_to_info(code, self.nerd_fonts);
                let date_raw = daily.time.get(i).cloned().unwrap_or_default();

                // Formatear nombre del día si es posible
                let day_name = if let Ok(parsed_date) =
                    chrono::NaiveDate::parse_from_str(&date_raw, "%Y-%m-%d")
                {
                    match parsed_date.format("%a").to_string().to_lowercase().as_str() {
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
                    date_raw.clone()
                };

                daily_list.push(DailyForecast {
                    day_name,
                    date_str: date_raw,
                    temp_min: daily.temperature_2m_min.get(i).copied().unwrap_or(0.0),
                    temp_max: daily.temperature_2m_max.get(i).copied().unwrap_or(0.0),
                    weather_code: code,
                    condition_text: d_text.to_string(),
                    icon: d_icon.to_string(),
                });
            }
        }

        let now = Local::now();
        WeatherData {
            city_name: self.config.city_name.clone(),
            current_temp: current.temperature_2m.unwrap_or(0.0),
            apparent_temp: current.apparent_temperature.unwrap_or(0.0),
            humidity_percent: current.relative_humidity_2m.unwrap_or(0),
            wind_speed_kmh: current.wind_speed_10m.unwrap_or(0.0),
            precipitation_probability: rain_today,
            weather_code,
            condition_text: cond_text.to_string(),
            icon: icon.to_string(),
            daily_forecast: daily_list,
            last_updated_str: now.format("%H:%M").to_string(),
            is_stale: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rain_percent_clamps_and_defaults() {
        assert_eq!(rain_percent(None), 0);
        assert_eq!(rain_percent(Some(35.0)), 35);
        assert_eq!(rain_percent(Some(250.0)), 100);
        assert_eq!(rain_percent(Some(-3.0)), 0);
    }

    #[test]
    fn old_cache_without_probability_still_parses() {
        let old = r#"{"current":{"temperature_2m":20.0},"daily":{"time":["2026-11-10"],"weather_code":[1],"temperature_2m_max":[25.0],"temperature_2m_min":[15.0]}}"#;
        let r: OpenMeteoResponse = serde_json::from_str(old).unwrap();
        assert!(r.daily.unwrap().precipitation_probability_max.is_empty());
        let new = r#"{"daily":{"time":["2026-11-10"],"weather_code":[1],"precipitation_probability_max":[40],"temperature_2m_max":[25.0],"temperature_2m_min":[15.0]}}"#;
        let r: OpenMeteoResponse = serde_json::from_str(new).unwrap();
        assert_eq!(
            r.daily.unwrap().precipitation_probability_max,
            vec![Some(40.0)]
        );
    }
}
