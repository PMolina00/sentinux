use std::collections::VecDeque;

#[derive(Debug, Clone)]
pub struct InterfaceMetrics {
    pub name: String,
    pub rx_bytes_total: u64,
    pub tx_bytes_total: u64,
    pub rx_rate_bytes_sec: u64,
    pub tx_rate_bytes_sec: u64,
    pub ip_v4: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct NetworkMetrics {
    pub default_interface: String,
    pub interfaces: Vec<InterfaceMetrics>,
    pub ping_target: String,
    pub ping_latency_ms: Option<f32>,
    pub is_connected: bool,

    // Historial para sparklines (últimos 30-60 segundos)
    pub rx_history: VecDeque<u64>,
    pub tx_history: VecDeque<u64>,
}

/// 15 minutos a una muestra por segundo (para la tarjeta de tendencias)
pub const NET_HISTORY_LEN: usize = 900;

impl NetworkMetrics {
    pub fn new() -> Self {
        Self {
            default_interface: String::new(),
            interfaces: Vec::new(),
            ping_target: "1.1.1.1".to_string(),
            ping_latency_ms: None,
            is_connected: true,
            rx_history: VecDeque::with_capacity(NET_HISTORY_LEN),
            tx_history: VecDeque::with_capacity(NET_HISTORY_LEN),
        }
    }

    pub fn push_rates(&mut self, rx_rate: u64, tx_rate: u64) {
        if self.rx_history.len() >= NET_HISTORY_LEN {
            self.rx_history.pop_front();
        }
        self.rx_history.push_back(rx_rate);

        if self.tx_history.len() >= NET_HISTORY_LEN {
            self.tx_history.pop_front();
        }
        self.tx_history.push_back(tx_rate);
    }

    pub fn format_rate(rate_bytes_sec: u64) -> String {
        const MB: f64 = 1024.0 * 1024.0;
        const KB: f64 = 1024.0;
        let val = rate_bytes_sec as f64;
        if val >= MB {
            format!("{:.2} MB/s", val / MB)
        } else if val >= KB {
            format!("{:.1} KB/s", val / KB)
        } else {
            format!("{:.0} B/s", val)
        }
    }
}
