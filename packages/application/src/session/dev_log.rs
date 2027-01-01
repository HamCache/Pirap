use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use pirap_domain::DocPath;

use super::WorkspaceSession;
use crate::lock;
use crate::ports::ConsoleLine;

pub const MOST_CONSOLE_ROWS: usize = 5000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsoleRow {
    pub id: u64,
    pub request: DocPath,
    pub printed: ConsoleLine,
}

pub type Wake = Arc<dyn Fn() + Send + Sync>;

#[derive(Default)]
pub(super) struct DevLog {
    rows: Mutex<Rows>,
    revision: AtomicU64,
    is_unread: AtomicBool,
    wake: Mutex<Option<Wake>>,
}

#[derive(Default)]
struct Rows {
    console: VecDeque<Arc<ConsoleRow>>,
    last_id: u64,
}

impl Rows {
    fn next_id(&mut self) -> u64 {
        self.last_id += 1;
        self.last_id
    }
}

impl DevLog {
    pub fn printed(&self, request: &DocPath, printed: ConsoleLine) {
        {
            let mut rows = lock(&self.rows);
            let row = ConsoleRow {
                id: rows.next_id(),
                request: request.clone(),
                printed,
            };
            if rows.console.len() >= MOST_CONSOLE_ROWS {
                rows.console.pop_front();
            }
            rows.console.push_back(Arc::new(row));
        }
        self.changed();
    }

    fn changed(&self) {
        self.revision.fetch_add(1, Ordering::Release);
        if self.is_unread.swap(true, Ordering::AcqRel) {
            return;
        }
        let wake = lock(&self.wake).clone();
        if let Some(wake) = wake {
            wake();
        }
    }

    fn read<T>(&self, copy: impl FnOnce(&Rows) -> T) -> T {
        self.is_unread.store(false, Ordering::Release);
        copy(&lock(&self.rows))
    }
}

impl WorkspaceSession {
    pub fn dev_log_revision(&self) -> u64 {
        self.dev_log.revision.load(Ordering::Acquire)
    }

    pub fn follow_dev_log(&self, wake: Wake) {
        *lock(&self.dev_log.wake) = Some(wake);
        self.dev_log.is_unread.store(false, Ordering::Release);
    }

    pub fn console(&self) -> Vec<Arc<ConsoleRow>> {
        let console = |rows: &Rows| rows.console.iter().cloned().collect();
        self.dev_log.read(console)
    }
}
