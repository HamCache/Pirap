use std::sync::{Condvar, Mutex, PoisonError};
use std::time::Duration;

use super::WorkspaceSession;
use crate::lock;

#[derive(Default)]
pub(super) struct SendsUnderWay {
    count: Mutex<usize>,
    ended: Condvar,
}

pub(super) struct UnderWay<'a>(&'a SendsUnderWay);

impl SendsUnderWay {
    pub fn begin(&self) -> UnderWay<'_> {
        *lock(&self.count) += 1;
        UnderWay(self)
    }
}

impl Drop for UnderWay<'_> {
    fn drop(&mut self) {
        *lock(&self.0.count) -= 1;
        self.0.ended.notify_all();
    }
}

impl WorkspaceSession {
    pub fn wait_for_stopped_sends(&self, limit: Duration) {
        let sends = &self.sends_under_way;
        let count = lock(&sends.count);
        let waited = sends
            .ended
            .wait_timeout_while(count, limit, |count| *count > 0);
        drop(waited.unwrap_or_else(PoisonError::into_inner));
    }
}
