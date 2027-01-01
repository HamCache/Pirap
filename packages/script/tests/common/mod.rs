#![allow(dead_code)]

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::thread;
use std::time::{Duration, Instant};

use pirap_application::ports::{
    Answer, CookieJar, LoadedPackages, PackageCall, PackageRefusal, ScriptHost, ScriptInfo,
    ScriptLevel, ScriptLimits, ScriptLine, ScriptMoment, ScriptOrder, ScriptOutcome, ScriptRunner,
    SecretHider, Sent, StopSwitch, Timings, ValueChange, VaultCall, VaultRefusal,
};
use pirap_domain::request::Request;
use pirap_domain::{Level, SecretValue};
use pirap_script::QuickJs;

pub const TIME_ON_A_SLOW_COMPUTER: Duration = Duration::from_secs(120);
pub const TIME_FOR_EARLIER_SCRIPTS_TO_END: Duration = Duration::from_secs(120);

static ROOM: RwLock<()> = RwLock::new(());

pub type Respond = Box<dyn Fn(&Request, &StopSwitch) -> Result<Answer, String> + Send + Sync>;

pub type UseTheVault =
    Box<dyn Fn(&VaultCall, &StopSwitch) -> Result<Option<SecretValue>, VaultRefusal> + Send + Sync>;

pub type UseAPackage =
    Box<dyn Fn(&PackageCall, &StopSwitch) -> Result<LoadedPackages, PackageRefusal> + Send + Sync>;

#[derive(Debug, Clone, Default)]
pub struct Secrets(pub Vec<String>);

impl SecretHider for Secrets {
    fn hide(&self, text: String) -> String {
        self.0
            .iter()
            .fold(text, |text, secret| text.replace(secret, "***"))
    }
}

pub struct Host {
    pub secrets: Secrets,
    pub respond: Respond,
    pub vault: UseTheVault,
    pub packages: UseAPackage,
    pub jar: Option<Arc<Jar>>,
    pub printed: Arc<Mutex<Vec<ScriptLine>>>,
    pub set_before_each_send: Mutex<Vec<Vec<ValueChange>>>,
}

impl Host {
    pub fn new(
        respond: impl Fn(&Request, &StopSwitch) -> Result<Answer, String> + Send + Sync + 'static,
    ) -> Self {
        Self {
            secrets: Secrets::default(),
            respond: Box::new(respond),
            vault: Box::new(|_, _| Err(VaultRefusal::NotAllowed)),
            packages: Box::new(|_, _| Err(PackageRefusal::Failed("no packages here".to_owned()))),
            jar: None,
            printed: Arc::default(),
            set_before_each_send: Mutex::default(),
        }
    }

    pub fn silent() -> Self {
        Self::new(|_, _| Err("nothing answers here".to_owned()))
    }

    pub fn lines(&self) -> Vec<String> {
        let printed = self.printed.lock().unwrap();
        printed.iter().map(|line| line.text.clone()).collect()
    }
}

impl ScriptHost for Host {
    fn send(
        &self,
        request: &Request,
        set_so_far: &[ValueChange],
        stop: &StopSwitch,
    ) -> Result<Answer, String> {
        self.set_before_each_send
            .lock()
            .unwrap()
            .push(set_so_far.to_vec());
        (self.respond)(request, stop)
    }

    fn cookies(&self) -> Option<Arc<dyn CookieJar>> {
        self.jar.clone().map(|jar| jar as Arc<dyn CookieJar>)
    }

    fn secrets(&self) -> Arc<dyn SecretHider> {
        Arc::new(self.secrets.clone())
    }

    fn use_the_vault(
        &self,
        call: &VaultCall,
        stop: &StopSwitch,
    ) -> Result<Option<SecretValue>, VaultRefusal> {
        (self.vault)(call, stop)
    }

    fn package(
        &self,
        call: &PackageCall,
        stop: &StopSwitch,
    ) -> Result<LoadedPackages, PackageRefusal> {
        (self.packages)(call, stop)
    }

    fn print(&self, line: ScriptLine) {
        self.printed.lock().unwrap().push(line);
    }
}

#[derive(Debug, Default)]
pub struct Jar(Mutex<Vec<(String, String, String)>>);

impl CookieJar for Jar {
    fn header_for(&self, url: &str) -> Option<SecretValue> {
        let (_, target) = url.split_once("://")?;
        let path = target.find('/').map_or("/", |at| &target[at..]);
        let held = self.0.lock().unwrap();
        let pairs: Vec<String> = held
            .iter()
            .filter(|(_, _, scope)| path.starts_with(scope.as_str()))
            .map(|(name, value, _)| format!("{name}={value}"))
            .collect();
        (!pairs.is_empty()).then(|| SecretValue::new(pairs.join("; ")))
    }

