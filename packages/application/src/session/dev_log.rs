use std::collections::VecDeque;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use pirap_domain::{
    Address, DocPath, RedactedText, Redactor, SecretValue, Timestamp, spellings_in_another_host,
};

use super::WorkspaceSession;
use crate::lock;
use crate::ports::{
    Answer, ConsoleLine, Leg, LineKind, SendError, SendOrder, Sender, Sent, StopSwitch, Timings,
    TripWatch,
};
use crate::privacy::Privacy;

pub const MOST_CONSOLE_ROWS: usize = 5000;
pub const MOST_NETWORK_ROWS: usize = 1000;
const FIRST_STATUS_OF_AN_ERROR: u16 = 400;
const MOST_BYTES_OF_A_TEXT: usize = 10 * 1024;
const MOST_BYTES_OF_A_CHARACTER: usize = 4;
const BYTES_KEPT_PAST_THE_CUT: usize = 16 * 1024;
const MOST_BYTES_KEPT: usize = MOST_BYTES_OF_A_TEXT + BYTES_KEPT_PAST_THE_CUT;

#[derive(Debug, Clone, Copy)]
pub struct AskedBy<'a> {
    pub path: &'a DocPath,
    pub moves_seen: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsoleRow {
    pub id: u64,
    pub request: DocPath,
    pub moves_seen: usize,
    pub printed: ConsoleLine,
    pub is_cut: bool,
    kept: Option<Kept>,
}

#[derive(Clone, PartialEq, Eq)]
struct Kept {
    text: RedactedText,
    goes_on: bool,
}

impl fmt::Debug for Kept {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Kept").finish_non_exhaustive()
    }
}

impl Kept {
    fn of(whole: &RedactedText) -> Option<Self> {
        (whole.as_str().len() > MOST_BYTES_OF_A_TEXT).then(|| Self {
            text: whole.cut_to_bytes(MOST_BYTES_KEPT),
            goes_on: whole.as_str().len() > MOST_BYTES_KEPT,
        })
    }

