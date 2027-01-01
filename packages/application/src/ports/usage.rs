use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UsageReading {
    pub cpu_time: Duration,
    pub memory_bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("this system does not tell what the app uses")]
pub struct UsageUnreadable;

pub trait UsageReader: Send + Sync {
    fn read(&self) -> Result<UsageReading, UsageUnreadable>;
}
