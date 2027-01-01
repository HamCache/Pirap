mod as_sent;
mod certificate_rows;
mod credentials;
mod fill;
mod load;
mod order;
mod report;
mod sketch;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use pirap_domain::request::{AuthError, ProxyChoice};
use pirap_domain::{
    AddressError, AuthData, BranchKey, ContentHash, Delivery, DocKind, DocPath, Document, Group,
    Head, LocalMap, LocalValue, RunValue, ScriptValue, Scripts, SecretMap, SecretSlot, SecretValue,
    VarName, Variable, secret_set_by_a_script,
};

pub(crate) use as_sent::{as_sent, graphql_as_sent};
pub(crate) use certificate_rows::{FilesHere, RowCertificate};
pub(crate) use credentials::{Login, with_token};
pub(crate) use fill::{Around, ValuesOfScripts, names_with_a_value};
pub(crate) use load::Load;
pub(crate) use order::{
    Prepared, PreparedLogin, deliveries_to, deliveries_to_the_browser, host_of, is_safe_route,
    last_of_each_name, lower, names_of, prepare, prepare_login, stays_with_its_server, usable,
};
pub(crate) use sketch::Sketch;

pub use report::{DrawnByScript, ScriptProblem, ScriptReport, StoppedByScript, WhyStopped};

use crate::ports::{
    Answer, BrowserError, BrowserOpener, CallbackError, CallbackListener, ExternalFileError,
    PackagePorts, Randomness, ScriptRunner, ScriptWatcher, SendError, Sender,
};
use crate::session::SessionError;
use crate::variables::Sheet;

