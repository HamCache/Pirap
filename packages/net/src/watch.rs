use std::future::Future;
use std::time::{Duration, Instant};

use pirap_application::ports::{Download, SendError, StopSwitch};

pub const LOOK_EVERY: Duration = Duration::from_millis(10);

#[derive(Debug, Clone)]
pub struct Watch {
    stop: StopSwitch,
    limit: Option<(Instant, Duration)>,
    download: Option<Download>,
}

impl Watch {
    pub fn new(stop: &StopSwitch, timeout: Option<Duration>) -> Self {
        let timeout = timeout.filter(|timeout| !timeout.is_zero());
        Self {
            stop: stop.clone(),
            limit: timeout.and_then(|timeout| {
                let deadline = Instant::now().checked_add(timeout)?;
                Some((deadline, timeout))
            }),
            download: None,
        }
    }

    pub fn of_a_download(self, download: &Download) -> Self {
        Self {
            download: Some(download.clone()),
            ..self
        }
    }

    pub fn show(&self, bytes: u64) -> Result<(), SendError> {
        self.check()?;
        match &self.download {
            Some(download) => download.add(bytes),
            None => Ok(()),
        }
    }

    pub fn check(&self) -> Result<(), SendError> {
        if self.stop.is_stopped() {
            return Err(SendError::Stopped);
        }
        match self.limit {
            Some((deadline, timeout)) if Instant::now() >= deadline => {
                Err(SendError::TimedOut(timeout))
            }
            Some(_) | None => Ok(()),
        }
    }

    pub async fn guard<T>(
        &self,
        work: impl Future<Output = Result<T, SendError>>,
    ) -> Result<T, SendError> {
        let mut work = std::pin::pin!(work);
        loop {
            self.check()?;
            if let Ok(done) = tokio::time::timeout(LOOK_EVERY, &mut work).await {
                return done;
            }
        }
    }
}

pub async fn off_the_task<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, SendError> + Send + 'static,
) -> Result<T, SendError> {
    tokio::task::spawn_blocking(work)
        .await
        .unwrap_or(Err(SendError::ConnectionLost))
}
