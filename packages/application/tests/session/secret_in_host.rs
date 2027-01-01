use std::sync::Arc;
use std::time::Duration;

use pirap_application::ports::{
    Answer, Leg, LineKind, ScriptLine, SendError, SendOrder, Sent, StopSwitch, Timings, TripWatch,
};
use pirap_application::session::WorkspaceSession;
use pirap_application::testing::{FakeConsent, FakeScripts, FakeSender, answer_to, outcome_of};
use pirap_application::{SendPorts, SendProblem, SentAnswer};
use pirap_domain::history::{NotSentBecause, SendResult};
use pirap_domain::{Actor, Address, DocPath, Document, Event, Variable};
use serde_json::json;

use crate::dev_log::watched;
use crate::lab::{Lab, dev, environment, name};
use crate::sending::{create, ports, request, use_dev};

const WITH_A_CAPITAL: &str = "AbCdEfGh";
const OUTSIDE_ASCII: &str = "Bücher-Laden";

struct Told {
    session: Arc<WorkspaceSession>,
    lab: Lab,
    result: Result<SentAnswer, SendProblem>,
}

impl Told {
    fn everything(&self) -> String {
        let problem = self.result.as_ref().err();
        let problem = problem.map(|problem| match problem {
            SendProblem::NotAgreed(_) => String::new(),
            problem => format!("{problem} {problem:?}"),
        });
        format!(
            "{} {:?} {:?} {}",
            self.lab.history_text(),
            self.session.network(),
            self.session.console(),
            problem.unwrap_or_default()
        )
    }

    fn hides(&self, secret: &str) {
        let told = self.everything();
        for spelling in spellings_of(secret) {
            assert!(!told.contains(&spelling), "{spelling} is in {told}");
        }
        assert!(told.contains("example.com"), "{told}");
    }

    fn result_in_history(&self) -> SendResult<pirap_domain::RedactedText> {
        let events = self.lab.events().into_iter();
        let mut results = events.filter_map(|(_, event)| match event {
            Event::RequestSent { result, .. } => Some(result),
            _ => None,
        });
        results.next().unwrap()
    }
}

fn host_of(text: &str) -> String {
    Address::of(&format!("https://{text}")).unwrap().host
}

fn spellings_of(secret: &str) -> Vec<String> {
    vec![secret.to_owned(), secret.to_lowercase(), host_of(secret)]
}

fn documents(asked: &serde_json::Value) -> Vec<(DocPath, Document)> {
    let mut environment = environment(&[]);
    let variables = environment.variables_mut().unwrap();
    variables.push(Variable::secret(name("token")));
    vec![
        (dev(), environment),
        (create(), request(&asked.to_string())),
    ]
}

fn send(asked: &serde_json::Value, secret: &str, ports: &SendPorts, consent: &FakeConsent) -> Told {
    let lab = Lab::new(documents(asked));
    lab.put_secret(&dev(), "token", secret);
    let session = lab.open();
    use_dev(&session);
    let stop = StopSwitch::default();
    let result = session.send(ports, &create(), &Actor::User, consent, &stop);
    Told {
        session,
        lab,
        result,
    }
}

fn get_token(asked: &serde_json::Value, secret: &str, ports: &SendPorts) -> Told {
    let mut told = send(asked, secret, ports, &FakeConsent::yes());
    let (actor, consent) = (Actor::User, FakeConsent::yes());
    let stop = StopSwitch::default();
    let session = &told.session;
    let token = session.get_token(ports, &create(), &actor, &consent, &stop);
    told.result = Err(token.unwrap_err());
    told
}

fn leaves(order: &SendOrder, host: &str, referer: &str) -> Sent {
    Sent {
        method: order.method.clone(),
        url: format!("https://{host}/next"),
        headers: vec![
            ("Host".to_owned(), host.to_owned()),
            ("Referer".to_owned(), format!("https://{referer}/")),
        ],
        body_size: 0,
    }
}

fn redirected(watch: &dyn TripWatch, location: &str) {
    watch.arrived(Leg {
        status: 302,
        headers: vec![("Location".to_owned(), location.to_owned())],
        timings: Timings {
            total: Duration::from_millis(30),
            ..Timings::default()
        },
        size: Some(0),
    });
}

fn on_the_wire(order: &SendOrder) -> String {
    Address::of(&order.url).unwrap().host
}

fn answers(order: &SendOrder, watch: &dyn TripWatch) -> Answer {
    let host = on_the_wire(order);
    let sent = leaves(order, &host, &host);
    watch.leaves(&sent);
    let mut answer = answer_to(order, 200, &[("X-Served-By", &host)], "");
    answer.sent = sent;
    answer
}

