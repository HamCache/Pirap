use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use pirap_domain::Timestamp;

use crate::ports::{Clock, UsageReader, UsageUnreadable};

pub const MEASURE_EVERY: Duration = Duration::from_secs(1);
const KEPT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CpuPoint {
    pub age: Duration,
    pub percent_of_one_core: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UsageView {
    pub cpu_percent_of_one_core: Option<f64>,
    pub cpu_last_minute: Vec<CpuPoint>,
    pub memory_bytes: u64,
    pub highest_memory_bytes: u64,
    pub running_for: Duration,
}

pub struct AppUsage {
    clock: Arc<dyn Clock>,
    reader: Arc<dyn UsageReader>,
    started: Timestamp,
    before: Option<CpuSample>,
    points: VecDeque<(Timestamp, f64)>,
    highest_memory_bytes: u64,
}

#[derive(Clone, Copy)]
struct CpuSample {
    at: Timestamp,
    cpu_time: Duration,
}

impl CpuSample {
    fn percent_of_one_core_since(self, before: Self) -> Option<f64> {
        let elapsed = between(before.at, self.at).filter(|elapsed| !elapsed.is_zero())?;
        let worked = self.cpu_time.saturating_sub(before.cpu_time);
        Some((worked * 100).as_secs_f64() / elapsed.as_secs_f64())
    }
}

fn between(earlier: Timestamp, later: Timestamp) -> Option<Duration> {
    let millis = later.as_millis().saturating_sub(earlier.as_millis());
    u64::try_from(millis).ok().map(Duration::from_millis)
}

impl AppUsage {
    pub fn new(clock: Arc<dyn Clock>, reader: Arc<dyn UsageReader>) -> Self {
        let started = clock.now();
        Self {
            clock,
            reader,
            started,
            before: None,
            points: VecDeque::new(),
            highest_memory_bytes: 0,
        }
    }

    pub fn measure(&mut self) -> Result<UsageView, UsageUnreadable> {
        let reading = self.reader.read()?;
        let now = CpuSample {
            at: self.clock.now(),
            cpu_time: reading.cpu_time,
        };
        let percent = self
            .before
            .replace(now)
            .and_then(|before| now.percent_of_one_core_since(before));
        if let Some(percent) = percent {
            self.points.push_back((now.at, percent));
        }
        self.highest_memory_bytes = self.highest_memory_bytes.max(reading.memory_bytes);
        Ok(UsageView {
            cpu_percent_of_one_core: percent,
            cpu_last_minute: self.points_of_the_last_minute(now.at),
            memory_bytes: reading.memory_bytes,
            highest_memory_bytes: self.highest_memory_bytes,
            running_for: between(self.started, now.at).unwrap_or_default(),
        })
    }

    pub fn stop(&mut self) {
        self.before = None;
    }

    fn points_of_the_last_minute(&mut self, now: Timestamp) -> Vec<CpuPoint> {
        self.points
            .retain(|&(at, _)| between(at, now).is_some_and(|age| age <= KEPT));
        self.points
            .iter()
            .map(|&(at, percent_of_one_core)| CpuPoint {
                age: between(at, now).unwrap_or_default(),
                percent_of_one_core,
            })
            .collect()
    }
}