#[derive(Clone)]
pub struct SendPorts {
    pub sender: Arc<dyn Sender>,
    pub browser: Arc<dyn BrowserOpener>,
    pub callbacks: Arc<dyn CallbackListener>,
    pub random: Arc<dyn Randomness>,
    pub scripts: Arc<dyn ScriptRunner>,
    pub watcher: Arc<dyn ScriptWatcher>,
    pub packages: PackagePorts,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SentAnswer {
    pub branch: BranchKey,
    pub answer: Answer,
    pub scripts: ScriptReport,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum WhyMissing {
    NoValue,
    NotOnThisComputer,
    RefersToItself,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Missing {
    Variable { name: VarName, why: WhyMissing },
    PathVariable(String),
    SecretField(SecretSlot),
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SendProblem {
    #[error(transparent)]
    Session(#[from] SessionError),
    #[error("{0} is not a request")]
    NotARequest(DocPath),
    #[error("some values are missing: {0:?}")]
    Missing(Vec<Missing>),
    #[error(transparent)]
    BadUrl(#[from] AddressError),
    #[error("the proxy has no usable address")]
    BadProxy,
    #[error(transparent)]
    BadAuth(#[from] AuthError),
    #[error("the variables fill each other until the request is too large")]
    ValuesGrowTooLarge,
    #[error("the variables of GraphQL are not a JSON object")]
    BadGraphQlVariables,
    #[error("nobody chose {1:?} on this computer")]
    FileNotChosen(FileUse, PathBuf),
    #[error(transparent)]
    ExternalFile(#[from] ExternalFileError),
    #[error("the files of the client certificate for {host} are not on this computer")]
    NoCertificateFiles { collection: DocPath, host: String },
    #[error(transparent)]
    Login(#[from] LoginProblem),
    #[error("nobody agreed to send private values to {:?}", hosts_of(.0))]
    NotAgreed(Vec<Delivery>),
    #[error("the answers of pm.sendRequest are larger than {0} bytes together")]
    AnswersTooLarge(usize),
    #[error("{0}")]
    ScriptStopped(Box<StoppedByScript>),
    #[error("{error}")]
    NotAnswered { branch: BranchKey, error: SendError },
}

pub(crate) fn hosts_of(deliveries: &[Delivery]) -> BTreeSet<String> {
    let hosts = deliveries.iter();
    hosts
        .map(|delivery| format!("{}:{}", delivery.to.host, delivery.to.port))
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LoginProblem {
    #[error("this request asks for no token")]
    NoLogin,
    #[error("there is no token yet")]
    NeedsToken,
    #[error("the token is over")]
    TokenIsOver,
    #[error("the login has no {0}")]
    NotFilled(&'static str),
    #[error("the callback URL is not an address on this computer")]
    BadCallback,
    #[error("the address of the login cannot be used")]
    BadAddress(#[source] AddressError),
    #[error("the login was stopped")]
    Stopped,
    #[error(transparent)]
    Browser(#[from] BrowserError),
    #[error(transparent)]
    Callback(CallbackError),
    #[error("the answer of the browser belongs to another login")]
    WrongState,
    #[error("the login server refused: {error} {description}")]
    Refused { error: String, description: String },
    #[error("the login server answered {status} without a token")]
    NoToken { status: u16 },
    #[error("the discovery document cannot be used")]
    BadDiscovery,
    #[error("the login server says it is another one")]
    WrongIssuer,
    #[error("the ID token is not for this login")]
    WrongIdToken,
    #[error(transparent)]
    NotAnswered(SendError),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FileUse {
    Body,
    Certificate,
}

impl FileUse {
    pub(crate) fn key(self, real: &Path) -> ContentHash {
        let purpose = match self {
            Self::Body => "body",
            Self::Certificate => "certificate",
        };
        let text = serde_json::json!([purpose, real.to_string_lossy()]);
        ContentHash::of(text.to_string().as_bytes())
    }
}

#[derive(Clone)]
pub(crate) struct Level {
    pub path: DocPath,
    pub title: String,
    pub scripts: Scripts,
    pub variables: Vec<Variable>,
    pub locals: LocalMap,
    pub secrets: SecretMap,
    pub auth: Option<AuthData>,
    pub group: Group,
    pub fields: SecretMap,
    pub token: SecretMap,
}

impl Level {
    pub fn of(path: &DocPath, sheet: Sheet<'_>) -> Self {
        let mut secrets = sheet.secrets_in_use();
        secrets.extend(sheet.secrets_from_scripts_in_use());
        Self {
            path: path.clone(),
            title: sheet.document.title(path).to_owned(),
            scripts: sheet.document.scripts().cloned().unwrap_or_default(),
            variables: sheet.document.variables().to_vec(),
            locals: sheet.locals_in_use(),
            secrets,
            auth: sheet.document.auth().cloned(),
            group: sheet.document.group().cloned().unwrap_or_default(),
            fields: sheet.field_secrets_in_use(),
            token: sheet.token(),
        }
    }
}

impl Level {
    pub fn empty(path: DocPath) -> Self {
        Self {
            title: path.file_stem().to_owned(),
            path,
            scripts: Scripts::default(),
            variables: Vec::new(),
            locals: LocalMap::new(),
            secrets: SecretMap::new(),
            auth: None,
            group: Group::default(),
            fields: SecretMap::new(),
            token: SecretMap::new(),
        }
    }

    pub fn set_by_a_script(&self, name: &VarName) -> Option<ScriptValue> {
        let secret = secret_script_value(&self.secrets, name);
        secret.or_else(|| self.locals.get(name).map(|local| local.value.clone()))
    }

    pub fn set_plain(&mut self, name: &VarName, value: LocalValue) {
        self.forget_what_a_script_set(name);
        self.locals.insert(name.clone(), value);
    }

    pub fn set_secret(&mut self, name: &VarName, value: &ScriptValue) {
        self.forget_what_a_script_set(name);
        let slot = SecretSlot::for_a_script_value(name, value);
        self.secrets.insert(slot, SecretValue::new(value.text()));
    }

    fn forget_what_a_script_set(&mut self, name: &VarName) {
        for slot in SecretSlot::all_set_by_a_script(name) {
            self.secrets.remove(&slot);
        }
        self.locals.remove(name);
    }

    pub fn forget(&mut self, name: &VarName) {
        self.forget_what_a_script_set(name);
        self.variables.retain(|variable| variable.name != *name);
    }
}

pub(crate) fn secret_script_value(secrets: &SecretMap, name: &VarName) -> Option<ScriptValue> {
    let (slot, value) = secret_set_by_a_script(secrets, name)?;
    let text = value.expose().to_owned();
    Some(if slot.is_json() {
        ScriptValue::Json(text)
    } else {
        ScriptValue::Text(text)
    })
}

#[derive(Clone)]
pub(crate) struct OnScreen {
    pub moves_seen: usize,
    pub head: Head,
    pub document: Document,
    pub own: Level,
    pub environment: Option<Level>,
    pub groups: Vec<Level>,
    pub globals: Option<Level>,
    pub run: BTreeMap<VarName, RunValue>,
}

impl OnScreen {
    pub fn holder_of_the_scripts(&self) -> &DocPath {
        let collection = self.collection().map(|level| &level.path);
        collection.unwrap_or(&self.own.path)
    }

    pub fn collection(&self) -> Option<&Level> {
        let mut groups = self.groups.iter();
        groups.find(|level| level.path.kind() == DocKind::Collection)
    }

    pub fn auth(&self) -> Option<(&Level, &AuthData)> {
        let mut levels = std::iter::once(&self.own).chain(&self.groups);
        levels.find_map(|level| Some((level, level.auth.as_ref()?)))
    }

    pub fn proxy<'a>(&'a self, of_the_request: &'a ProxyChoice) -> (&'a Level, &'a ProxyChoice) {
        let groups = self.groups.iter().map(|level| (level, &level.group.proxy));
        let mut levels = std::iter::once((&self.own, of_the_request)).chain(groups);
        let chosen = levels.find(|(_, proxy)| !proxy.is_inherited());
        chosen.unwrap_or((&self.own, &ProxyChoice::System))
    }
}
