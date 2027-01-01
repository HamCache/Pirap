use pirap_domain::{DocPath, Level, RedactedText, Timestamp};

use super::{LineKind, PackageProgress, ScriptMoment, Sent, TestResult, Timings};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Leg {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub timings: Timings,
    pub size: Option<u64>,
}

pub trait TripWatch: Send + Sync {
    fn leaves(&self, sent: &Sent);

    fn arrived(&self, leg: Leg);
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptPlace {
    pub document: DocPath,
    pub title: String,
    pub moment: ScriptMoment,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsoleLine {
    pub at: Timestamp,
    pub place: ScriptPlace,
    pub kind: LineKind,
    pub text: RedactedText,
    pub line: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FinishedTest {
    pub place: ScriptPlace,
    pub result: TestResult,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeptIn {
    ThisSend,
    LocalFile(DocPath),
    SecretFile(DocPath),
    Removed,
    Nowhere,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrittenValue {
    pub place: ScriptPlace,
    pub name: RedactedText,
    pub level: Level,
    pub kept_in: KeptIn,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScriptEvent {
    Printed(ConsoleLine),
    Tested(FinishedTest),
    Wrote(WrittenValue),
    Downloading(PackageProgress),
}

pub trait ScriptWatcher: Send + Sync {
    fn saw(&self, request: &DocPath, event: &ScriptEvent);

    fn has_downloaded(&self, _request: &DocPath) {}

    fn is_sending(&self, _request: &DocPath) {}
}
