use async_trait::async_trait;
use chrono::Utc;
use oxyd_domain::{
    errors::CollectorError,
    models::{NetworkStats, SystemMetrics},
    traits::Collector,
};
use std::sync::Mutex;
use sysinfo::Networks;

pub struct NetworkCollector {
    // Held across calls so sysinfo can compute per-interface deltas.
    networks: Mutex<Networks>,
}

impl NetworkCollector {
    pub fn new() -> Self {
        Self {
            networks: Mutex::new(Networks::new_with_refreshed_list()),
        }
    }
}

#[async_trait]
impl Collector for NetworkCollector {
    fn id(&self) -> &str {
        "network"
    }

    async fn collect(&self) -> Result<SystemMetrics, CollectorError> {
        let stats: Vec<NetworkStats> = {
            let mut networks = self.networks.lock().unwrap();
            networks.refresh(false);

            networks
                .iter()
                .map(|(name, data)| NetworkStats {
                    interface: name.clone(),
                    bytes_received: data.total_received(),
                    packets_received: data.total_packets_received(),
                    errors_received: data.total_errors_on_received(),
                    // Dropped-packet counters are not exposed cross-platform.
                    drop_received: 0,
                    bytes_sent: data.total_transmitted(),
                    packets_sent: data.total_packets_transmitted(),
                    errors_sent: data.total_errors_on_transmitted(),
                    drop_sent: 0,
                })
                .collect()
        };

        let total_bytes_sent = stats.iter().map(|s| s.bytes_sent).sum();
        let total_bytes_received = stats.iter().map(|s| s.bytes_received).sum();

        Ok(SystemMetrics {
            timestamp: Utc::now(),
            network: oxyd_domain::models::NetworkMetrics {
                interfaces: vec![],
                stats,
                total_bytes_sent,
                total_bytes_received,
                active_connections: vec![],
            },
            ..Default::default()
        })
    }

    fn is_available(&self) -> bool {
        true
    }
}
