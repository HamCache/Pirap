use pirap_domain::{DocPath, Level, RedactedText, Timestamp};

use super::{LineKind, ScriptMoment, TestResult};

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
}

pub trait ScriptWatcher: Send + Sync {
    fn saw(&self, request: &DocPath, event: &ScriptEvent);
}