    fn take(&self, _url: &str, set_cookie: &[String]) {
        let mut held = self.0.lock().unwrap();
        for line in set_cookie {
            let mut parts = line.split(';').map(str::trim);
            let (name, value) = parts.next().unwrap().split_once('=').unwrap();
            let attributes: Vec<&str> = parts.collect();
            if attributes.iter().any(|each| each.starts_with("Domain=")) {
                continue;
            }
            let path = attributes
                .iter()
                .find_map(|each| each.strip_prefix("Path="))
                .unwrap_or("/");
            held.retain(|(known, _, scope)| known != name || scope != path);
            if !attributes.contains(&"Max-Age=0") {
                held.push((name.to_owned(), value.to_owned(), path.to_owned()));
            }
        }
    }
}

pub fn answer(status: u16, reason: &str, headers: &[(&str, &str)], body: &str) -> Answer {
    Answer {
        status,
        reason: reason.to_owned(),
        http: "HTTP/1.1".to_owned(),
        headers: headers
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect(),
        body: body.as_bytes().to_vec(),
        body_size: body.len() as u64,
        is_body_cut: false,
        is_maybe_incomplete: false,
        timings: Timings {
            total: Duration::from_millis(12),
            ..Timings::default()
        },
        hops: Vec::new(),
        sent: Sent {
            method: "GET".to_owned(),
            url: "http://api.test/order".to_owned(),
            headers: Vec::new(),
            body_size: 0,
        },
        remote: None,
        tls: None,
    }
}

pub fn json_answer(body: &str) -> Answer {
    answer(200, "OK", &[("Content-Type", "application/json")], body)
}

pub fn level(level: Level, values: &[(&str, &str)]) -> ScriptLevel {
    ScriptLevel {
        level,
        values: values
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).into()))
            .collect::<BTreeMap<_, _>>(),
    }
}

pub fn order(source: &str) -> ScriptOrder {
    ScriptOrder {
        name: "Get order".to_owned(),
        source: source.to_owned(),
        moment: ScriptMoment::BeforeRequest,
        request: Request {
            url: "http://api.test/order".to_owned(),
            ..Request::default()
        },
        answer: None,
        levels_nearest_first: Vec::new(),
        info: ScriptInfo {
            request_id: "request-1".to_owned(),
            request_name: "Get order".to_owned(),
            environment_name: Some("dev".to_owned()),
            location: ["Shop", "Orders", "Get order"].map(str::to_owned).to_vec(),
            iteration: 0,
            iterations: 1,
        },
        limits: ScriptLimits {
            running: TIME_ON_A_SLOW_COMPUTER,
            ..ScriptLimits::default()
        },
    }
}

pub fn after(source: &str, answer: Answer) -> ScriptOrder {
    ScriptOrder {
        moment: ScriptMoment::AfterAnswer,
        answer: Some(Arc::new(answer)),
        ..order(source)
    }
}

pub fn run(order: &ScriptOrder, host: &Host) -> ScriptOutcome {
    run_in_turn(order, host, &StopSwitch::default()).0
}

pub fn run_in_turn(
    order: &ScriptOrder,
    host: &Host,
    stop: &StopSwitch,
) -> (ScriptOutcome, Duration) {
    once_there_is_room(|| {
        let _beside_others = ROOM.read().unwrap_or_else(PoisonError::into_inner);
        timed(order, host, stop)
    })
}

pub fn run_alone<T>(go: impl FnOnce() -> T) -> T {
    let _alone = ROOM.write().unwrap_or_else(PoisonError::into_inner);
    go()
}

pub fn once_there_is_room(
    mut go: impl FnMut() -> (ScriptOutcome, Duration),
) -> (ScriptOutcome, Duration) {
    let deadline = Instant::now() + TIME_FOR_EARLIER_SCRIPTS_TO_END;
    loop {
        let (outcome, took) = go();
        let is_refused = outcome.error.as_ref().is_some_and(|error| {
            error
                .to_string()
                .contains("earlier scripts that do not end")
        });
        if !is_refused || Instant::now() > deadline {
            return (outcome, took);
        }
        thread::sleep(Duration::from_millis(10));
    }
}

pub fn timed(order: &ScriptOrder, host: &Host, stop: &StopSwitch) -> (ScriptOutcome, Duration) {
    let start = Instant::now();
    let outcome = QuickJs.run(order, host, stop);
    (outcome, start.elapsed())
}

pub fn files(folder: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join(folder)
}
