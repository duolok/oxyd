use async_trait::async_trait;
use oxyd_domain::{
    traits::Collector,
    models::{SystemMetrics, DiskMetrics, DiskInfo, DiskIoStats},
    errors::CollectorError,
};
use chrono::Utc;
use std::sync::Mutex;
use sysinfo::Disks;

pub struct DiskCollector {
    disks: Mutex<Disks>,
}

impl DiskCollector {
    pub fn new() -> Self {
        Self {
            disks: Mutex::new(Disks::new_with_refreshed_list()),
        }
    }
}

#[async_trait]
impl Collector for DiskCollector {
    fn id(&self) -> &str {
        "disk"
    }

    async fn collect(&self) -> Result<SystemMetrics, CollectorError> {
        let disks = {
            let mut disks = self.disks.lock().unwrap();
            disks.refresh(true);

            disks
                .iter()
                .map(|disk| {
                    let device = disk.name().to_string_lossy().to_string();
                    let total_bytes = disk.total_space();
                    let free_bytes = disk.available_space();
                    let used_bytes = total_bytes.saturating_sub(free_bytes);
                    let usage_percent = if total_bytes > 0 {
                        (used_bytes as f32 / total_bytes as f32) * 100.0
                    } else {
                        0.0
                    };

                    DiskMetrics {
                        info: DiskInfo {
                            device: device.clone(),
                            mount_point: disk.mount_point().to_string_lossy().to_string(),
                            filesystem: disk.file_system().to_string_lossy().to_string(),
                            total_bytes,
                            used_bytes,
                            free_bytes,
                            usage_percent,
                        },
                        // Per-disk I/O counters are not exposed by sysinfo.
                        io_stats: DiskIoStats {
                            device,
                            read_bytes: 0,
                            write_bytes: 0,
                            read_count: 0,
                            write_count: 0,
                            read_time_ms: 0,
                            write_time_ms: 0,
                            busy_time_ms: 0,
                            io_in_progress: 0,
                        },
                    }
                })
                .collect()
        };

        Ok(SystemMetrics {
            timestamp: Utc::now(),
            disks,
            ..Default::default()
        })
    }

    fn is_available(&self) -> bool {
        true
    }
}
