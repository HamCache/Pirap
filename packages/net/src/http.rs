use std::io;
use std::sync::Arc;

use pirap_application::ports::{AddedHeader, Answer, SendError, SendOrder, Sender, StopSwitch};

use tokio::runtime::{Builder, Runtime};

use crate::headers::added_headers;
use crate::pool::Pool;
use crate::run::{Shared, run};
use crate::system::{Mac, System};
use crate::watch::Watch;

const THREADS: usize = 2;

pub struct Http {
    runtime: Option<Runtime>,
    shared: Shared,
}

impl Http {
    pub fn new() -> io::Result<Self> {
        Self::on(Arc::new(Mac::default()))
    }

    pub fn on(system: Arc<dyn System>) -> io::Result<Self> {
        let runtime = Builder::new_multi_thread()
            .worker_threads(THREADS)
            .thread_name("pirap-net")
            .enable_all()
            .build()?;
        Ok(Self {
            runtime: Some(runtime),
            shared: Shared {
                pool: Pool::default(),
                system,
            },
        })
    }
}

impl Sender for Http {
    fn added_headers(&self, order: &SendOrder) -> Vec<AddedHeader> {
        added_headers(order)
    }

    fn send(&self, order: &SendOrder, stop: &StopSwitch) -> Result<Answer, SendError> {
        let Some(runtime) = &self.runtime else {
            return Err(SendError::Stopped);
        };
        let watch = Watch::new(stop, order.settings.timeout);
        runtime.block_on(watch.guard(run(&self.shared, order, &watch)))
    }
}

impl Drop for Http {
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}
