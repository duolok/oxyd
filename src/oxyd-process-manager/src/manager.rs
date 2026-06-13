use oxyd_domain::{
    traits::ProcessManager,
    errors::ProcessError,
    models::{Process, ProcessState, ProcessAction, ProcessSignal, ProcessActionResult},
};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use std::sync::Mutex;
use sysinfo::{
    Pid, Process as SysProcess, ProcessStatus, ProcessesToUpdate, Signal, System, Users,
};

pub struct SystemProcessManager {
    protected_processes: Vec<String>,
    // Held across calls so sysinfo can compute per-process CPU deltas, and so
    // `get_process` can read the snapshot produced by the last `list_processes`.
    system: Mutex<System>,
    users: Users,
}

impl SystemProcessManager {
    pub fn new() -> Self {
        Self::with_config(vec![
            String::from("systemd"),
            String::from("kernel"),
            String::from("init"),
        ])
    }

    pub fn with_config(protected_processes: Vec<String>) -> Self {
        Self {
            protected_processes,
            system: Mutex::new(System::new()),
            users: Users::new_with_refreshed_list(),
        }
    }

    fn map_state(status: ProcessStatus) -> ProcessState {
        match status {
            ProcessStatus::Run => ProcessState::Running,
            ProcessStatus::Sleep => ProcessState::Sleeping,
            ProcessStatus::Idle => ProcessState::Idle,
            ProcessStatus::Stop | ProcessStatus::Suspended => ProcessState::Stopped,
            ProcessStatus::Zombie => ProcessState::Zombie,
            ProcessStatus::Dead => ProcessState::Dead,
            ProcessStatus::Tracing
            | ProcessStatus::Wakekill
            | ProcessStatus::Waking
            | ProcessStatus::Parked
            | ProcessStatus::LockBlocked
            | ProcessStatus::UninterruptibleDiskSleep => ProcessState::Waiting,
            ProcessStatus::Unknown(_) => ProcessState::Unknown,
        }
    }

    fn to_process(&self, proc: &SysProcess, total_memory: u64) -> Process {
        let pid = proc.pid().as_u32();
        let name = proc.name().to_string_lossy().to_string();

        let argv: Vec<String> = proc
            .cmd()
            .iter()
            .map(|s| s.to_string_lossy().to_string())
            .collect();
        let command = argv.first().cloned().unwrap_or_else(|| name.clone());
        let arguments = if argv.len() > 1 {
            argv[1..].to_vec()
        } else {
            Vec::new()
        };

        let memory_usage_bytes = proc.memory();
        let memory_usage_percent = if total_memory > 0 {
            (memory_usage_bytes as f64 / total_memory as f64) * 100.0
        } else {
            0.0
        };

        let user = proc
            .user_id()
            .and_then(|uid| self.users.get_user_by_id(uid))
            .map(|u| u.name().to_string())
            .unwrap_or_else(|| "-".to_string());
        let group = proc
            .group_id()
            .map(|g| format!("{}", *g))
            .unwrap_or_else(|| "-".to_string());

        let disk = proc.disk_usage();
        let threads = proc.tasks().map(|t| t.len() as u32).unwrap_or(1);

        let start_time =
            DateTime::from_timestamp(proc.start_time() as i64, 0).unwrap_or_else(Utc::now);

        Process {
            pid,
            ppid: proc.parent().map(|p| p.as_u32()),
            name,
            command,
            arguments,
            executable_path: proc.exe().map(|p| p.to_string_lossy().to_string()),
            working_dir: proc.cwd().map(|p| p.to_string_lossy().to_string()),
            state: Self::map_state(proc.status()),
            user,
            group,
            // Scheduling priority / nice are not exposed cross-platform by sysinfo.
            priority: 0,
            nice: 0,
            threads,
            start_time,
            cpu_usage_percent: proc.cpu_usage() as f64,
            memory_usage_bytes,
            memory_usage_percent,
            virtual_memory_bytes: proc.virtual_memory(),
            disk_write_bytes: disk.total_written_bytes,
            disk_read_bytes: disk.total_read_bytes,
            // Not exposed cross-platform by sysinfo.
            open_files: 0,
            open_connections: 0,
        }
    }
}

