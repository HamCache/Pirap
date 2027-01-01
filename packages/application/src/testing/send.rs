use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use pirap_domain::{Address, DocPath, PackageChecksum, SecretValue};

use super::{RecordingBrowser, lock};
use crate::SendPorts;
use crate::ports::{
    AddedHeader, AddedState, AddedValue, Answer, AppStoreError, CallbackError, CallbackListener,
    PackageFiles, PackagePorts, PackageRegistries, PackageStore, Payload, Randomness, ScriptEvent,
    ScriptHost, ScriptOrder, ScriptOutcome, ScriptRunner, ScriptWatcher, SendError, SendOrder,
    Sender, Sent, StopSwitch, Timings, UnpackError, WaitingCallback,
};

type Respond = dyn Fn(&SendOrder, &StopSwitch) -> Result<Answer, SendError> + Send + Sync;

pub struct FakeSender {
    respond: Box<Respond>,
    sent: Mutex<Vec<(SendOrder, Option<SecretValue>)>>,
}

impl Default for FakeSender {
    fn default() -> Self {
        Self::new(|order, _| Ok(answer_to(order, 200, &[], "")))
    }
}

pub fn answer_to(
    order: &SendOrder,
    status: u16,
    headers: &[(&str, &str)],
    body: impl Into<Vec<u8>>,
) -> Answer {
    let body = body.into();
    let sent_bytes = match &order.payload {
        Payload::Bytes { bytes, .. } => bytes.len(),
        Payload::Empty | Payload::Form(_) | Payload::Multipart(_) | Payload::Attached(_) => 0,
    };
    let size = |bytes: usize| u64::try_from(bytes).unwrap_or(u64::MAX);
    Answer {
        status,
        reason: String::new(),
        http: "HTTP/1.1".to_owned(),
        headers: headers
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect(),
        body_size: size(body.len()),
        body,
        is_body_cut: false,
        is_maybe_incomplete: false,
        timings: Timings {
            total: Duration::from_millis(84),
            ..Timings::default()
        },
        hops: Vec::new(),
        sent: Sent {
            method: order.method.clone(),
            url: order.url.clone(),
            headers: order.headers.clone(),
            body_size: size(sent_bytes),
        },
        remote: None,
        tls: None,
    }
}

impl FakeSender {
    pub fn new(
        respond: impl Fn(&SendOrder, &StopSwitch) -> Result<Answer, SendError> + Send + Sync + 'static,
    ) -> Self {
        Self {
            respond: Box::new(respond),
            sent: Mutex::default(),
        }
    }

    pub fn orders(&self) -> Vec<SendOrder> {
        let sent = lock(&self.sent);
        sent.iter().map(|(order, _)| order.clone()).collect()
    }

    pub fn cookie_headers(&self) -> Vec<Option<String>> {
        let sent = lock(&self.sent);
        let headers = sent.iter().map(|(_, cookie)| cookie.as_ref());
        headers
            .map(|cookie| Some(cookie?.expose().to_owned()))
            .collect()
    }
}

impl Sender for FakeSender {
    fn added_headers(&self, order: &SendOrder) -> Vec<AddedHeader> {
        let names: Vec<String> = order.headers.iter().map(|(name, _)| name.clone()).collect();
        let is_named = |names: &[String], wanted: &str| {
            names.iter().any(|name| name.eq_ignore_ascii_case(wanted))
        };
        let added = [
            ("Host", AddedValue::FoundWhenSent),
            ("User-Agent", AddedValue::Text("Pirap/fake".to_owned())),
            ("Accept", AddedValue::Text("*/*".to_owned())),
        ];
        let added = added.into_iter().map(|(name, value)| {
            let is_typed = is_named(&names, name);
            let is_off = is_named(&order.added_headers_off, name);
            AddedHeader {
                name,
                value,
                state: match (is_typed, is_off) {
                    (true, _) => AddedState::Replaced,
                    (false, true) => AddedState::TurnedOff,
                    (false, false) => AddedState::Sent,
                },
            }
        });
        added.collect()
    }

    fn send(&self, order: &SendOrder, stop: &StopSwitch) -> Result<Answer, SendError> {
        let jar = order.cookies.as_ref();
        let cookie = jar.and_then(|jar| jar.header_for(&order.url));
        lock(&self.sent).push((order.clone(), cookie));
        let answer = (self.respond)(order, stop)?;
        let set: Vec<String> = answer
            .headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("set-cookie"))
            .map(|(_, value)| value.clone())
            .collect();
        if let Some(jar) = jar {
            jar.take(&order.url, &set);
        }
        Ok(answer)
    }
}

type Waiting = dyn Fn(&StopSwitch) -> Result<Vec<(String, String)>, CallbackError> + Send + Sync;

pub struct FakeCallbacks {
    wait: Arc<Waiting>,
    listened: Mutex<Vec<Address>>,
    awaited: Mutex<Vec<String>>,
}

impl FakeCallbacks {
    pub fn new(
        wait: impl Fn(&StopSwitch) -> Result<Vec<(String, String)>, CallbackError>
        + Send
        + Sync
        + 'static,
    ) -> Self {
        Self {
            wait: Arc::new(wait),
            listened: Mutex::default(),
            awaited: Mutex::default(),
        }
    }

