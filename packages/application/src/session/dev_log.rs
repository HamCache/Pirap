use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use pirap_domain::{DocPath, RedactedText, SecretValue, Timestamp};

use super::WorkspaceSession;
use crate::lock;
use crate::ports::{
    Answer, ConsoleLine, Leg, SendError, SendOrder, Sender, Sent, StopSwitch, Timings, TripWatch,
};

pub const MOST_CONSOLE_ROWS: usize = 5000;
pub const MOST_NETWORK_ROWS: usize = 1000;
const MOST_BYTES_OF_A_TEXT: usize = 10 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsoleRow {
    pub id: u64,
    pub request: DocPath,
    pub printed: ConsoleLine,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestOrigin {
    Send,
    Script,
    Token,
    Schema,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequestState {
    UnderWay,
    Answered { status: u16, reason: RedactedText },
    Failed(RedactedText),
    Stopped,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkRow {
    pub id: u64,
    pub at: Timestamp,
    pub request: DocPath,
    pub origin: RequestOrigin,
    pub method: String,
    pub url: RedactedText,
    pub state: RequestState,
    pub time: Option<Duration>,
    pub timings: Option<Timings>,
    pub size: Option<u64>,
    pub sent_headers: Vec<(String, RedactedText)>,
    pub received_headers: Vec<(String, RedactedText)>,
}

impl NetworkRow {
    pub fn connect_time(&self) -> Option<Duration> {
        let timings = self.timings?;
        let parts = [timings.lookup, timings.connect, timings.tls];
        parts.into_iter().flatten().reduce(Duration::saturating_add)
    }

    pub fn waiting_time(&self) -> Option<Duration> {
        Some(self.timings?.first_byte)
    }

    pub fn receiving_time(&self) -> Option<Duration> {
        let timings = self.timings?;
        let before = self.connect_time().unwrap_or_default();
        let before = before.saturating_add(timings.first_byte);
        Some(timings.total.saturating_sub(before))
    }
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
    network: VecDeque<Arc<NetworkRow>>,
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

    fn add_request(&self, mut row: NetworkRow) -> u64 {
        let id = {
            let mut rows = lock(&self.rows);
            row.id = rows.next_id();
            let id = row.id;
            if rows.network.len() >= MOST_NETWORK_ROWS {
                rows.network.pop_front();
            }
            rows.network.push_back(Arc::new(row));
            id
        };
        self.changed();
        id
    }

    fn change_request(&self, id: u64, change: impl FnOnce(&mut NetworkRow)) {
        {
            let mut rows = lock(&self.rows);
            let mut newest_first = rows.network.iter_mut().rev();
            let Some(row) = newest_first.find(|row| row.id == id) else {
                return;
            };
            change(Arc::make_mut(row));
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

    pub fn network(&self) -> Vec<Arc<NetworkRow>> {
        let network = |rows: &Rows| rows.network.iter().cloned().collect();
        self.dev_log.read(network)
    }

    pub fn console(&self) -> Vec<Arc<ConsoleRow>> {
        let console = |rows: &Rows| rows.console.iter().cloned().collect();
        self.dev_log.read(console)
    }
}

struct Legs {
    row: u64,
    is_open: bool,
    began: Instant,
    spent_before: Duration,
}

pub(super) struct Traced<'a> {
    session: &'a WorkspaceSession,
    origin: RequestOrigin,
    request: &'a DocPath,
    used: Vec<SecretValue>,
    legs: Mutex<Legs>,
}

impl<'a> Traced<'a> {
    pub fn new(
        session: &'a WorkspaceSession,
        origin: RequestOrigin,
        request: &'a DocPath,
        used: Vec<SecretValue>,
    ) -> Self {
        Self {
            session,
            origin,
            request,
            used,
            legs: Mutex::new(Legs {
                row: 0,
                is_open: false,
                began: Instant::now(),
                spent_before: Duration::ZERO,
            }),
        }
    }

    pub fn send(
        &self,
        sender: &dyn Sender,
        order: &SendOrder,
        stop: &StopSwitch,
    ) -> Result<Answer, SendError> {
        self.open(&order.method, &order.url, &order.headers);
        let answer = sender.send_watched(order, stop, self);
        match &answer {
            Ok(answer) => self.answered(answer),
            Err(error) => self.failed(error),
        }
        answer
    }

    fn hide(&self, text: &str) -> RedactedText {
        let hidden = self.session.hide_used(text, &self.used);
        hidden.cut_to_bytes(MOST_BYTES_OF_A_TEXT)
    }

    fn hide_headers(&self, headers: &[(String, String)]) -> Vec<(String, RedactedText)> {
        let hide = |(name, value): &(String, String)| {
            let hidden = self.session.hide_header(name, value, &self.used);
            let name = self.hide(name).to_string();
            (name, hidden.cut_to_bytes(MOST_BYTES_OF_A_TEXT))
        };
        headers.iter().map(hide).collect()
    }

    fn open(&self, method: &str, url: &str, headers: &[(String, String)]) {
        let method = self.hide(method).to_string();
        let url = self.hide(url);
        let sent_headers = self.hide_headers(headers);
        let dev_log = &self.session.dev_log;
        let mut legs = lock(&self.legs);
        if legs.is_open {
            dev_log.change_request(legs.row, |row| {
                row.method = method;
                row.url = url;
                row.sent_headers = sent_headers;
            });
            return;
        }
        legs.row = dev_log.add_request(NetworkRow {
            id: 0,
            at: self.session.app.clock.now(),
            request: self.request.clone(),
            origin: self.origin,
            method,
            url,
            state: RequestState::UnderWay,
            time: None,
            timings: None,
            size: None,
            sent_headers,
            received_headers: Vec::new(),
        });
        legs.is_open = true;
        legs.began = Instant::now();
    }

    fn answered(&self, answer: &Answer) {
        let sent = &answer.sent;
        self.open(&sent.method, &sent.url, &sent.headers);
        let mut legs = lock(&self.legs);
        let mut timings = answer.timings;
        timings.total = timings.total.saturating_sub(legs.spent_before);
        let state = RequestState::Answered {
            status: answer.status,
            reason: self.hide(&answer.reason),
        };
        let received_headers = self.hide_headers(&answer.headers);
        self.session.dev_log.change_request(legs.row, |row| {
            row.state = state;
            row.time = Some(timings.total);
            row.timings = Some(timings);
            row.size = Some(answer.body_size);
            row.received_headers = received_headers;
        });
        legs.is_open = false;
    }

    fn failed(&self, error: &SendError) {
        let state = match error {
            SendError::Stopped => RequestState::Stopped,
            error => RequestState::Failed(self.hide(&error.to_string())),
        };
        let mut legs = lock(&self.legs);
        let time = legs.is_open.then(|| legs.began.elapsed());
        self.session.dev_log.change_request(legs.row, |row| {
            row.state = state;
            row.time = time.or(row.time);
        });
        legs.is_open = false;
    }
}

impl TripWatch for Traced<'_> {
    fn leaves(&self, sent: &Sent) {
        self.open(&sent.method, &sent.url, &sent.headers);
    }

    fn arrived(&self, leg: Leg) {
        let state = RequestState::Answered {
            status: leg.status,
            reason: self.hide(""),
        };
        let received_headers = self.hide_headers(&leg.headers);
        let mut legs = lock(&self.legs);
        if !legs.is_open {
            return;
        }
        legs.spent_before = legs.spent_before.saturating_add(leg.timings.total);
        self.session.dev_log.change_request(legs.row, |row| {
            row.state = state;
            row.time = Some(leg.timings.total);
            row.timings = Some(leg.timings);
            row.size = leg.size;
            row.received_headers = received_headers;
        });
        legs.is_open = false;
    }
}
