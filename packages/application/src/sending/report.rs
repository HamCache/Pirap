use std::fmt;

use pirap_domain::history::TestCount;

use crate::ports::{
    ConsoleLine, FinishedTest, ScriptError, ScriptMoment, ScriptPlace, TestVerdict, Visual,
    WrittenValue,
};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ScriptReport {
    pub tests: Vec<FinishedTest>,
    pub console: Vec<ConsoleLine>,
    pub lines_left_out: usize,
    pub written: Vec<WrittenValue>,
    pub problems: Vec<ScriptProblem>,
    pub visual: Option<DrawnByScript>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawnByScript {
    pub place: ScriptPlace,
    pub visual: Visual,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptProblem {
    pub place: ScriptPlace,
    pub error: ScriptError,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WhyStopped {
    Failed(ScriptError),
    SkippedTheRequest,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoppedByScript {
    pub place: ScriptPlace,
    pub why: WhyStopped,
    pub report: ScriptReport,
}

impl ScriptReport {
    pub fn count_of_tests(&self) -> Option<TestCount> {
        let mut count = TestCount { passed: 0, all: 0 };
        for test in &self.tests {
            match test.result.verdict {
                TestVerdict::Passed => {
                    count.passed += 1;
                    count.all += 1;
                }
                TestVerdict::Failed { .. } => count.all += 1,
                TestVerdict::Skipped => {}
            }
        }
        (count.all > 0).then_some(count)
    }
}

impl fmt::Display for StoppedByScript {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let moment = match self.place.moment {
            ScriptMoment::BeforeRequest => "Pre-request",
            ScriptMoment::AfterAnswer => "Post-response",
        };
        let title = &self.place.title;
        match &self.why {
            WhyStopped::SkippedTheRequest => {
                write!(f, "the {moment} script of {title} skipped the request")
            }
            WhyStopped::Failed(error) => {
                write!(f, "the {moment} script of {title} stopped")?;
                if let Some(line) = error.line {
                    write!(f, " at line {line}")?;
                }
                write!(f, ": {error}")
            }
        }
    }
}