    fn shown(&self) -> RedactedText {
        let far_from_the_end = (self.text.as_str().len()).saturating_sub(BYTES_KEPT_PAST_THE_CUT);
        let most_bytes = if self.goes_on {
            MOST_BYTES_OF_A_TEXT.min(far_from_the_end)
        } else {
            MOST_BYTES_OF_A_TEXT
        };
        self.text.cut_to_bytes(most_bytes)
    }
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
    pub moves_seen: usize,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ConsoleFilter {
    #[default]
    All,
    Messages,
    Warnings,
    Errors,
}

impl ConsoleFilter {
    pub fn lets_through(self, kind: LineKind) -> bool {
        match self {
            Self::All => true,
            Self::Messages => matches!(kind, LineKind::Log | LineKind::Info),
            Self::Warnings => kind == LineKind::Warn,
            Self::Errors => kind == LineKind::Error,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NetworkFilter {
    #[default]
    All,
    Errors,
    Scripts,
}

impl NetworkFilter {
    pub fn lets_through(self, row: &NetworkRow) -> bool {
        match self {
            Self::All => true,
            Self::Errors => match row.state {
                RequestState::Answered { status, .. } => status >= FIRST_STATUS_OF_AN_ERROR,
                RequestState::Failed(_) => true,
                RequestState::UnderWay | RequestState::Stopped => false,
            },
            Self::Scripts => row.origin == RequestOrigin::Script,
        }
    }
}

fn holds(text: &str, lowercase: &str) -> bool {
    lowercase.is_empty() || text.to_lowercase().contains(lowercase)
}

impl ConsoleRow {
    fn has(&self, lowercase: &str) -> bool {
        let printed = &self.printed;
        holds(printed.text.as_str(), lowercase) || holds(&printed.place.title, lowercase)
    }
}

impl NetworkRow {
    fn has(&self, lowercase: &str) -> bool {
        let state = match &self.state {
            RequestState::Answered { status, reason } => format!("{status} {reason}"),
            RequestState::Failed(why) => why.to_string(),
            RequestState::UnderWay | RequestState::Stopped => String::new(),
        };
        let texts = [self.method.as_str(), self.url.as_str(), state.as_str()];
        texts.into_iter().any(|text| holds(text, lowercase))
    }
}

pub type Wake = Arc<dyn Fn() + Send + Sync>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct Learned {
    used: usize,
    version: u64,
}

impl Learned {
    fn or_less(self, other: Self) -> Self {
        Self {
            used: self.used.min(other.used),
            version: self.version.min(other.version),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FoundUpTo {
    id: u64,
    learned: Learned,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundRows {
    pub ids: Vec<u64>,
    pub oldest: Option<u64>,
    pub goes_on: bool,
    pub up_to: FoundUpTo,
}

struct Logged<T> {
    row: Arc<T>,
    hidden_with: Learned,
}

impl<T> Clone for Logged<T> {
    fn clone(&self) -> Self {
        Self {
            row: self.row.clone(),
            hidden_with: self.hidden_with,
        }
    }
}

type Log<T> = VecDeque<Logged<T>>;

trait LogRow: Clone + PartialEq {
    fn id(&self) -> u64;
    fn log_in(rows: &mut Rows) -> &mut Log<Self>;
    fn hidden_by(&self, hider: &LaterHider) -> Self;
}

fn find_logged<T: LogRow>(rows: &mut Rows, id: u64) -> Option<&mut Logged<T>> {
    let log = T::log_in(rows);
    let at = log.binary_search_by_key(&id, |one| one.row.id()).ok()?;
    log.get_mut(at)
}

#[derive(Default)]
pub(super) struct DevLog {
    rows: Mutex<Rows>,
    hider: Mutex<Option<Arc<LaterHider>>>,
    revision: AtomicU64,
    is_unread: AtomicBool,
    wake: Mutex<Option<Wake>>,
}

#[derive(Default)]
struct Rows {
    console: Log<ConsoleRow>,
    network: Log<NetworkRow>,
    last_id: u64,
    used: Vec<SecretValue>,
}

impl Rows {
    fn next_id(&mut self) -> u64 {
        self.last_id += 1;
        self.last_id
    }
}

impl DevLog {
    pub fn printed(&self, asked_by: AskedBy<'_>, mut printed: ConsoleLine) {
        let kept = Kept::of(&printed.text);
        if let Some(kept) = &kept {
            printed.text = kept.shown();
        }
        {
            let mut rows = lock(&self.rows);
            let row = ConsoleRow {
                id: rows.next_id(),
                request: asked_by.path.clone(),
                moves_seen: asked_by.moves_seen,
                is_cut: kept.is_some(),
                printed,
                kept,
            };
            if rows.console.len() >= MOST_CONSOLE_ROWS {
                rows.console.pop_front();
            }
            rows.console.push_back(Logged {
                row: Arc::new(row),
                hidden_with: Learned::default(),
            });
        }
        self.changed();
    }

    pub fn learned(&self, used: &[SecretValue]) {
        let has_rows = {
            let mut rows = lock(&self.rows);
            let known_before = rows.used.len();
            for secret in used {
                if !rows.used.contains(secret) {
                    rows.used.push(secret.clone());
                }
            }
            let has_rows = !(rows.console.is_empty() && rows.network.is_empty());
            has_rows && rows.used.len() > known_before
        };
        if has_rows {
            self.changed();
        }
    }

    fn add_request(&self, hidden_with: Learned, mut row: NetworkRow) -> u64 {
        let id = {
            let mut rows = lock(&self.rows);
            row.id = rows.next_id();
            let id = row.id;
            if rows.network.len() >= MOST_NETWORK_ROWS {
                rows.network.pop_front();
            }
            rows.network.push_back(Logged {
                row: Arc::new(row),
                hidden_with,
            });
            id
        };
        self.changed();
        id
    }

    fn change_request(&self, id: u64, hidden_with: Learned, change: impl FnOnce(&mut NetworkRow)) {
        {
            let mut rows = lock(&self.rows);
            let Some(logged) = find_logged::<NetworkRow>(&mut rows, id) else {
                return;
            };
            logged.hidden_with = logged.hidden_with.or_less(hidden_with);
            change(Arc::make_mut(&mut logged.row));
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

    fn is_read(&self) {
        self.is_unread.store(false, Ordering::Release);
    }
}

impl WorkspaceSession {
    pub fn dev_log_revision(&self) -> u64 {
        let logged = self.dev_log.revision.load(Ordering::Acquire);
        logged.saturating_add(self.state().secrets_version)
    }

    pub fn follow_dev_log(&self, wake: Wake) {
        *lock(&self.dev_log.wake) = Some(wake);
        self.dev_log.is_unread.store(false, Ordering::Release);
    }

    pub fn find_in_console(
        &self,
        filter: ConsoleFilter,
        search: &str,
        since: Option<FoundUpTo>,
    ) -> FoundRows {
        let lets_through = |row: &ConsoleRow| filter.lets_through(row.printed.kind);
        self.find_rows(search, since, lets_through, ConsoleRow::has)
    }

    pub fn find_in_network(&self, filter: NetworkFilter, search: &str) -> FoundRows {
        let lets_through = |row: &NetworkRow| filter.lets_through(row);
        self.find_rows(search, None, lets_through, NetworkRow::has)
    }

    fn find_rows<T: LogRow>(
        &self,
        search: &str,
        since: Option<FoundUpTo>,
        lets_through: impl Fn(&T) -> bool,
        has: impl Fn(&T, &str) -> bool,
    ) -> FoundRows {
        self.dev_log.is_read();
        let learned = self.learned_so_far();
        let since = since.filter(|found| search.is_empty() || found.learned == learned);
        let after = since.map_or(0, |found| found.id);
        let (mut ids, oldest, last_id) = {
            let mut rows = lock(&self.dev_log.rows);
            let last_id = rows.last_id;
            let log = T::log_in(&mut rows);
            let first = log.partition_point(|one| one.row.id() <= after);
            let new = log.range(first..).filter(|one| lets_through(&one.row));
            let ids: Vec<u64> = new.map(|one| one.row.id()).collect();
            (ids, log.front().map(|one| one.row.id()), last_id)
        };
        if !search.is_empty() {
            let search = search.to_lowercase();
            let hider = self.later_hider();
            ids.retain(|id| {
                let row = self.hidden_row::<T>(*id, &hider);
                row.is_some_and(|row| has(&row, &search))
            });
        }
        FoundRows {
            ids,
            oldest,
            goes_on: since.is_some(),
            up_to: FoundUpTo {
                id: last_id,
                learned,
            },
        }
    }

    pub fn clear_console(&self) {
        lock(&self.dev_log.rows).console.clear();
        self.dev_log.changed();
    }

    pub fn clear_network(&self) {
        lock(&self.dev_log.rows).network.clear();
        self.dev_log.changed();
    }

    pub fn network(&self) -> Vec<Arc<NetworkRow>> {
        self.every_row()
    }

    pub fn console(&self) -> Vec<Arc<ConsoleRow>> {
        self.every_row()
    }

    pub fn network_row(&self, id: u64) -> Option<Arc<NetworkRow>> {
        self.hidden_row(id, &self.later_hider())
    }

    pub fn console_row(&self, id: u64) -> Option<Arc<ConsoleRow>> {
        self.hidden_row(id, &self.later_hider())
    }

    fn every_row<T: LogRow>(&self) -> Vec<Arc<T>> {
        self.dev_log.is_read();
        let ids: Vec<u64> = {
            let mut rows = lock(&self.dev_log.rows);
            let log = T::log_in(&mut rows);
            log.iter().map(|one| one.row.id()).collect()
        };
        let hider = self.later_hider();
        let rows = ids.into_iter().filter_map(|id| self.hidden_row(id, &hider));
        rows.collect()
    }

    fn hidden_row<T: LogRow>(&self, id: u64, hider: &LaterHider) -> Option<Arc<T>> {
        let logged = find_logged::<T>(&mut lock(&self.dev_log.rows), id)?.clone();
        if logged.hidden_with == hider.learned {
            return Some(logged.row);
        }
        let hidden = logged.row.hidden_by(hider);
        let row = if hidden == *logged.row {
            logged.row.clone()
        } else {
            Arc::new(hidden)
        };
        let mut rows = lock(&self.dev_log.rows);
        if let Some(now) = find_logged::<T>(&mut rows, id)
            && Arc::ptr_eq(&now.row, &logged.row)
        {
            *now = Logged {
                row: row.clone(),
                hidden_with: hider.learned,
            };
        }
        Some(row)
    }

    fn learned_so_far(&self) -> Learned {
        let version = self.state().secrets_version;
        let used = lock(&self.dev_log.rows).used.len();
        Learned { used, version }
    }

    fn later_hider(&self) -> Arc<LaterHider> {
        let learned = self.learned_so_far();
        let kept = lock(&self.dev_log.hider).clone();
        if let Some(hider) = kept.filter(|hider| hider.learned == learned) {
            return hider;
        }
        let used = lock(&self.dev_log.rows).used.clone();
        let hider = Arc::new(LaterHider {
            learned,
            used: Redactor::new(&used),
            privacy: self.privacy(),
        });
        *lock(&self.dev_log.hider) = Some(hider.clone());
        hider
    }
}

impl LogRow for ConsoleRow {
    fn id(&self) -> u64 {
        self.id
    }

    fn log_in(rows: &mut Rows) -> &mut Log<Self> {
        &mut rows.console
    }

    fn hidden_by(&self, hider: &LaterHider) -> Self {
        let mut hidden = self.clone();
        match &mut hidden.kept {
            Some(kept) => {
                kept.text = hider.hide(&kept.text);
                hidden.printed.text = kept.shown();
            }
            None => {
                let text = hider.hide(&hidden.printed.text);
                hidden.printed.text = text.cut_to_bytes(MOST_BYTES_OF_A_TEXT);
            }
        }
        hidden
    }
}

impl LogRow for NetworkRow {
    fn id(&self) -> u64 {
        self.id
    }

    fn log_in(rows: &mut Rows) -> &mut Log<Self> {
        &mut rows.network
    }

    fn hidden_by(&self, hider: &LaterHider) -> Self {
        let mut hidden = self.clone();
        hidden.url = hider.hide_shown(&self.url);
        hidden.state = match &self.state {
            RequestState::Answered { status, reason } => RequestState::Answered {
                status: *status,
                reason: hider.hide_shown(reason),
            },
            RequestState::Failed(why) => RequestState::Failed(hider.hide_shown(why)),
            state @ (RequestState::UnderWay | RequestState::Stopped) => state.clone(),
        };
        let headers = hidden.sent_headers.iter_mut();
        for (name, value) in headers.chain(&mut hidden.received_headers) {
            *name = hider.hide_name(name);
            *value = hider.hide_shown(value);
        }
        hidden
    }
}

struct LaterHider {
    learned: Learned,
    used: Redactor,
    privacy: Privacy,
}

impl LaterHider {
    fn hide(&self, shown: &RedactedText) -> RedactedText {
        let text = self.used.redact(shown.as_str());
        self.privacy.hide(None, text.as_str())
    }

    fn hide_shown(&self, shown: &RedactedText) -> RedactedText {
        let was_cut = shown.as_str().len() > MOST_BYTES_OF_A_TEXT - MOST_BYTES_OF_A_CHARACTER;
        if was_cut {
            return RedactedText::hidden();
        }
        self.hide(shown).cut_to_bytes(MOST_BYTES_OF_A_TEXT)
    }

    fn hide_name(&self, name: &str) -> String {
        let text = self.used.redact(name);
        self.privacy.hide(None, text.as_str()).to_string()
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
    asked_by: AskedBy<'a>,
    used: Mutex<Vec<SecretValue>>,
    first_host: OnceLock<String>,
    legs: Mutex<Legs>,
}

impl<'a> Traced<'a> {
    pub fn new(
        session: &'a WorkspaceSession,
        origin: RequestOrigin,
        asked_by: AskedBy<'a>,
        used: Vec<SecretValue>,
    ) -> Self {
        session.dev_log.learned(&used);
        Self {
            session,
            origin,
            asked_by,
            used: Mutex::new(used),
            first_host: OnceLock::new(),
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
            Err(error) => {
                if let SendError::PrivatePayloadKept { host } = error {
                    self.learn_the_spellings_in(host);
                }
                self.failed(error);
            }
        }
        answer.map_err(|error| {
            let redactor = Redactor::without_short_secrets(&*lock(&self.used));
            error.hidden_by(|text| redactor.redact(text).to_string())
        })
    }

    pub fn secrets(self) -> Vec<SecretValue> {
        let used = self.used.into_inner();
        used.unwrap_or_else(PoisonError::into_inner)
    }

    fn see_the_host_of(&self, url: &str) {
        let Ok(Address { host, .. }) = Address::of(url) else {
            return;
        };
        if *self.first_host.get_or_init(|| host.clone()) != host {
            self.learn_the_spellings_in(&host);
        }
    }

    fn learn_the_spellings_in(&self, url: &str) {
        let mut used = lock(&self.used);
        let mut new = spellings_in_another_host(url, &used);
        new.retain(|spelling| !used.contains(spelling));
        self.session.dev_log.learned(&new);
        used.append(&mut new);
    }

    fn hide(&self, text: &str) -> RedactedText {
        let hidden = self.session.hide_used(text, &lock(&self.used));
        hidden.cut_to_bytes(MOST_BYTES_OF_A_TEXT)
    }

    fn hide_headers(&self, headers: &[(String, String)]) -> Vec<(String, RedactedText)> {
        let hide = |(name, value): &(String, String)| {
            let hidden = self.session.hide_header(name, value, &lock(&self.used));
            let name = self.hide(name).to_string();
            (name, hidden.cut_to_bytes(MOST_BYTES_OF_A_TEXT))
        };
        headers.iter().map(hide).collect()
    }

    fn open(&self, method: &str, url: &str, headers: &[(String, String)]) {
        self.see_the_host_of(url);
        let learned = self.session.learned_so_far();
        let method = self.hide(method).to_string();
        let url = self.hide(url);
        let sent_headers = self.hide_headers(headers);
        let dev_log = &self.session.dev_log;
        let mut legs = lock(&self.legs);
        if legs.is_open {
            dev_log.change_request(legs.row, learned, |row| {
                row.method = method;
                row.url = url;
                row.sent_headers = sent_headers;
            });
            return;
        }
        legs.row = dev_log.add_request(
            learned,
            NetworkRow {
                id: 0,
                at: self.session.app.clock.now(),
                request: self.asked_by.path.clone(),
                moves_seen: self.asked_by.moves_seen,
                origin: self.origin,
                method,
                url,
                state: RequestState::UnderWay,
                time: None,
                timings: None,
                size: None,
                sent_headers,
                received_headers: Vec::new(),
            },
        );
        legs.is_open = true;
        legs.began = Instant::now();
    }

    fn answered(&self, answer: &Answer) {
        let sent = &answer.sent;
        self.open(&sent.method, &sent.url, &sent.headers);
        let learned = self.session.learned_so_far();
        let mut legs = lock(&self.legs);
        let mut timings = answer.timings;
        timings.total = timings.total.saturating_sub(legs.spent_before);
        let state = RequestState::Answered {
            status: answer.status,
            reason: self.hide(&answer.reason),
        };
        let received_headers = self.hide_headers(&answer.headers);
        self.session
            .dev_log
            .change_request(legs.row, learned, |row| {
                row.state = state;
                row.time = Some(timings.total);
                row.timings = Some(timings);
                row.size = Some(answer.body_size);
                row.received_headers = received_headers;
            });
        legs.is_open = false;
    }

    fn failed(&self, error: &SendError) {
        let learned = self.session.learned_so_far();
        let state = match error {
            SendError::Stopped => RequestState::Stopped,
            error => RequestState::Failed(self.hide(&error.to_string())),
        };
        let mut legs = lock(&self.legs);
        let time = legs.is_open.then(|| legs.began.elapsed());
        self.session
            .dev_log
            .change_request(legs.row, learned, |row| {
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
        let learned = self.session.learned_so_far();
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
        self.session
            .dev_log
            .change_request(legs.row, learned, |row| {
                row.state = state;
                row.time = Some(leg.timings.total);
                row.timings = Some(leg.timings);
                row.size = leg.size;
                row.received_headers = received_headers;
            });
        legs.is_open = false;
    }
}
