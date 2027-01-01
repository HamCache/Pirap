mod documents;
mod layout;
mod own_writes;
mod sources;
mod timing;
mod worker;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};
use std::thread::{self, JoinHandle};

use notify::{Event, EventHandler};
use pirap_application::ports::{WatchError, WatchHandle, WatchSink, Watcher};
use pirap_domain::WorkspaceRoot;

pub use own_writes::OwnWrites;

use crate::git::OwnIndex;
use sources::SourceFiles;
use worker::{Signal, Worker};

pub struct WorkspaceWatcher {
    root: PathBuf,
    own_writes: Arc<OwnWrites>,
    own_index: Arc<OwnIndex>,
}

impl WorkspaceWatcher {
    pub fn new(root: &WorkspaceRoot, own_writes: Arc<OwnWrites>) -> Self {
        Self {
            root: root.as_path().to_owned(),
            own_writes,
            own_index: Arc::default(),
        }
    }

    pub fn that_knows(self, own_index: Arc<OwnIndex>) -> Self {
        Self { own_index, ..self }
    }
}

impl Watcher for WorkspaceWatcher {
    fn start(&self, sink: WatchSink) -> Result<Box<dyn WatchHandle>, WatchError> {
        let unwatchable = || WatchError::Unwatchable(self.root.clone());
        let root = self.root.canonicalize().map_err(|_| unwatchable())?;
        let (signals, inbox) = channel();
        let sources = Arc::new(SourceFiles::of(root.clone()));
        let mut worker = Worker::start_watching(
            root,
            signals.clone(),
            Arc::clone(&sources),
            Arc::clone(&self.own_index),
        )
        .map_err(|_| unwatchable())?;
        self.own_writes
            .follow(worker.documents(), || worker.read_first_state())
            .map_err(|_| unwatchable())?;
        let thread = thread::Builder::new()
            .name("pirap-watch".to_owned())
            .spawn(move || worker.run(&inbox, &sink))
            .map_err(|_| unwatchable())?;
        Ok(Box::new(RunningWatch {
            signals,
            sources,
            thread: Some(thread),
        }))
    }
}

struct RunningWatch {
    signals: Sender<Signal>,
    sources: Arc<SourceFiles>,
    thread: Option<JoinHandle<()>>,
}

impl WatchHandle for RunningWatch {
    fn watch_source_files(&self, files: &[PathBuf]) -> Result<(), WatchError> {
        self.sources.replace(files, &self.signals)
    }
}

impl Drop for RunningWatch {
    fn drop(&mut self) {
        self.sources.clear();
        let worker_is_gone = self.signals.send(Signal::Stop).is_err();
        if let Some(thread) = self.thread.take()
            && !worker_is_gone
            && thread.thread().id() != thread::current().id()
        {
            let _ = thread.join();
        }
    }
}

fn forward(
    signals: Sender<Signal>,
    meaning_of: impl Fn(&Path) -> Option<Signal> + Send + 'static,
) -> impl EventHandler {
    move |event: notify::Result<Event>| {
        let signal = match event {
            Ok(event) if event.need_rescan() => Some(Signal::FilesChanged),
            Ok(event) if event.kind.is_access() => None,
            Ok(event) => event.paths.iter().filter_map(|path| meaning_of(path)).min(),
            Err(_) => Some(Signal::FilesChanged),
        };
        if let Some(signal) = signal {
            let _ = signals.send(signal);
        }
    }
}
