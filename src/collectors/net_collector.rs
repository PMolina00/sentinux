use crate::config::NetworkConfig;
use crate::models::{InterfaceMetrics, NetworkMetrics};
use std::time::{Duration, Instant};
use sysinfo::Networks;
use tokio::net::TcpStream;
use tokio::time::timeout;

/// La latencia cambia poco: medirla en cada tick abre una conexión TCP por segundo.
const LATENCY_INTERVAL: Duration = Duration::from_secs(5);

pub struct NetCollector {
    config: NetworkConfig,
    networks: Networks,
    metrics: NetworkMetrics,
    last_latency_check: Option<Instant>,
}

impl NetCollector {
    pub fn new(config: NetworkConfig) -> Self {
        let mut metrics = NetworkMetrics::new();
        metrics.ping_target = config.ping_target.clone();

        Self {
            config,
            networks: Networks::new_with_refreshed_list(),
            metrics,
            last_latency_check: None,
        }
    }

    pub async fn collect(&mut self) -> NetworkMetrics {
        self.networks.refresh(true);

        let mut total_rx_rate: u64 = 0;
        let mut total_tx_rate: u64 = 0;
        let mut interface_list: Vec<InterfaceMetrics> = Vec::new();

        let mut primary_interface = self.config.preferred_interface.clone();
        let mut max_traffic: u64 = 0;

        for (interface_name, data) in &self.networks {
            // Ignorar interfaces virtuales comunes tipo loopback
            if interface_name == "lo" {
                continue;
            }

            let rx_rate = data.received();
            let tx_rate = data.transmitted();
            let total_traffic = rx_rate + tx_rate;

            total_rx_rate += rx_rate;
            total_tx_rate += tx_rate;

            // Auto-detectar interfaz preferida por mayor actividad si no está fijada
            if self.config.preferred_interface.is_empty() && total_traffic >= max_traffic {
                max_traffic = total_traffic;
                primary_interface = interface_name.clone();
            }

            interface_list.push(InterfaceMetrics {
                name: interface_name.clone(),
                rx_bytes_total: data.total_received(),
                tx_bytes_total: data.total_transmitted(),
                rx_rate_bytes_sec: rx_rate,
                tx_rate_bytes_sec: tx_rate,
                ip_v4: None,
            });
        }

        // Medir latencia hacia el ping_target de forma asíncrona (cada LATENCY_INTERVAL)
        if self
            .last_latency_check
            .is_none_or(|at| at.elapsed() >= LATENCY_INTERVAL)
        {
            let latency = self.measure_latency(&self.config.ping_target).await;
            self.last_latency_check = Some(Instant::now());
            self.metrics.ping_latency_ms = latency;
            self.metrics.is_connected = latency.is_some();
        }

        self.metrics.default_interface = primary_interface;
        self.metrics.interfaces = interface_list;
        self.metrics.push_rates(total_rx_rate, total_tx_rate);

        self.metrics.clone()
    }

    async fn measure_latency(&self, target: &str) -> Option<f32> {
        let address = if target.contains(':') {
            target.to_string()
        } else {
            format!("{}:53", target) // Por defecto DNS port 53 (rápido y común para 1.1.1.1 o 8.8.8.8)
        };

        let start = Instant::now();
        let connect_fut = TcpStream::connect(&address);

        match timeout(std::time::Duration::from_millis(600), connect_fut).await {
            Ok(Ok(_stream)) => {
                let elapsed = start.elapsed().as_secs_f32() * 1000.0;
                Some(elapsed)
            }
            _ => None,
        }
    }
}
