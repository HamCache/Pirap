use std::io::ErrorKind;
use std::time::{Duration, Instant};

use pirap_application::ports::{
    Answer, FinishedTest, ScriptMoment, ScriptPlace, SendError, Sent, TestResult, TestVerdict,
    Timings, VaultAction, VaultQuestion,
};
use pirap_application::ports::{ScriptError, ScriptFault};
use pirap_application::{
    Missing, ScriptProblem, ScriptReport, SendProblem, SentAnswer, StoppedByScript, WhyMissing,
    WhyStopped,
};
use pirap_domain::{
    BranchKey, Carried, Delivery, Destination, Redactor, SecretSlot, Speaks, Through, VarName,
};

use super::{changed, in_orders, path};
use crate::screens::request::answer::AnswerPart;
use crate::screens::request::model::{Home, Leaving, Part, Question, RequestModel, Source};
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

pub(super) fn answered(status: u16, body: &str) -> Reply {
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

fn of_a_kind(content_type: &str, body: Vec<u8>) -> RequestModel {
    let Reply::Answered(got) = answered(200, "") else {
        return with(Reply::NotSent);
    };
    let mut sent = (*got).clone();
    sent.answer.headers = vec![("content-type".to_owned(), content_type.to_owned())];
    sent.answer.body_size = body.len() as u64;
    sent.answer.body = body;
    sent.scripts = ScriptReport::default();
    with(Reply::Answered(Got::new(sent)))
}

fn long_list(bytes: usize) -> Vec<u8> {
    let row = "{\"sku\":\"SEED-1KG\",\"qty\":2},";
    let rows = row.repeat(bytes / row.len() + 1);
    format!("[{}]", rows.trim_end_matches(',')).into_bytes()
}

const PICTURE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="160" height="120"><rect width="160" height="120" rx="12" fill="#3b82f6"/><circle cx="80" cy="60" r="34" fill="#fff"/></svg>"##;

const NOTES: &str =
    "# Order 1042\n\nPaid in **THB**. Ships on `2027-01-04`.\n\n- SEED-1KG x 2\n- SOIL-5L x 1\n";

fn passed_only(reply: Reply) -> Reply {
    let Reply::Answered(got) = reply else {
        return reply;
    };
    let mut sent = (*got).clone();
    sent.scripts.tests.truncate(1);
    Reply::Answered(Got::new(sent))
}

pub(super) fn with(reply: Reply) -> RequestModel {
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

fn to(host: &str) -> Destination {
    Destination {
        host: host.to_owned(),
        port: 443,
        is_tls: true,
        speaks: Speaks::Http,
        is_certificate_checked: true,
        through: Through::TheProxyOfThisComputer,
        sends_auth_to_other_hosts: false,
    }
}

fn of_dev() -> Source {
    Source::Document {
        part: None,
        home: Home::Environment("dev".to_owned()),
    }
}

fn of_a_secret(now: Instant) -> RequestModel {
    let secret = Carried::Secret {
        document: path("environments/dev.yaml"),
        slot: SecretSlot::variable(&name("api_token")),
    };
    new_host(
        now,
        vec![(secret, Some(of_dev()))],
        to("collect.example.net"),
    )
}

fn of_a_script(now: Instant) -> RequestModel {
    let script = Carried::Script {
        document: path("collections/orders/collection.yaml"),
    };
    new_host(now, vec![(script, None)], to("xn--bcher-kva.test"))
}

fn of_cookies(now: Instant) -> RequestModel {
    let unsafe_route = Destination {
        is_certificate_checked: false,
        through: Through::Proxy {
            server: "http://xn--bcher-kva.example:3128".to_owned(),
            bypass: Vec::new(),
        },
        ..to("shop.example.com")
    };
    new_host(now, vec![(Carried::Cookies, None)], unsafe_route)
}

fn of_a_file(now: Instant) -> RequestModel {
    let file = Carried::Attached {
        document: in_orders("create-order"),
        file: "/Users/ann/Documents/invoice.pdf".to_owned(),
        written: "files/latest.pdf".to_owned(),
        is_elsewhere: true,
    };
    let source = Source::File("files/latest.pdf".to_owned());
    new_host(now, vec![(file, Some(source))], to("collect.example.net"))
}

fn of_many(now: Instant) -> RequestModel {
    let token = Carried::Secret {
        document: path("environments/dev.yaml"),
        slot: SecretSlot::variable(&name("api_token")),
    };
    let of_the_auth = Carried::Secret {
        document: path("collections/orders/collection.yaml"),
        slot: SecretSlot::auth_field("token"),
    };
    let auth = Source::Document {
        part: Some(Part::Auth),
        home: Home::Collection("Orders".to_owned()),
    };
    let report = |written: &str| {
        let file = Carried::Attached {
            document: in_orders("create-order"),
            file: format!("/Users/ann/shop/{written}"),
            written: written.to_owned(),
            is_elsewhere: false,
        };
        (file, Some(Source::File(written.to_owned())))
    };
    let leaving = vec![
        (token, Some(of_dev())),
        (of_the_auth, Some(auth)),
        report("files/june/report.pdf"),
        report("files/july/report.pdf"),
    ];
    new_host(now, leaving, to("collect.example.net"))
}

fn new_host(
    now: Instant,
    leaving: Vec<(Carried, Option<Source>)>,
    to: Destination,
) -> RequestModel {
    let leaving = leaving.into_iter().map(|(what, source)| Leaving {
        delivery: Delivery {
            environment: Some(path("environments/dev.yaml")),
            what,
            to: to.clone(),
        },
        source,
    });
    RequestModel {
        question: Some(Question::NewHost {
            question: 1,
            path: in_orders("create-order"),
            name: "Create order".into(),
            leaving: leaving.collect(),
        }),
        ..sending(now)
    }
}

pub(super) fn create_order_script(moment: ScriptMoment) -> ScriptPlace {
    ScriptPlace {
        document: in_orders("create-order"),
        title: "Create order".to_owned(),
        moment,
    }
}

fn refused(line: u32) -> ScriptError {
    ScriptError {
        fault: ScriptFault::VaultNotAllowed,
        line: Some(line),
        column: Some(1),
    }
}

fn of_the_vault(
    now: Instant,
    moment: ScriptMoment,
    line: u32,
    action: VaultAction,
    name: &str,
) -> RequestModel {
    let asked = VaultQuestion {
        collection: path("collections/orders/collection.yaml"),
        collection_title: "Orders".to_owned(),
        script: create_order_script(moment),
        line: Some(line),
        action,
        name: Redactor::new([]).redact(name),
        is_in_the_vault: true,
    };
    RequestModel {
        question: Some(Question::Vault {
            question: 1,
            path: in_orders("create-order"),
            asked: Box::new(asked),
        }),
        ..sending(now)
    }
}

fn not_sent_without_the_vault() -> RequestModel {
    let stopped = StoppedByScript {
        place: create_order_script(ScriptMoment::BeforeRequest),
        why: WhyStopped::Failed(refused(2)),
        report: ScriptReport::default(),
    };
    with(Reply::Failed(SendProblem::ScriptStopped(Box::new(stopped))))
}

fn answered_without_the_vault() -> RequestModel {
    let problem = ScriptProblem {
        place: create_order_script(ScriptMoment::AfterAnswer),
        error: refused(3),
    };
    let Reply::Answered(got) = passed_only(answered(201, BODY)) else {
        return with(Reply::NotSent);
    };
    let mut sent = (*got).clone();
    sent.scripts.problems = vec![problem];
    with(Reply::Answered(Got::new(sent)))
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
        "viz" | "vizempty" | "vizerr" | "vizhost" | "vizgroup" | "vizblock" | "vizon" => {
            AnswerPart::Visualize
        }
        _ => AnswerPart::Body,
    };
    let model = match name {
        "ok" => with(passed_only(answered(201, BODY))),
        "answer-headers" | "answer-cookies" | "answer-tests" => with(answered(201, BODY)),
        "answer-empty" => of_a_kind("application/json", Vec::new()),
        "answer-binary" => of_a_kind("application/pdf", vec![b'%', 0, 1, 2]),
        "answer-picture" => of_a_kind("image/svg+xml", PICTURE.as_bytes().to_vec()),
        "answer-markdown" => of_a_kind("text/markdown", NOTES.as_bytes().to_vec()),
        "answer-not-json" => of_a_kind("application/json", b"{\"id\": 1042,".to_vec()),
        "answer-large" => of_a_kind("application/json", long_list(2 * 1024 * 1024)),
        "answer-too-large" => of_a_kind("application/json", long_list(21 * 1024 * 1024)),
        "sending" => sending(now),
        "stopped" => with(Reply::Stopped),
        "stopped-before" => with(Reply::StoppedBeforeSending),
        "error" => with(Reply::Failed(SendProblem::NotAnswered {
            branch: branch(),
            error: SendError::NotConnected {
                address: "localhost:3000".to_owned(),
                kind: ErrorKind::ConnectionRefused,
            },
        })),
        "missing" => with(Reply::Failed(missing())),
        "newhost" => of_a_secret(now),
        "newhost-many" => of_many(now),
        "newhost-script" => of_a_script(now),
        "newhost-cookies" => of_cookies(now),
        "newhost-file" => of_a_file(now),
        "vault" => of_the_vault(
            now,
            ScriptMoment::BeforeRequest,
            2,
            VaultAction::Read,
            "signing_key",
        ),
        "vault-write" => of_the_vault(
            now,
            ScriptMoment::AfterAnswer,
            3,
            VaultAction::Write,
            "receipt_key",
        ),
        "vault-no" => not_sent_without_the_vault(),
        "vault-write-no" => answered_without_the_vault(),
        "tls" => {
            let mut model = with(answered(200, "{\"orders\":[]}"));
            if let Some(page) = &mut model.page {
                page.request.settings.verify_tls = false;
            }
            model
        }
        "viz" | "vizempty" | "vizerr" | "vizhost" | "vizgroup" | "vizblock" | "vizon" => {
            super::visualize::state(name)?
        }
        _ => super::packages::state(name, sending(now))?,
    };
    Some((model, part))
}
