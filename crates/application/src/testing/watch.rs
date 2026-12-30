use std::path::PathBuf;
use std::sync::{Arc, Mutex, Weak};

use super::lock;
use crate::ports::{WatchError, WatchEvent, WatchHandle, WatchSink, Watcher};

#[derive(Default)]
pub struct ManualWatcher {
    watches: Mutex<Vec<Weak<Watch>>>,
}

struct Watch {
    sink: WatchSink,
    source_files: Mutex<Vec<PathBuf>>,
}

impl ManualWatcher {
    pub fn send(&self, event: &WatchEvent) -> usize {
        let watches = self.live();
        for watch in &watches {
            (watch.sink)(event.clone());
        }
        watches.len()
    }

    pub fn source_files(&self) -> Vec<PathBuf> {
        self.live()
            .iter()
            .flat_map(|watch| lock(&watch.source_files).clone())
            .collect()
    }

    fn live(&self) -> Vec<Arc<Watch>> {
        lock(&self.watches)
            .iter()
            .filter_map(Weak::upgrade)
            .collect()
    }
}

impl Watcher for ManualWatcher {
    fn start(&self, sink: WatchSink) -> Result<Box<dyn WatchHandle>, WatchError> {
        let watch = Arc::new(Watch {
            sink,
            source_files: Mutex::default(),
        });
        lock(&self.watches).push(Arc::downgrade(&watch));
        Ok(Box::new(ManualHandle(watch)))
    }
}

struct ManualHandle(Arc<Watch>);

impl WatchHandle for ManualHandle {
    fn watch_source_files(&self, files: &[PathBuf]) -> Result<(), WatchError> {
        *lock(&self.0.source_files) = files.to_vec();
        Ok(())
    }
}
