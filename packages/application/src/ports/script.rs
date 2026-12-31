use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use pirap_domain::Level;
use pirap_domain::request::Request;

use super::{Answer, CookieJar, StopSwitch};

#[derive(Debug, Clone)]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScriptMoment {
    BeforeRequest,
    AfterAnswer,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptLevel {
    pub level: Level,
    pub values: BTreeMap<String, String>,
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
}

impl Default for ScriptLimits {
    fn default() -> Self {
        Self {
            running: Duration::from_secs(10),
            waiting: Duration::from_secs(300),
            memory: 256 * 1024 * 1024,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ScriptOutcome {
    pub request: Request,
    pub changes: Vec<ValueChange>,
    pub tests: Vec<TestResult>,
    pub next: Option<NextRequest>,
    pub skips_request: bool,
    pub error: Option<ScriptError>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValueChange {
    pub level: Level,
    pub name: String,
    pub value: Option<String>,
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptLine {
    pub kind: LineKind,
    pub text: String,
    pub line: Option<u32>,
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
    #[error("the user stopped the script")]
    Stopped,
}

pub trait ScriptHost: Send + Sync {
    fn send(&self, request: &Request, stop: &StopSwitch) -> Result<Answer, String>;

    fn cookies(&self) -> Option<Arc<dyn CookieJar>>;

    fn print(&self, line: ScriptLine);
}

pub trait ScriptRunner: Send + Sync {
    fn run(&self, order: &ScriptOrder, host: &dyn ScriptHost, stop: &StopSwitch) -> ScriptOutcome;
}
