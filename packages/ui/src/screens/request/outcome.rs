use std::rc::Rc;
use std::time::Instant;

use pirap_application::session::SchemaProblem;
use pirap_application::{SendProblem, SentAnswer};

#[derive(Debug, Clone)]
pub struct Got(Rc<SentAnswer>);

impl Got {
    pub fn new(answer: SentAnswer) -> Self {
        Self(Rc::new(answer))
    }
}

impl std::ops::Deref for Got {
    type Target = SentAnswer;

    fn deref(&self) -> &SentAnswer {
        &self.0
    }
}

impl PartialEq for Got {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub enum Reply {
    #[default]
    NotSent,
    Sending {
        since: Instant,
    },
    Answered(Got),
    Stopped,
    StoppedBeforeSending,
    Failed(SendProblem),
    NoSchema(SchemaProblem),
}

impl Reply {
    pub fn is_sending(&self) -> bool {
        matches!(self, Self::Sending { .. })
    }
}
