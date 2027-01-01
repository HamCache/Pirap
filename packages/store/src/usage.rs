use std::sync::{Mutex, PoisonError};

use pirap_application::ports::{UsageReader, UsageReading, UsageUnreadable};
use rustix::time::{ClockId, clock_gettime};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

#[derive(Default)]
pub struct SystemUsage {
    system: Mutex<System>,
}

impl UsageReader for SystemUsage {
    fn read(&self) -> Result<UsageReading, UsageUnreadable> {
        let cpu_time = clock_gettime(ClockId::ProcessCPUTime)
            .try_into()
            .map_err(|_| UsageUnreadable)?;
        let this_process = sysinfo::get_current_pid().map_err(|_| UsageUnreadable)?;
        Ok(UsageReading {
            cpu_time,
            memory_bytes: self.resident_bytes(this_process)?,
        })
    }
}

impl SystemUsage {
    fn resident_bytes(&self, process: Pid) -> Result<u64, UsageUnreadable> {
        let mut system = self.system.lock().unwrap_or_else(PoisonError::into_inner);
        system.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[process]),
            ProcessRefreshKind::new().with_memory(),
        );
        system
            .process(process)
            .map(|found| found.memory())
            .filter(|&bytes| bytes > 0)
            .ok_or(UsageUnreadable)
    }
}