    pub fn listened(&self) -> Vec<Address> {
        lock(&self.listened).clone()
    }

    pub fn awaited_states(&self) -> Vec<String> {
        lock(&self.awaited).clone()
    }
}

struct FakeWait(Arc<Waiting>);

impl WaitingCallback for FakeWait {
    fn wait(self: Box<Self>, stop: &StopSwitch) -> Result<Vec<(String, String)>, CallbackError> {
        (self.0)(stop)
    }
}

impl CallbackListener for FakeCallbacks {
    fn listen(
        &self,
        callback: &Address,
        state: &str,
    ) -> Result<Box<dyn WaitingCallback>, CallbackError> {
        lock(&self.listened).push(callback.clone());
        lock(&self.awaited).push(state.to_owned());
        Ok(Box::new(FakeWait(self.wait.clone())))
    }
}

type Work = dyn Fn(&ScriptOrder, &dyn ScriptHost, &StopSwitch) -> ScriptOutcome + Send + Sync;

pub struct FakeScripts {
    work: Box<Work>,
    ran: Mutex<Vec<ScriptOrder>>,
}

impl Default for FakeScripts {
    fn default() -> Self {
        Self::new(|order, _, _| outcome_of(order))
    }
}

pub fn outcome_of(order: &ScriptOrder) -> ScriptOutcome {
    ScriptOutcome {
        request: order.request.clone(),
        changes: Vec::new(),
        tests: Vec::new(),
        next: None,
        skips_request: false,
        error: None,
        visual: None,
    }
}

impl FakeScripts {
    pub fn new(
        work: impl Fn(&ScriptOrder, &dyn ScriptHost, &StopSwitch) -> ScriptOutcome
        + Send
        + Sync
        + 'static,
    ) -> Self {
        Self {
            work: Box::new(work),
            ran: Mutex::default(),
        }
    }

    pub fn ran(&self) -> Vec<ScriptOrder> {
        lock(&self.ran).clone()
    }
}

impl ScriptRunner for FakeScripts {
    fn run(&self, order: &ScriptOrder, host: &dyn ScriptHost, stop: &StopSwitch) -> ScriptOutcome {
        lock(&self.ran).push(order.clone());
        (self.work)(order, host, stop)
    }
}

#[derive(Default)]
pub struct RecordingWatcher(Mutex<Vec<ScriptEvent>>);

impl RecordingWatcher {
    pub fn events(&self) -> Vec<ScriptEvent> {
        lock(&self.0).clone()
    }
}

impl ScriptWatcher for RecordingWatcher {
    fn saw(&self, _: &DocPath, event: &ScriptEvent) {
        lock(&self.0).push(event.clone());
    }
}

#[derive(Default)]
pub struct MemoryPackages {
    archives: Mutex<BTreeMap<PackageChecksum, Vec<u8>>>,
    refuses: Mutex<Option<AppStoreError>>,
}

impl MemoryPackages {
    pub fn kept(&self) -> usize {
        lock(&self.archives).len()
    }

    pub fn forget_all(&self) {
        lock(&self.archives).clear();
    }

    pub fn refuse(&self, error: Option<AppStoreError>) {
        *lock(&self.refuses) = error;
    }
}

impl PackageStore for MemoryPackages {
    fn find(&self, checksum: &PackageChecksum) -> Result<Option<Vec<u8>>, AppStoreError> {
        Ok(lock(&self.archives).get(checksum).cloned())
    }

    fn keep(&self, archive: &[u8]) -> Result<(), AppStoreError> {
        if let Some(error) = lock(&self.refuses).clone() {
            return Err(error);
        }
        lock(&self.archives).insert(PackageChecksum::of(archive), archive.to_vec());
        Ok(())
    }

    fn unpack(
        &self,
        archive: &[u8],
        most: u64,
        stop: &StopSwitch,
    ) -> Result<PackageFiles, UnpackError> {
        let files = BTreeMap::from([("index.js".to_owned(), archive.to_vec())]);
        let files = PackageFiles(files);
        if stop.is_stopped() {
            Err(UnpackError::Stopped)
        } else if archive.is_empty() {
            Err(UnpackError::Unreadable)
        } else if files.size() > most {
            Err(UnpackError::LargerThan(most))
        } else {
            Ok(files)
        }
    }
}

pub fn packages_in_memory() -> PackagePorts {
    PackagePorts {
        store: Arc::new(MemoryPackages::default()),
        registries: PackageRegistries::default(),
    }
}

pub fn send_ports() -> SendPorts {
    SendPorts {
        sender: Arc::new(FakeSender::default()),
        browser: Arc::new(RecordingBrowser::default()),
        callbacks: Arc::new(FakeCallbacks::new(|_| Ok(Vec::new()))),
        random: Arc::new(CountingBytes::default()),
        scripts: Arc::new(FakeScripts::default()),
        watcher: Arc::new(RecordingWatcher::default()),
        packages: packages_in_memory(),
    }
}

#[derive(Default)]
pub struct CountingBytes(AtomicU8);

impl Randomness for CountingBytes {
    fn bytes(&self) -> [u8; 32] {
        [self.0.fetch_add(1, Ordering::Relaxed); 32]
    }
}
