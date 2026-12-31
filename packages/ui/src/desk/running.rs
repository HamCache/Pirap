use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use pirap_application::ports::StopSwitch;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Waiting,
    Running,
    Ended,
}

struct Inner {
    stage: Mutex<Stage>,
    moved: Condvar,
}

#[derive(Clone)]
pub(crate) struct Running {
    inner: Arc<Inner>,
    pub stop: StopSwitch,
    is_a_commit: bool,
}

pub(crate) struct Turn(Arc<Inner>);

impl Inner {
    fn stage(&self) -> MutexGuard<'_, Stage> {
        self.stage.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        *self.0.stage() = Stage::Ended;
        self.0.moved.notify_all();
    }
}

impl Running {
    pub fn begin(&self) -> Option<Turn> {
        let mut stage = self.inner.stage();
        if *stage != Stage::Waiting {
            return None;
        }
        *stage = Stage::Running;
        Some(Turn(self.inner.clone()))
    }

    fn wait_until(&self, limit: Instant) {
        let mut stage = self.inner.stage();
        if *stage == Stage::Waiting {
            *stage = Stage::Ended;
        }
        while *stage != Stage::Ended {
            let left = limit.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return;
            }
            let waited = self.inner.moved.wait_timeout(stage, left);
            stage = waited.unwrap_or_else(PoisonError::into_inner).0;
        }
    }
}

#[derive(Default)]
pub(crate) struct GitRuns(Vec<Running>);

impl GitRuns {
    pub fn add(&mut self, is_a_commit: bool) -> Running {
        let running = Running {
            inner: Arc::new(Inner {
                stage: Mutex::new(Stage::Waiting),
                moved: Condvar::new(),
            }),
            stop: StopSwitch::default(),
            is_a_commit,
        };
        self.0.push(running.clone());
        running
    }

    pub fn remove(&mut self, ended: &Running) {
        self.0.retain(|run| !Arc::ptr_eq(&run.inner, &ended.inner));
    }

    pub fn has_a_commit(&self) -> bool {
        self.0.iter().any(|run| run.is_a_commit)
    }

    pub fn stop(&self) {
        for run in &self.0 {
            run.stop.stop();
        }
    }

    pub fn stop_and_wait(&mut self, limit: Duration) {
        self.stop();
        let limit = Instant::now() + limit;
        for run in self.0.drain(..) {
            run.wait_until(limit);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::channel;
    use std::thread;

    use super::*;

    const LONG: Duration = Duration::from_secs(20);

    #[test]
    fn a_quit_stops_the_work_and_waits_until_it_has_cleaned_up() {
        let mut runs = GitRuns::default();
        let run = runs.add(true);
        let is_clean = Arc::new(AtomicBool::new(false));
        let (started, has_started) = channel();
        let cleaned = is_clean.clone();
        let work = thread::spawn(move || {
            let turn = run.begin();
            started.send(turn.is_some()).expect("the test listens");
            while !run.stop.is_stopped() {
                thread::sleep(Duration::from_millis(1));
            }
            thread::sleep(Duration::from_millis(50));
            cleaned.store(true, Ordering::SeqCst);
        });
        assert_eq!(has_started.recv(), Ok(true));
        runs.stop_and_wait(LONG);
        assert!(is_clean.load(Ordering::SeqCst));
        assert!(!runs.has_a_commit());
        work.join().expect("the work ends");
    }

    #[test]
    fn work_that_has_not_begun_at_the_quit_never_begins() {
        let mut runs = GitRuns::default();
        let run = runs.add(true);
        let before = Instant::now();
        runs.stop_and_wait(LONG);
        assert!(before.elapsed() < LONG / 2);
        assert!(run.begin().is_none());
    }

    #[test]
    fn work_that_does_not_end_holds_a_quit_only_for_a_while() {
        let (done, is_done) = channel();
        thread::spawn(move || {
            let mut runs = GitRuns::default();
            let turn = runs.add(true).begin();
            runs.stop_and_wait(Duration::from_millis(30));
            let _ = done.send(turn.is_some());
        });
        assert_eq!(is_done.recv_timeout(LONG), Ok(true));
    }

    #[test]
    fn only_a_commit_counts_as_one() {
        let mut runs = GitRuns::default();
        let stage = runs.add(false);
        assert!(!runs.has_a_commit());
        let commit = runs.add(true);
        runs.remove(&stage);
        assert!(runs.has_a_commit());
        runs.remove(&commit);
        assert!(!runs.has_a_commit());
    }
}
