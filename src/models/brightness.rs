use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrightnessMetrics {
    pub current_percent: u8,
    pub max_raw: u32,
    pub current_raw: u32,
    pub device_name: String,
    pub is_available: bool,
    pub is_dimmed: bool,
}

impl Default for BrightnessMetrics {
    fn default() -> Self {
        Self {
            current_percent: 100,
            max_raw: 100,
            current_raw: 100,
            device_name: "N/A".to_string(),
            is_available: false,
            is_dimmed: false,
        }
    }
}
