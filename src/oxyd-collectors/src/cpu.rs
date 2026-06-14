use oxyd_domain::{CollectorError, CpuCore, CpuMetrics, CpuStates, metrics::LoadAverage, SystemMetrics};
use oxyd_domain::Collector;
use async_trait::async_trait;
use chrono::Utc;
use std::sync::Mutex;
use sysinfo::System;

pub struct CpuCollector {
    per_core: bool,
    // Held across calls so sysinfo can compute usage deltas between refreshes.
    system: Mutex<System>,
}

impl CpuCollector {
    pub fn new(per_core: bool) -> Self {
        Self {
            per_core,
            system: Mutex::new(System::new()),
        }
    }
}

#[async_trait]
impl Collector for CpuCollector {
    fn id(&self) -> &str {
        "cpu"
    }

    async fn collect(&self) -> Result<SystemMetrics, CollectorError> {
        let cpu = {
            let mut sys = self.system.lock().unwrap();
            sys.refresh_cpu_all();

            let overall_usage_percent = sys.global_cpu_usage();

            let cores = if self.per_core {
                sys.cpus()
                    .iter()
                    .enumerate()
                    .map(|(id, core)| CpuCore {
                        id,
                        usage_percent: core.cpu_usage(),
                        frequency_mhz: core.frequency() as f64,
                        temperature_celsius: None,
                        // Per-state jiffy breakdown is not exposed cross-platform.
                        states: CpuStates::default(),
                    })
                    .collect()
            } else {
                Vec::new()
            };

            let load = System::load_average();

            CpuMetrics {
                overall_usage_percent,
                cores,
                load_average: LoadAverage {
                    one_minute: load.one as f32,
                    five_minutes: load.five as f32,
                    fifteen_minutes: load.fifteen as f32,
                },
                context_switches: 0,
                interrupts: 0,
            }
        };

        Ok(SystemMetrics {
            timestamp: Utc::now(),
            cpu,
            ..Default::default()
        })
    }

    fn is_available(&self) -> bool {
        true
    }
}
