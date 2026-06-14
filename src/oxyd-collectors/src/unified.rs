use async_trait::async_trait;
use oxyd_domain::{
    traits::{Collector, ProcessManager},
    models::SystemMetrics,
    errors::CollectorError,
};
use std::sync::Arc;
use chrono::{DateTime, Utc};
use sysinfo::System;

use crate::{CpuCollector, MemoryCollector, ProcessCollector, NetworkCollector, DiskCollector};

pub struct UnifiedCollector {
    cpu_collector: CpuCollector,
    memory_collector: MemoryCollector,
    process_collector: ProcessCollector,
    network_collector: NetworkCollector,
    disk_collector: DiskCollector,
}

impl UnifiedCollector {
    pub fn new(process_manager: Arc<dyn ProcessManager>, per_core_cpu: bool) -> Self {
        Self {
            cpu_collector: CpuCollector::new(per_core_cpu),
            memory_collector: MemoryCollector::new(),
            process_collector: ProcessCollector::new(process_manager),
            network_collector: NetworkCollector::new(),
            disk_collector: DiskCollector::new(),
        }
    }

    fn get_system_info(&self) -> oxyd_domain::models::SystemInfo {
        let boot_time = DateTime::from_timestamp(System::boot_time() as i64, 0)
            .unwrap_or_else(Utc::now);

        oxyd_domain::models::SystemInfo {
            hostname: System::host_name().unwrap_or_else(|| "unknown".to_string()),
            kernel_version: System::kernel_version().unwrap_or_else(|| "unknown".to_string()),
            os_version: System::long_os_version()
                .or_else(System::os_version)
                .unwrap_or_else(|| "unknown".to_string()),
            architecture: System::cpu_arch(),
            boot_time,
            uptime_seconds: System::uptime(),
        }
    }
}

#[async_trait]
impl Collector for UnifiedCollector {
    fn id(&self) -> &str {
        "unified_system"
    }

    async fn collect(&self) -> Result<SystemMetrics, CollectorError> {
        let (cpu_result, memory_result, process_result, network_result, disk_result) = tokio::join!(
            self.cpu_collector.collect(),
            self.memory_collector.collect(),
            self.process_collector.collect(),
            self.network_collector.collect(),
            self.disk_collector.collect()
        );

        let system_info = self.get_system_info();

        let cpu_metrics = cpu_result?.cpu;
        let memory_metrics = memory_result?.memory;
        let process_metrics = process_result?.processes;
        let network_metrics = network_result?.network;
        let disk_metrics = disk_result?.disks;

        Ok(SystemMetrics {
            timestamp: Utc::now(),
            system_info,
            cpu: cpu_metrics,
            memory: memory_metrics,
            disks: disk_metrics,
            network: network_metrics,
            processes: process_metrics,
        })
    }

    fn is_available(&self) -> bool {
        true
    }

    fn interval_ms(&self) -> u64 {
        1000
    }
}