#[test]
fn an_answered_send_tells_no_spelling_of_a_secret_in_the_host() {
    for secret in [WITH_A_CAPITAL, OUTSIDE_ASCII, "Made.Up.Part"] {
        for url in [
            "https://{{token}}.example.com/a",
            "https://shop-{{token}}-Eu.example.com/a",
        ] {
            let ports = watched(|order, watch| Ok(answers(order, watch)));
            let told = send(&json!({"url": url}), secret, &ports, &FakeConsent::yes());
            told.result.as_ref().unwrap();
            told.hides(secret);
        }
    }
}

#[test]
fn a_send_nobody_agreed_to_tells_no_spelling_of_a_secret_in_the_host() {
    for secret in [WITH_A_CAPITAL, OUTSIDE_ASCII] {
        let asked = json!({"url": "https://{{token}}.example.com/a"});
        let plain = ports(&Arc::new(FakeSender::default()));
        let told = send(&asked, secret, &plain, &FakeConsent::no());
        told.hides(secret);
        let SendResult::NotSent {
            because: NotSentBecause::NobodyAgreed { hosts },
        } = told.result_in_history()
        else {
            panic!("{:?}", told.result_in_history());
        };
        let hosts: Vec<&str> = hosts.iter().map(|host| host.as_str()).collect();
        assert_eq!(hosts, ["***.example.com:443"]);
    }
}

#[test]
fn an_error_after_a_redirect_tells_no_spelling_of_a_secret_in_the_host() {
    for secret in [WITH_A_CAPITAL, OUTSIDE_ASCII] {
        let asked = json!({"url": "https://{{token}}.example.com/a"});
        let ports = watched(|order, watch| {
            let host = on_the_wire(order);
            redirected(watch, "/next");
            watch.leaves(&leaves(order, &host, &host));
            Err(SendError::NotConnected {
                address: format!("{host}:443"),
                kind: std::io::ErrorKind::ConnectionRefused,
            })
        });
        send(&asked, secret, &ports, &FakeConsent::yes()).hides(secret);
    }
}

#[test]
fn a_redirect_to_a_host_that_holds_a_secret_tells_no_spelling_of_it() {
    for secret in [WITH_A_CAPITAL, OUTSIDE_ASCII] {
        let asked = json!({
            "url": "https://api.example.com/a",
            "headers": [{"name": "X-Key", "value": "{{token}}"}],
        });
        for is_kept_back in [false, true] {
            let ports = watched(move |order, watch| {
                let host = host_of(&format!("{secret}.example.net"));
                redirected(watch, &format!("https://{secret}.example.net/"));
                if is_kept_back {
                    return Err(SendError::PrivatePayloadKept { host });
                }
                watch.leaves(&leaves(order, &host, "api.example.com"));
                Err(SendError::HostNotFound(host))
            });
            let told = send(&asked, secret, &ports, &FakeConsent::yes());
            told.hides(secret);
            assert!(told.everything().contains("***.example.net"));
        }
    }
}

#[test]
fn a_secret_that_is_the_whole_url_hides_its_host_and_its_path() {
    let secret = "https://Made-Up.example.test:443/Hook1/x";
    let asked = json!({"url": "{{token}}", "headers": [{"name": "X", "value": "example.com"}]});
    let ports = watched(|order, watch| {
        let mut sent = leaves(order, "made-up.example.test", "made-up.example.test");
        sent.url = "https://made-up.example.test/Hook1/x".to_owned();
        watch.leaves(&sent);
        Err(SendError::HostNotFound("made-up.example.test".to_owned()))
    });
    let told = send(&asked, secret, &ports, &FakeConsent::yes());
    let everything = told.everything();
    for part in ["made-up", "example.test", "Hook1"] {
        assert!(!everything.contains(part), "{part} is in {everything}");
    }
}

#[test]
fn the_host_of_a_login_and_of_a_proxy_tell_no_spelling_of_a_secret() {
    for secret in [WITH_A_CAPITAL, OUTSIDE_ASCII] {
        let asked = json!({
            "url": "https://api.example.com/a",
            "auth": {
                "type": "oauth2", "grant": "client_credentials",
                "token_url": "https://{{token}}.example.com/token", "client_id": "shop",
            },
        });
        let fails =
            |order: &SendOrder, _: &dyn TripWatch| Err(SendError::HostNotFound(on_the_wire(order)));
        get_token(&asked, secret, &watched(fails)).hides(secret);

        let asked = json!({
            "url": "https://api.example.com/a",
            "settings": {"proxy": {"custom": {"url": "{{token}}.example.com:3128"}}},
        });
        let ports = watched(move |_, _| {
            Err(SendError::ProxyRefused {
                proxy: format!("{}:3128", host_of(&format!("{secret}.example.com"))),
                reason: "no".to_owned(),
            })
        });
        send(&asked, secret, &ports, &FakeConsent::yes()).hides(secret);
        send(&asked, secret, &ports, &FakeConsent::no()).hides(secret);
    }
}

