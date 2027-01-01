use gpui_kit::{App, SharedString};
use pirap_domain::history::{HeaderLine, NotSentBecause, SendResult, TestCount};
use pirap_domain::{DocPath, Event, LoggedEvent, RedactedText};
use pirap_text::{Msg, digits, duration, size};

use super::{Described, Fact, Mood};
use crate::shared::document_name;

pub(super) struct SentRequest<'a> {
    pub document: &'a DocPath,
    pub environment: Option<&'a DocPath>,
    pub method: &'a RedactedText,
    pub url: &'a RedactedText,
    pub headers: &'a [HeaderLine<RedactedText>],
    pub body_bytes: u64,
    pub millis: u64,
    pub result: &'a SendResult<RedactedText>,
    pub tests: Option<TestCount>,
}

pub(super) struct Outcome {
    pub short: SharedString,
    pub long: SharedString,
    pub mood: Mood,
    pub facts: Vec<Fact>,
}

impl<'a> SentRequest<'a> {
    pub fn of(event: &'a LoggedEvent<RedactedText>) -> Option<Self> {
        let LoggedEvent::Known(Event::RequestSent {
            document,
            environment,
            method,
            url,
            headers,
            body_bytes,
            millis,
            result,
            tests,
        }) = event
        else {
            return None;
        };
        Some(Self {
            document,
            environment: environment.as_ref(),
            method,
            url,
            headers,
            body_bytes: *body_bytes,
            millis: *millis,
            result,
            tests: *tests,
        })
    }

    pub fn title(&self) -> Msg {
        let method = self.method.to_string();
        let name = document_name(self.document).to_string();
        if matches!(self.result, SendResult::NotSent { .. }) {
            Msg::HistoryRequestNotSent { method, name }
        } else {
            Msg::HistoryRequestSent { method, name }
        }
    }

    pub fn described(&self, cx: &App) -> Described {
        let was_sent = !matches!(self.result, SendResult::NotSent { .. });
        let title = self.title();
        let outcome = self.outcome(cx);
        let mut facts = vec![Fact {
            label: Msg::HistoryResult,
            value: outcome.long,
            mood: outcome.mood,
        }];
        facts.extend(outcome.facts);
        facts.extend(self.tests.map(|tests| {
            Fact {
                label: Msg::HistoryTests,
                value: Msg::HistoryTestsPassed {
                    passed: digits(tests.passed),
                    all: digits(tests.all),
                }
                .text(cx),
                mood: if tests.passed == tests.all {
                    Mood::Good
                } else {
                    Mood::Bad
                },
            }
        }));
        facts.push(Fact::written(Msg::HistoryUrl, self.url));
        let is_authorization = |header: &&HeaderLine<RedactedText>| {
            header.name.as_str().eq_ignore_ascii_case("authorization")
        };
        let authorization = self.headers.iter().find(is_authorization);
        facts.extend(
            authorization.map(|header| Fact::written(Msg::HistoryAuthorization, &header.value)),
        );
        facts.extend(self.environment.map(|environment| Fact {
            label: Msg::RailEnvironment,
            value: document_name(environment),
            mood: Mood::Plain,
        }));
        Described {
            from: Some(outcome.short),
            to: was_sent.then(|| duration(self.millis).into()),
            facts,
            ..Described::plain(title)
        }
    }

    pub fn outcome(&self, cx: &App) -> Outcome {
        let time = duration(self.millis);
        match self.result {
            SendResult::Answered {
                status,
                reason,
                body_bytes,
                ..
            } => {
                let reason = reason.as_str();
                let short = format!("{status} {reason}").trim_end().to_owned();
                let long = Msg::HistoryAnsweredIn {
                    outcome: short.clone(),
                    time,
                };
                let sizes = Msg::HistorySizes {
                    sent: size(self.body_bytes),
                    received: size(*body_bytes),
                };
                Outcome {
                    short: short.into(),
                    long: long.text(cx),
                    mood: mood_of(*status),
                    facts: vec![Fact {
                        label: Msg::HistorySize,
                        value: sizes.text(cx),
                        mood: Mood::Plain,
                    }],
                }
            }
            SendResult::Stopped => Outcome {
                short: Msg::HistoryStopped.text(cx),
                long: Msg::HistoryStoppedAfter { time }.text(cx),
                mood: Mood::Plain,
                facts: Vec::new(),
            },
            SendResult::Failed { error } => Outcome {
                short: Msg::HistoryFailed.text(cx),
                long: Msg::HistoryFailedAfter { time }.text(cx),
                mood: Mood::Bad,
                facts: vec![Fact::written(Msg::HistoryError, error)],
            },
            SendResult::NotSent { because } => not_sent(because, cx),
        }
    }
}

fn mood_of(status: u16) -> Mood {
    if status < 400 { Mood::Good } else { Mood::Bad }
}

fn not_sent(because: &NotSentBecause<RedactedText>, cx: &App) -> Outcome {
    let (said, mood, facts) = match because {
        NotSentBecause::NobodyAgreed { hosts } => {
            let hosts: Vec<&str> = hosts.iter().map(RedactedText::as_str).collect();
            let hosts = Fact {
                label: Msg::HistoryHosts,
                value: hosts.join(", ").into(),
                mood: Mood::Written,
            };
            (Msg::HistoryNotAllowed, Mood::Plain, vec![hosts])
        }
        NotSentBecause::ScriptFailed {
            script,
            line,
            error,
        } => {
            let said = line.map_or(Msg::HistoryScriptStopped, |line| {
                Msg::HistoryScriptStoppedAt { line: digits(line) }
            });
            let facts = vec![
                Fact::written(Msg::HistoryScript, script),
                Fact::written(Msg::HistoryError, error),
            ];
            (said, Mood::Bad, facts)
        }
        NotSentBecause::ScriptSkippedIt { script } => (
            Msg::HistoryScriptSkipped,
            Mood::Plain,
            vec![Fact::written(Msg::HistoryScript, script)],
        ),
    };
    let said = said.text(cx);
    Outcome {
        short: said.clone(),
        long: said,
        mood,
        facts,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_status_from_400_up_is_a_bad_result() {
        let moods = [200, 304, 399, 400, 503].map(mood_of);
        let [good, bad] = [Mood::Good, Mood::Bad];
        assert_eq!(moods, [good, good, good, bad, bad]);
    }
}
