use std::sync::Mutex;
use std::time::Duration;

use super::lock;
use crate::ports::{UsageReader, UsageReading, UsageUnreadable};

pub struct FakeUsage {
    reading: Mutex<Result<UsageReading, UsageUnreadable>>,
    reads: Mutex<usize>,
}

impl Default for FakeUsage {
    fn default() -> Self {
        Self {
            reading: Mutex::new(Ok(UsageReading {
                cpu_time: Duration::ZERO,
                memory_bytes: 0,
            })),
            reads: Mutex::default(),
        }
    }
}

impl FakeUsage {
    pub fn work_millis(&self, millis: u64) {
        if let Ok(reading) = lock(&self.reading).as_mut() {
            reading.cpu_time += Duration::from_millis(millis);
        }
    }

    pub fn hold_bytes(&self, bytes: u64) {
        if let Ok(reading) = lock(&self.reading).as_mut() {
            reading.memory_bytes = bytes;
        }
    }

    pub fn stop_telling(&self) {
        *lock(&self.reading) = Err(UsageUnreadable);
    }

    pub fn reads(&self) -> usize {
        *lock(&self.reads)
    }
}

impl UsageReader for FakeUsage {
    fn read(&self) -> Result<UsageReading, UsageUnreadable> {
        *lock(&self.reads) += 1;
        *lock(&self.reading)
    }
}
