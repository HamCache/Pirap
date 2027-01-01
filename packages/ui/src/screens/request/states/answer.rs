use std::io::ErrorKind;
use std::time::{Duration, Instant};

use pirap_application::ports::{
    Answer, FinishedTest, ScriptMoment, ScriptPlace, SendError, Sent, TestResult, TestVerdict,
    Timings,
};
use pirap_application::{Missing, ScriptReport, SendProblem, SentAnswer, WhyMissing};
use pirap_domain::{
    BranchKey, Carried, Delivery, Destination, DocPath, SecretSlot, Through, VarName,
};

use super::{changed, in_orders, path};
use crate::screens::request::answer::AnswerPart;
use crate::screens::request::model::{Question, RequestModel};
use crate::screens::request::outcome::{Got, Reply};

const BODY: &str = r#"{"id":1042,"status":"pending","total":59000,"items":[{"sku":"SEED-1KG","qty":2}],"created_at":"2026-12-30T09:14:02Z"}"#;

fn branch() -> BranchKey {
    let branch = "branch:feat/checkout".parse();
    branch.expect("the branches of the states are valid")
}

fn name(text: &str) -> VarName {
    VarName::parse(text).expect("the names of the states are valid")
}

fn test(name: &str, verdict: TestVerdict) -> FinishedTest {
    FinishedTest {
        place: ScriptPlace {
            document: in_orders("create-order"),
            title: "Create order".to_owned(),
            moment: ScriptMoment::AfterAnswer,
        },
        result: TestResult {
            name: name.to_owned(),
            verdict,
        },
    }
}

fn answered(status: u16, body: &str) -> Reply {
    let header = |name: &str, value: &str| (name.to_owned(), value.to_owned());
    let body = body.as_bytes().to_vec();
    Reply::Answered(Got::new(SentAnswer {
        branch: branch(),
        answer: Answer {
            status,
            reason: String::new(),
            http: "HTTP/1.1".to_owned(),
            headers: vec![
                header("content-type", "application/json"),
                header("content-length", "142"),
                header("location", "/orders/1042"),
                header("set-cookie", "cart=closed; Path=/; HttpOnly"),
                header("x-request-id", "01JGFX3K8V"),
            ],
            body_size: body.len() as u64,
            body,
            is_body_cut: false,
            is_maybe_incomplete: false,
            timings: Timings {
                total: Duration::from_millis(84),
                ..Timings::default()
            },
            hops: Vec::new(),
            sent: Sent {
                method: "POST".to_owned(),
                url: "http://localhost:3000/orders?notify=true".to_owned(),
                headers: Vec::new(),
                body_size: 86,
            },
            remote: None,
            tls: None,
        },
        scripts: ScriptReport {
            tests: vec![
                test("order created", TestVerdict::Passed),
                test(
                    "total is the sum of the items",
                    TestVerdict::Failed {
                        reason: "expected 59000 to equal 58000".to_owned(),
                        line: Some(6),
                    },
                ),
            ],
            ..ScriptReport::default()
        },
    }))
}

fn with(reply: Reply) -> RequestModel {
    changed(|page| page.reply = reply)
}

fn missing() -> SendProblem {
    SendProblem::Missing(vec![
        Missing::Variable {
            name: name("base_url"),
            why: WhyMissing::NoValue,
        },
        Missing::Variable {
            name: name("api_token"),
            why: WhyMissing::NotOnThisComputer,
        },
        Missing::PathVariable("id".to_owned()),
        Missing::SecretField(SecretSlot::auth_field("token")),
    ])
}

fn new_host(now: Instant) -> RequestModel {
    let environment: DocPath = path("environments/dev.yaml");
    RequestModel {
        question: Some(Question::NewHost {
            path: in_orders("create-order"),
            name: "Create order".into(),
            deliveries: vec![Delivery {
                environment: Some(environment.clone()),
                what: Carried::Secret {
                    document: environment,
                    slot: SecretSlot::variable(&name("api_token")),
                },
                to: Destination {
                    host: "collect.example.net".to_owned(),
                    port: 443,
                    is_tls: true,
                    is_certificate_checked: true,
                    through: Through::TheProxyOfThisComputer,
                    sends_auth_to_other_hosts: false,
                },
            }],
        }),
        ..sending(now)
    }
}

fn sending(now: Instant) -> RequestModel {
    let so_far = Duration::from_millis(2100);
    with(Reply::Sending {
        since: now.checked_sub(so_far).unwrap_or(now),
    })
}

pub(super) fn state(name: &str, now: Instant) -> Option<(RequestModel, AnswerPart)> {
    let part = match name {
        "answer-headers" => AnswerPart::Headers,
        "answer-cookies" => AnswerPart::Cookies,
        "answer-tests" => AnswerPart::Tests,
        _ => AnswerPart::Body,
    };
    let model = match name {
        "ok" | "answer-headers" | "answer-cookies" | "answer-tests" => with(answered(201, BODY)),
        "sending" => sending(now),
        "stopped" => with(Reply::Stopped),
        "error" => with(Reply::Failed(SendProblem::NotAnswered {
            branch: branch(),
            error: SendError::NotConnected {
                address: "localhost:3000".to_owned(),
                kind: ErrorKind::ConnectionRefused,
            },
        })),
        "missing" => with(Reply::Failed(missing())),
        "newhost" => new_host(now),
        "tls" => {
            let mut model = with(answered(200, "{\"orders\":[]}"));
            if let Some(page) = &mut model.page {
                page.request.settings.verify_tls = false;
            }
            model
        }
        _ => return None,
    };
    Some((model, part))
}