#[test]
fn a_script_that_sends_to_a_secret_host_tells_no_spelling_of_it() {
    for secret in [WITH_A_CAPITAL, OUTSIDE_ASCII] {
        let asked = json!({
            "url": "https://api.example.com/a",
            "scripts": {"before_request": "before"},
        });
        let mut ports = watched(|order, watch| {
            if order.url.contains("api.example.com") {
                return Ok(answers(order, watch));
            }
            Err(SendError::HostNotFound(on_the_wire(order)))
        });
        ports.scripts = Arc::new(FakeScripts::new(|order, host, _| {
            let asked = json!({"url": "https://{{token}}.example.com/b"});
            let asked = serde_json::from_value(asked).unwrap();
            let why = host.send(&asked, &[], &StopSwitch::default()).unwrap_err();
            host.print(ScriptLine {
                kind: LineKind::Log,
                text: why,
                line: Some(1),
            });
            outcome_of(order)
        }));
        for consent in [FakeConsent::yes(), FakeConsent::no()] {
            let told = send(&asked, secret, &ports, &consent);
            assert!(!told.session.console().is_empty());
            told.hides(secret);
        }
    }
}

#[test]
fn a_header_named_by_a_secret_that_cannot_be_sent_tells_no_secret() {
    let asked = json!({
        "url": "https://api.example.com/a",
        "headers": [{"name": "{{token}}", "value": "1"}],
    });
    let refused = |order: &SendOrder, _: &dyn TripWatch| {
        Err(SendError::BadHeader(order.headers[0].0.clone()))
    };
    let told = send(&asked, "Ab Cd Ef", &watched(refused), &FakeConsent::yes());
    let everything = told.everything();
    assert!(!everything.contains("Ab Cd Ef"), "{everything}");
}

#[test]
fn an_ip_v6_address_that_is_a_secret_is_told_in_no_spelling() {
    let asked = json!({"url": "http://[{{token}}]/example.com"});
    for (secret, at_the_client) in [
        ("2001:DB8::0:1", "2001:db8::1"),
        ("::FFFF:1.2.3.4", "::ffff:1.2.3.4"),
    ] {
        for consent in [FakeConsent::yes(), FakeConsent::no()] {
            let fails = move |_: &SendOrder, _: &dyn TripWatch| {
                Err(SendError::NotConnected {
                    address: format!("{at_the_client}:80"),
                    kind: std::io::ErrorKind::ConnectionRefused,
                })
            };
            let told = send(&asked, secret, &watched(fails), &consent);
            let everything = told.everything().to_lowercase();
            for part in ["2001:db8", "db8::", "::ffff", "1.2.3.4", "102:304"] {
                assert!(!everything.contains(part), "{everything}");
            }
        }
    }
}

#[test]
fn a_secret_that_ends_in_dots_breaks_nothing() {
    for secret in ["example...", "Made.test.."] {
        let asked = json!({
            "url": "https://{{token}}/example.com",
            "auth": {
                "type": "oauth2", "grant": "client_credentials",
                "token_url": "https://{{token}}/token", "client_id": "shop",
            },
        });
        let fails =
            |order: &SendOrder, _: &dyn TripWatch| Err(SendError::HostNotFound(on_the_wire(order)));
        let told = send(&asked, secret, &watched(fails), &FakeConsent::yes());
        assert!(told.session.token(&create()).is_ok());
        assert!(told.result.is_err());
    }
}

#[test]
fn a_secret_of_two_letters_hides_the_host_and_not_every_word() {
    let asked = json!({
        "url": "https://{{token}}.example.com/a",
        "headers": [{"name": "X-Cable", "value": "a cable"}],
    });
    let on_the_way = watched(|order, watch| Ok(answers(order, watch)));
    let told = send(&asked, "Ab", &on_the_way, &FakeConsent::yes());
    let everything = told.everything();
    assert!(!everything.contains("ab.example.com"), "{everything}");
    let rows = told.session.network();
    assert_eq!(rows[0].url.as_str(), "https://***/next");
    let plain = ports(&Arc::new(FakeSender::default()));
    let told = send(&asked, "Ab", &plain, &FakeConsent::yes());
    assert!(told.everything().contains("a cable"));
}
