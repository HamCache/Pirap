use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use pirap_domain::request::Request;
use pirap_domain::{Level, ScriptValue, SecretValue};
use serde::{Deserialize, Serialize};

use super::{
    Answer, CookieJar, LoadedPackages, PackageCall, PackageRefusal, StopSwitch, VaultCall,
    VaultRefusal, Visual,
};

const NO_PACKAGES_HERE: &str = "packages cannot be used here";

#[derive(Clone)]
pub struct ScriptOrder {
    pub name: String,
    pub source: String,
    pub moment: ScriptMoment,
    pub request: Request,
    pub answer: Option<Arc<Answer>>,
    pub levels_nearest_first: Vec<ScriptLevel>,
    pub info: ScriptInfo,
    pub limits: ScriptLimits,
}

impl fmt::Debug for ScriptOrder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ScriptOrder")
            .field("name", &self.name)
            .field("source_bytes", &self.source.len())
            .field("moment", &self.moment)
            .field("method", &self.request.method)
            .field("request", &self.request.name)
            .field(
                "answer_bytes",
                &self.answer.as_ref().map(|answer| answer.body.len()),
            )
            .field("levels_nearest_first", &self.levels_nearest_first)
            .field("limits", &self.limits)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScriptMoment {
    BeforeRequest,
    AfterAnswer,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ScriptLevel {
    pub level: Level,
    pub values: BTreeMap<String, ScriptValue>,
}

impl fmt::Debug for ScriptLevel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ScriptLevel")
            .field("level", &self.level)
            .field("names", &self.values.keys())
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ScriptInfo {
    pub request_id: String,
    pub request_name: String,
    pub environment_name: Option<String>,
    pub location: Vec<String>,
    pub iteration: u32,
    pub iterations: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScriptLimits {
    pub running: Duration,
    pub waiting: Duration,
    pub memory: usize,
    pub answer: usize,
}

impl Default for ScriptLimits {
    fn default() -> Self {
        Self {
            running: Duration::from_secs(10),
            waiting: Duration::from_secs(300),
            memory: 256 * 1024 * 1024,
            answer: 16 * 1024 * 1024,
        }
    }
}

#[derive(Clone, PartialEq)]
pub struct ScriptOutcome {
    pub request: Request,
    pub changes: Vec<ValueChange>,
    pub tests: Vec<TestResult>,
    pub next: Option<NextRequest>,
    pub skips_request: bool,
    pub error: Option<ScriptError>,
    pub visual: Option<Visual>,
}

impl fmt::Debug for ScriptOutcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ScriptOutcome")
            .field("method", &self.request.method)
            .field("request", &self.request.name)
            .field("changes", &self.changes)
            .field("tests", &self.tests.len())
            .field("skips_request", &self.skips_request)
            .field("error_line", &self.error.as_ref().map(|error| error.line))
            .field("visual", &self.visual)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct ValueChange {
    pub level: Level,
    pub name: String,
    pub value: Option<ScriptValue>,
}

impl fmt::Debug for ValueChange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ValueChange")
            .field("level", &self.level)
            .field("name", &self.name)
            .field("value", &self.value)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestResult {
    pub name: String,
    pub verdict: TestVerdict,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TestVerdict {
    Passed,
    Skipped,
    Failed { reason: String, line: Option<u32> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NextRequest {
    Named(String),
    End,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ScriptLine {
    pub kind: LineKind,
    pub text: String,
    pub line: Option<u32>,
}

impl fmt::Debug for ScriptLine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ScriptLine")
            .field("kind", &self.kind)
            .field("text_bytes", &self.text.len())
            .field("line", &self.line)
            .finish()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LineKind {
    Log,
    Info,
    Warn,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{fault}")]
pub struct ScriptError {
    pub fault: ScriptFault,
    pub line: Option<u32>,
    pub column: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ScriptFault {
    #[error("{0}")]
    Thrown(String),
    #[error("the script cannot be read: {0}")]
    Syntax(String),
    #[error("{0} is not supported")]
    NotSupported(String),
    #[error("the script ran for more than {0:?}")]
    RanTooLong(Duration),
    #[error("the script waited for more than {0:?}")]
    WaitedTooLong(Duration),
    #[error("the script used more than {0} bytes of memory")]
    TooMuchMemory(usize),
    #[error("the script may not use the vault")]
    VaultNotAllowed,
    #[error("{0}")]
    Package(Box<PackageRefusal>),
    #[error("the user stopped the script")]
    Stopped,
}

impl From<PackageRefusal> for ScriptFault {
    fn from(refusal: PackageRefusal) -> Self {
        if refusal == PackageRefusal::Stopped {
            Self::Stopped
        } else {
            Self::Package(Box::new(refusal))
        }
    }
}

pub trait SecretHider: Send + Sync {
    fn hide(&self, text: String) -> String;
}

pub trait ScriptHost: Send + Sync {
    fn send(
        &self,
        request: &Request,
        set_so_far: &[ValueChange],
        stop: &StopSwitch,
    ) -> Result<Answer, String>;

    fn cookies(&self) -> Option<Arc<dyn CookieJar>>;

    fn secrets(&self) -> Arc<dyn SecretHider>;

    fn use_the_vault(
        &self,
        call: &VaultCall,
        stop: &StopSwitch,
    ) -> Result<Option<SecretValue>, VaultRefusal>;

    fn package(
        &self,
        _call: &PackageCall,
        _stop: &StopSwitch,
    ) -> Result<LoadedPackages, PackageRefusal> {
        Err(PackageRefusal::Failed(NO_PACKAGES_HERE.to_owned()))
    }

    fn print(&self, line: ScriptLine);
}

pub trait ScriptRunner: Send + Sync {
    fn run(&self, order: &ScriptOrder, host: &dyn ScriptHost, stop: &StopSwitch) -> ScriptOutcome;
}

#[cfg(test)]
mod tests {
    use pirap_domain::request::{Body, RawLanguage};

    use super::*;
    use crate::ports::{Sent, Timings};

    const SECRET: &str = "made-up-secret";

    fn request() -> Request {
        Request {
            name: "Get order".to_owned(),
            url: format!("http://a.test/?key={SECRET}"),
            body: Body::raw(RawLanguage::default(), SECRET),
            ..Request::default()
        }
    }

    fn answer() -> Answer {
        Answer {
            status: 200,
            reason: "OK".to_owned(),
            http: "HTTP/1.1".to_owned(),
            headers: vec![("X-Key".to_owned(), SECRET.to_owned())],
            body: SECRET.as_bytes().to_vec(),
            body_size: SECRET.len() as u64,
            is_body_cut: false,
            is_maybe_incomplete: false,
            timings: Timings::default(),
            hops: Vec::new(),
            sent: Sent {
                method: "GET".to_owned(),
                url: SECRET.to_owned(),
                headers: Vec::new(),
                body_size: 0,
            },
            remote: None,
            tls: None,
        }
    }

    #[test]
    fn debug_shows_names_levels_and_sizes_but_never_a_value() {
        let order = ScriptOrder {
            name: "Shop".to_owned(),
            source: format!("pm.variables.set('key', '{SECRET}')"),
            moment: ScriptMoment::AfterAnswer,
            request: request(),
            answer: Some(Arc::new(answer())),
            levels_nearest_first: vec![ScriptLevel {
                level: Level::Environment,
                values: BTreeMap::from([("api_key".to_owned(), SECRET.into())]),
            }],
            info: ScriptInfo::default(),
            limits: ScriptLimits::default(),
        };
        let outcome = ScriptOutcome {
            request: request(),
            changes: vec![ValueChange {
                level: Level::Global,
                name: "token".to_owned(),
                value: Some(ScriptValue::Json(SECRET.to_owned())),
            }],
            tests: vec![TestResult {
                name: SECRET.to_owned(),
                verdict: TestVerdict::Passed,
            }],
            next: Some(NextRequest::Named(SECRET.to_owned())),
            skips_request: false,
            error: Some(ScriptError {
                fault: ScriptFault::Thrown(SECRET.to_owned()),
                line: Some(3),
                column: None,
            }),
            visual: None,
        };
        let line = ScriptLine {
            kind: LineKind::Warn,
            text: SECRET.to_owned(),
            line: Some(7),
        };
        let bytes = SECRET.len().to_string();
        for (shown, wanted) in [
            (
                format!("{order:?} {order:#?}"),
                vec!["Shop", "Get order", "GET", "Environment", "api_key", &bytes],
            ),
            (
                format!("{outcome:?} {outcome:#?}"),
                vec!["Get order", "GET", "Global", "token", &bytes, "Some(3)"],
            ),
            (format!("{line:?}"), vec!["Warn", &bytes, "Some(7)"]),
        ] {
            assert!(!shown.contains(SECRET), "{shown}");
            for part in wanted {
                assert!(shown.contains(part), "no {part} in {shown}");
            }
        }
    }
}
