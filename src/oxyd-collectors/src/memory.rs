use oxyd_domain::{CollectorError, SystemMetrics};
use oxyd_domain::Collector;
use async_trait::async_trait;
use chrono::Utc;
use std::sync::Mutex;
use sysinfo::System;

pub struct MemoryCollector {
    system: Mutex<System>,
}

impl MemoryCollector {
    pub fn new() -> Self {
        Self {
            system: Mutex::new(System::new()),
        }
    }
}

#[async_trait]
impl Collector for MemoryCollector {
    fn id(&self) -> &str {
        "memory"
    }

    async fn collect(&self) -> Result<SystemMetrics, CollectorError> {
        let memory = {
            let mut sys = self.system.lock().unwrap();
            sys.refresh_memory();

            // sysinfo reports memory in bytes.
            let total = sys.total_memory();
            let free = sys.free_memory();
            let available = sys.available_memory();
            let used = sys.used_memory();
            let swap_total = sys.total_swap();
            let swap_free = sys.free_swap();
            let swap_used = sys.used_swap();

            let usage_percent = if total > 0 {
                (used as f32 / total as f32) * 100.0
            } else {
                0.0
            };
            let swap_usage_percent = if swap_total > 0 {
                (swap_used as f32 / swap_total as f32) * 100.0
            } else {
                0.0
            };

            oxyd_domain::models::MemoryInfo {
                total_bytes: total,
                used_bytes: used,
                free_bytes: free,
                available_bytes: available,
                // Not exposed cross-platform (Linux page-cache / buffers concepts).
                cached_bytes: 0,
                buffers_bytes: 0,
                swap_total_bytes: swap_total,
                swap_used_bytes: swap_used,
                swap_free_bytes: swap_free,
                usage_percent,
                swap_usage_percent,
            }
        };

        Ok(SystemMetrics {
            timestamp: Utc::now(),
            memory,
            ..Default::default()
        })
    }

    fn is_available(&self) -> bool {
        true
    }
}
