use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Instant, SystemTime};

use notify::{Config, RecommendedWatcher, Watcher as _};
use pirap_application::ports::{WatchEvent, WatchSink};

use super::documents::IgnoreFiles;
use super::forward;
use super::layout::{IndexState, Layout};
use super::own_writes::{SharedDocuments, lock};
use super::sources::SourceFiles;
use super::timing::{HEARTBEAT, POLL, Pending, SleepDetector};
use crate::git::{self, GitState, OwnIndex};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Signal {
    Stop,
    FilesChanged,
    Changed,
    GitIsWriting,
}

pub(super) struct Worker {
    root: PathBuf,
    signals: Sender<Signal>,
    layout: Layout,
    watcher: RecommendedWatcher,
    documents: SharedDocuments,
    sources: Arc<SourceFiles>,
    git: Option<GitState>,
    index: IndexState,
    own_index: Arc<OwnIndex>,
    files_have_changed: bool,
    ignore_files: IgnoreFiles,
    documents_are_readable: bool,
}

impl Worker {
    pub(super) fn start_watching(
        root: PathBuf,
        signals: Sender<Signal>,
        sources: Arc<SourceFiles>,
        own_index: Arc<OwnIndex>,
    ) -> notify::Result<Self> {
        let layout = Layout::read(&root);
        let watcher = watch(&layout, &signals)?;
        Ok(Self {
            root,
            signals,
            layout,
            watcher,
            documents: SharedDocuments::default(),
            sources,
            git: None,
            index: IndexState::default(),
            own_index,
            files_have_changed: false,
            ignore_files: IgnoreFiles::new(),
            documents_are_readable: true,
        })
    }

    pub(super) fn documents(&self) -> SharedDocuments {
        Arc::clone(&self.documents)
    }

    pub(super) fn read_first_state(&mut self) -> io::Result<()> {
        self.git = git::state(&self.root).ok();
        self.index = self.layout.index_state();
        let mut documents = lock(&self.documents);
        let scan = documents.scan(&self.layout.pirap)?;
        documents.accept(scan);
        self.ignore_files = documents.ignore_files().clone();
        self.ignore_files.extend(self.layout.ignore_files());
        Ok(())
    }

