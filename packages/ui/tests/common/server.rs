use std::collections::BTreeMap;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use pirap_application::ports::{Answer, SendError, SendOrder, StopSwitch};
use pirap_application::testing::{FakeSender, answer_to};

type Reply = Arc<dyn Fn(&SendOrder) -> Result<Answer, SendError> + Send + Sync>;

const LOOK_AGAIN: Duration = Duration::from_millis(2);
const LONGEST: Duration = Duration::from_secs(20);

#[derive(Default)]
struct Seen {
    waiting: Vec<String>,
    released: BTreeMap<String, Reply>,
    stopped: Vec<String>,
    is_deaf: bool,
    answered: usize,
}

#[derive(Clone, Default)]
pub struct SlowServer(Arc<(Mutex<Seen>, Condvar)>);

impl SlowServer {
    pub fn that_hears_no_stop() -> Self {
        let server = Self::default();
        server.0.0.lock().expect("the fake server lives").is_deaf = true;
        server
    }

    pub fn answered(&self) -> usize {
        self.0.0.lock().expect("the fake server lives").answered
    }

    pub fn sender(&self) -> Arc<FakeSender> {
        let server = self.clone();
        Arc::new(FakeSender::new(move |order, stop| {
            server.serve(order, stop)
        }))
    }

    fn serve(&self, order: &SendOrder, stop: &StopSwitch) -> Result<Answer, SendError> {
        let (seen, moved) = &*self.0;
        let mut seen = seen.lock().expect("the fake server lives");
        seen.waiting.push(order.url.clone());
        moved.notify_all();
        let started = std::time::Instant::now();
        loop {
            if let Some(reply) = seen.released.remove(&order.url) {
                seen.answered += 1;
                return reply(order);
            }
            if stop.is_stopped() && !seen.is_deaf {
                seen.stopped.push(order.url.clone());
                return Err(SendError::Stopped);
            }
            assert!(started.elapsed() < LONGEST, "nobody answers {}", order.url);
            seen = moved
                .wait_timeout(seen, LOOK_AGAIN)
                .expect("the fake server lives")
                .0;
        }
    }

    pub fn answer(&self, url: &str, status: u16, body: &str) {
        let body = body.to_owned();
        self.reply(url, move |order| {
            Ok(answer_to(order, status, &[], body.clone()))
        });
    }

    pub fn reply(
        &self,
        url: &str,
        reply: impl Fn(&SendOrder) -> Result<Answer, SendError> + Send + Sync + 'static,
    ) {
        let (seen, moved) = &*self.0;
        let mut seen = seen.lock().expect("the fake server lives");
        seen.released.insert(url.to_owned(), Arc::new(reply));
        moved.notify_all();
    }

    pub fn got(&self) -> Vec<String> {
        self.0
            .0
            .lock()
            .expect("the fake server lives")
            .waiting
            .clone()
    }

    pub fn saw_a_stop(&self, url: &str) -> bool {
        let seen = self.0.0.lock().expect("the fake server lives");
        seen.stopped.iter().any(|stopped| stopped == url)
    }
}