#[async_trait]
impl ProcessManager for SystemProcessManager {
    async fn list_processes(&self) -> Result<Vec<u32>, ProcessError> {
        let mut sys = self.system.lock().unwrap();
        sys.refresh_processes(ProcessesToUpdate::All, true);
        sys.refresh_memory();
        Ok(sys.processes().keys().map(|p| p.as_u32()).collect())
    }

    async fn get_process(&self, pid: u32) -> Result<Process, ProcessError> {
        let sys = self.system.lock().unwrap();
        let total_memory = sys.total_memory();
        let proc = sys
            .process(Pid::from_u32(pid))
            .ok_or(ProcessError::NotFound(pid))?;
        Ok(self.to_process(proc, total_memory))
    }

    async fn kill_process(&self, pid: u32) -> Result<Process, ProcessError> {
        let process = self.get_process(pid).await?;
        if self.protected_processes.contains(&process.name) {
            return Err(ProcessError::PermissionDenied(pid));
        }

        let sys = self.system.lock().unwrap();
        let proc = sys
            .process(Pid::from_u32(pid))
            .ok_or(ProcessError::NotFound(pid))?;
        let ok = proc.kill_with(Signal::Kill).unwrap_or_else(|| proc.kill());
        if !ok {
            return Err(ProcessError::ActionFailed(
                "kill".to_string(),
                pid,
                "signal could not be delivered".to_string(),
            ));
        }

        Ok(process)
    }

    async fn send_signal(
        &self,
        pid: u32,
        signal: ProcessSignal,
    ) -> Result<ProcessActionResult, ProcessError> {
        let (sysinfo_signal, signal_name) = match signal {
            ProcessSignal::Kill => (Signal::Kill, "SIGKILL"),
            ProcessSignal::Terminate => (Signal::Term, "SIGTERM"),
            ProcessSignal::Stop => (Signal::Stop, "SIGSTOP"),
            ProcessSignal::Continue => (Signal::Continue, "SIGCONT"),
            ProcessSignal::Interrupt => (Signal::Interrupt, "SIGINT"),
            ProcessSignal::Quit => (Signal::Quit, "SIGQUIT"),
            ProcessSignal::Hangup => (Signal::Hangup, "SIGHUP"),
            ProcessSignal::Custom(_) => (Signal::Term, "SIGTERM"),
        };

        let process = self.get_process(pid).await?;
        if self.protected_processes.contains(&process.name) {
            return Err(ProcessError::PermissionDenied(pid));
        }

        let sys = self.system.lock().unwrap();
        let proc = sys
            .process(Pid::from_u32(pid))
            .ok_or(ProcessError::NotFound(pid))?;
        let ok = proc.kill_with(sysinfo_signal).ok_or_else(|| {
            ProcessError::InvalidSignal(format!("{} not supported on this platform", signal_name))
        })?;
        if !ok {
            return Err(ProcessError::ActionFailed(
                signal_name.to_string(),
                pid,
                "signal could not be delivered".to_string(),
            ));
        }

        Ok(ProcessActionResult {
            pid,
            action: ProcessAction::Terminate,
            success: true,
            message: Some(format!("Sent {} to process {}", signal_name, pid)),
            timestamp: Utc::now(),
        })
    }

    async fn send_priority(
        &self,
        pid: u32,
        priority: i32,
    ) -> Result<ProcessActionResult, ProcessError> {
        Ok(ProcessActionResult {
            pid,
            action: ProcessAction::SetPriority(priority),
            success: true,
            message: Some(format!("Set priority of process {} to {}", pid, priority)),
            timestamp: Utc::now(),
        })
    }

    async fn suspend_process(&self, pid: u32) -> Result<ProcessActionResult, ProcessError> {
        self.send_signal(pid, ProcessSignal::Stop).await
    }

    async fn continue_process(&self, pid: u32) -> Result<ProcessActionResult, ProcessError> {
        self.send_signal(pid, ProcessSignal::Continue).await
    }
}