    pub(super) fn run(mut self, inbox: &Receiver<Signal>, sink: &WatchSink) {
        let mut pending: Option<Pending> = None;
        let mut sleep = SleepDetector::starting(Instant::now(), SystemTime::now());
        loop {
            let patience = if pending.is_some() { POLL } else { HEARTBEAT };
            match inbox.recv_timeout(patience) {
                Ok(Signal::Stop) | Err(RecvTimeoutError::Disconnected) => return,
                Ok(signal) => {
                    self.files_have_changed |= signal == Signal::FilesChanged;
                    note(&mut pending, signal);
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
            if sleep.has_slept(Instant::now(), SystemTime::now()) {
                self.files_have_changed = true;
                note(&mut pending, Signal::Changed);
            }
            let Some(waiting) = &mut pending else {
                continue;
            };
            let activity = self.layout.git_activity(SystemTime::now());
            let now = Instant::now();
            waiting.observe(now, activity);
            if !waiting.is_due(now, activity) {
                continue;
            }
            match self.report(inbox, waiting) {
                Report::Ready {
                    events,
                    has_moved_since,
                } => pending = self.tell(events, has_moved_since, sink),
                Report::MovedWhileReading => {}
                Report::Stopped => return,
            }
        }
    }

    fn tell(
        &mut self,
        events: Vec<WatchEvent>,
        has_moved_since: bool,
        sink: &WatchSink,
    ) -> Option<Pending> {
        events.into_iter().for_each(|event| sink(event));
        let has_a_new_layout = self.follow_layout();
        (has_a_new_layout || has_moved_since).then(|| Pending::starting(Instant::now()))
    }

    fn report(&mut self, inbox: &Receiver<Signal>, waiting: &mut Pending) -> Report {
        let git = git::state(&self.root);
        let index = self.layout.index_state();
        let shared = self.documents();
        let mut documents = lock(&shared);
        let scan = documents.scan(&self.layout.pirap);
        let mut has_moved_since = false;
        let mut files_have_moved = false;
        for signal in inbox.try_iter() {
            match signal {
                Signal::Stop => return Report::Stopped,
                Signal::FilesChanged | Signal::Changed | Signal::GitIsWriting => {
                    has_moved_since |= signal != Signal::GitIsWriting;
                    files_have_moved |= signal == Signal::FilesChanged;
                    waiting.touch(Instant::now());
                }
            }
        }
        self.files_have_changed |= files_have_moved;
        let activity = self.layout.git_activity(SystemTime::now());
        let now = Instant::now();
        waiting.observe(now, activity);
        if !waiting.is_due(now, activity) {
            return Report::MovedWhileReading;
        }

        let mut events = Vec::new();
        let was_readable = self.git.is_some() && self.documents_are_readable;
        match git {
            Ok(now) => {
                let before = self.git.replace(now.clone());
                if before.as_ref().map(|state| &state.head) != Some(&now.head) {
                    events.push(WatchEvent::HeadMoved(now.head));
                }
                if before.map(|state| state.refs) != Some(now.refs) {
                    events.push(WatchEvent::RefsChanged);
                }
            }
            Err(_) => self.git = None,
        }
        self.documents_are_readable = scan.is_ok();
        if let Ok(mut scan) = scan {
            let changed = std::mem::take(&mut scan.changed);
            documents.accept(scan);
            if !changed.is_empty() {
                events.push(WatchEvent::DocumentsChanged(changed));
            }
            if self.git.is_some() {
                let mut ignore_files = documents.ignore_files().clone();
                ignore_files.extend(self.layout.ignore_files());
                let has_changed = ignore_files != self.ignore_files;
                self.ignore_files = ignore_files;
                if has_changed && !events.iter().any(is_a_move_of_the_head) {
                    events.push(WatchEvent::IgnoreRulesChanged);
                }
            }
        }
        drop(documents);
        let sources = self.sources.take_changed();
        events.extend(sources.into_iter().map(WatchEvent::SourceFileChanged));
        let is_readable = self.git.is_some() && self.documents_are_readable;
        if was_readable && !is_readable {
            events.push(WatchEvent::EventsWereLost);
        }
        let before = std::mem::replace(&mut self.index, index);
        let is_the_index_of_another =
            before != self.index && !self.index.differs_by_our_write(&before, &self.own_index);
        let files_have_changed = std::mem::replace(&mut self.files_have_changed, files_have_moved);
        if files_have_changed || is_the_index_of_another {
            events.push(WatchEvent::WorktreeChanged);
        }
        Report::Ready {
            events,
            has_moved_since,
        }
    }

    fn follow_layout(&mut self) -> bool {
        let layout = Layout::read(&self.root);
        if layout == self.layout {
            return false;
        }
        let Ok(watcher) = watch(&layout, &self.signals) else {
            return false;
        };
        self.watcher = watcher;
        let mut ignore_files = lock(&self.documents).ignore_files().clone();
        ignore_files.extend(layout.ignore_files().into_iter().map(|(file, now)| {
            let before = self.ignore_files.get(&file).copied();
            (file, before.unwrap_or(now))
        }));
        self.ignore_files = ignore_files;
        self.layout = layout;
        true
    }
}

enum Report {
    Ready {
        events: Vec<WatchEvent>,
        has_moved_since: bool,
    },
    MovedWhileReading,
    Stopped,
}

fn is_a_move_of_the_head(event: &WatchEvent) -> bool {
    matches!(event, WatchEvent::HeadMoved(_))
}

fn note(pending: &mut Option<Pending>, signal: Signal) {
    let now = Instant::now();
    match (pending.as_mut(), signal) {
        (Some(waiting), _) => waiting.touch(now),
        (None, Signal::FilesChanged | Signal::Changed) => *pending = Some(Pending::starting(now)),
        (None, Signal::GitIsWriting | Signal::Stop) => {}
    }
}

fn watch(layout: &Layout, signals: &Sender<Signal>) -> notify::Result<RecommendedWatcher> {
    let places = layout.clone();
    let handler = forward(signals.clone(), move |path| places.meaning_of(path));
    let mut watcher = RecommendedWatcher::new(handler, Config::default())?;
    for (path, mode) in layout.watched() {
        watcher.watch(path, *mode)?;
    }
    Ok(watcher)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::mpsc::channel;
    use std::thread;
    use std::time::Duration;

    use notify::EventHandler;
    use notify::event::{Event, EventKind, Flag};

    use super::*;

    #[test]
    fn a_change_during_a_look_that_cannot_wait_leads_to_another_look() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().canonicalize().unwrap();
        fs::create_dir(root.join("pirap")).unwrap();
        let (signals, _) = channel();
        let sources = Arc::new(SourceFiles::of(root.clone()));
        let mut worker = Worker::start_watching(root, signals, sources, Arc::default()).unwrap();
        worker.read_first_state().unwrap();
        let long_ago = Instant::now().checked_sub(Duration::from_secs(60)).unwrap();
        for (signal, is_looked_at_again) in [
            (None, false),
            (Some(Signal::GitIsWriting), false),
            (Some(Signal::Changed), true),
            (Some(Signal::FilesChanged), true),
        ] {
            let (during_the_look, inbox) = channel();
            signal
                .into_iter()
                .for_each(|signal| during_the_look.send(signal).unwrap());
            let report = worker.report(&inbox, &mut Pending::starting(long_ago));
            let Report::Ready {
                events,
                has_moved_since,
            } = report
            else {
                panic!("it has waited long enough");
            };
            let sink: WatchSink = Arc::new(|_| {});
            let next = worker.tell(events, has_moved_since, &sink);
            assert_eq!(next.is_some(), is_looked_at_again, "{signal:?}");
            let files_have_moved = signal == Some(Signal::FilesChanged);
            assert_eq!(worker.files_have_changed, files_have_moved, "{signal:?}");
        }
    }

    #[test]
    fn a_loss_of_events_leads_to_a_look_at_every_file() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().canonicalize().unwrap();
        let file = root.join("pirap/environments/dev.yaml");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, "old").unwrap();
        let (signals, inbox) = channel();
        let sources = Arc::new(SourceFiles::of(root.clone()));
        let mut worker =
            Worker::start_watching(root, signals.clone(), sources, Arc::default()).unwrap();
        worker.read_first_state().unwrap();
        for (path, _) in worker.layout.watched().to_vec() {
            worker.watcher.unwatch(&path).unwrap();
        }
        inbox.try_iter().for_each(drop);
        fs::write(&file, "new").unwrap();

        let (seen, events) = channel();
        let sink: WatchSink = Arc::new(move |event| seen.send(event).unwrap());
        let running = thread::spawn(move || worker.run(&inbox, &sink));
        let nothing = events.recv_timeout(Duration::from_millis(300));
        assert!(nothing.is_err(), "{nothing:?}");

        let lost = Event::new(EventKind::Other).set_flag(Flag::Rescan);
        forward(signals.clone(), |_| None).handle_event(Ok(lost));
        assert_eq!(
            events.recv_timeout(Duration::from_secs(20)),
            Ok(WatchEvent::DocumentsChanged(vec![
                "environments/dev.yaml".parse().unwrap()
            ]))
        );
        signals.send(Signal::Stop).unwrap();
        running.join().unwrap();
    }
}
