use std::fmt;

use pirap_domain::{DocPath, Level, RedactedText, Timestamp};

use super::{LineKind, PackageProgress, ScriptMoment, Sent, TestResult, Timings};

#[derive(Clone, PartialEq, Eq)]
pub struct Leg {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub timings: Timings,
    pub size: Option<u64>,
}

impl fmt::Debug for Leg {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names: Vec<&String> = self.headers.iter().map(|(name, _)| name).collect();
        f.debug_struct("Leg")
            .field("status", &self.status)
            .field("headers", &names)
            .field("timings", &self.timings)
            .field("size", &self.size)
            .finish()
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_output_names_the_headers_of_a_leg_and_hides_their_values() {
        let leg = Leg {
            status: 302,
            headers: vec![("Set-Cookie".to_owned(), "made-up-cookie".to_owned())],
            timings: Timings::default(),
            size: Some(7),
        };
        let shown = format!("{leg:?}");
        assert!(!shown.contains("made-up-cookie"), "{shown}");
        for told in ["302", "Set-Cookie", "timings", "size: Some(7)"] {
            assert!(shown.contains(told), "{told}: {shown}");
        }
    }
}
