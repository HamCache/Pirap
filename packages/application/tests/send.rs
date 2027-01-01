use std::path::PathBuf;
use std::sync::Arc;

use pirap_application::ports::{
    Answer, CookieJar, Credentials, Hop, Part, PartContent, Payload, Proxy, SendOrder,
    SendSettings, Sent, Timings,
};
use pirap_domain::SecretValue;
use pirap_domain::request::HttpChoice;

const HIDDEN: &str = "hunter2";

#[derive(Debug)]
struct Jar(#[expect(dead_code, reason = "only Debug could read it")] &'static str);

impl CookieJar for Jar {
    fn header_for(&self, _: &str) -> Option<SecretValue> {
        None
    }

    fn take(&self, _: &str, _: &[String]) {}
}

fn url() -> String {
    format!("https://ann:{HIDDEN}@api.test:8443/{HIDDEN}/x?token={HIDDEN}#{HIDDEN}")
}

fn headers(name: &str) -> Vec<(String, String)> {
    vec![(name.to_owned(), format!("Bearer {HIDDEN}"))]
}

fn sent() -> Sent {
    Sent {
        method: "POST".to_owned(),
        url: url(),
        headers: headers("X-Sent"),
        body_size: 321,
    }
}

fn order(payload: Payload) -> SendOrder {
    SendOrder {
        method: "POST".to_owned(),
        url: url(),
        headers: headers("X-Typed"),
        private_headers: vec!["X-Typed".to_owned()],
        added_headers_off: vec!["Accept".to_owned()],
        credentials: Credentials::Basic {
            username: HIDDEN.to_owned(),
            password: SecretValue::new(HIDDEN),
        },
        payload,
        is_payload_private: false,
        settings: SendSettings {
            http: HttpChoice::Automatic,
            timeout: None,
            proxy: Proxy::Custom {
                url: format!("http://bob:{HIDDEN}@proxy.test:3128"),
                username: HIDDEN.to_owned(),
                password: SecretValue::new(HIDDEN),
                bypass: vec!["10.0.0.0/8".to_owned()],
            },
            follow_redirects: true,
            most_redirects: 10,
            keep_method: false,
            send_auth_to_other_hosts: false,
            drop_referer: false,
            encode_url: true,
            strict_http: false,
            verify_tls: true,
            client_certificate: None,
            server_cipher_order: false,
            tls_versions_off: Vec::new(),
            ciphers: Vec::new(),
        },
        cookies: Some(Arc::new(Jar(HIDDEN))),
    }
}

fn shows(value: &impl std::fmt::Debug, wanted: &[&str]) {
    for text in [format!("{value:?}"), format!("{value:#?}")] {
        assert!(!text.contains(HIDDEN), "{text}");
        for wanted in wanted {
            assert!(text.contains(wanted), "{wanted} is not in {text}");
        }
    }
}

#[test]
fn an_order_shows_names_sizes_and_the_host_and_never_a_value() {
    let bytes = Payload::Bytes {
        content_type: Some("text/plain".to_owned()),
        bytes: HIDDEN.as_bytes().to_vec(),
    };
    shows(
        &order(bytes),
        &[
            "POST",
            "https://api.test:8443",
            "X-Typed",
            "Accept",
            "Basic",
            "text/plain",
            "7 bytes",
            "http://proxy.test:3128",
            "10.0.0.0/8",
        ],
    );
    assert!(!format!("{:?}", order(Payload::Empty)).contains("104, 117"));
}

#[test]
fn every_payload_shows_names_and_sizes_and_never_a_value() {
    let form = vec![("colour".to_owned(), HIDDEN.to_owned())];
    shows(&Payload::Form(form), &["colour", "7 bytes"]);
    let part = |name: &str, content| Part {
        name: name.to_owned(),
        content_type: None,
        content,
    };
    let parts = vec![
        part("note", PartContent::Text(HIDDEN.to_owned())),
        part("file", PartContent::Attached(PathBuf::from("a.png"))),
    ];
    shows(
        &Payload::Multipart(parts),
        &["note", "7 bytes", "file", "a.png"],
    );
    shows(&Payload::Attached(PathBuf::from("a.png")), &["a.png"]);
    let bytes = Payload::Bytes {
        content_type: None,
        bytes: HIDDEN.as_bytes().to_vec(),
    };
    assert!(!format!("{bytes:?}").contains("104"));
}

#[test]
fn an_answer_shows_names_sizes_and_the_host_and_never_a_value() {
    let answer = Answer {
        status: 201,
        reason: "Created".to_owned(),
        http: "HTTP/2".to_owned(),
        headers: headers("Set-Cookie"),
        body: HIDDEN.as_bytes().to_vec(),
        body_size: 654,
        is_body_cut: false,
        is_maybe_incomplete: false,
        timings: Timings::default(),
        hops: vec![Hop {
            status: 307,
            sent: sent(),
        }],
        sent: sent(),
        remote: Some("127.0.0.1:8443".to_owned()),
        tls: None,
    };
    let wanted = [
        "201",
        "HTTP/2",
        "Set-Cookie",
        "654 bytes",
        "307",
        "X-Sent",
        "321 bytes",
        "https://api.test:8443",
        "127.0.0.1:8443",
    ];
    shows(&answer, &wanted);
    assert!(!format!("{answer:?}").contains("104, 117"));
}

#[test]
fn a_url_that_cannot_be_split_shows_nothing_of_itself() {
    for url in [
        format!("https://ann:{HIDDEN}/more@api.test/"),
        format!("https://ann:pa/{HIDDEN}@api.test/"),
        HIDDEN.to_owned(),
        format!("mailto:{HIDDEN}"),
        String::new(),
    ] {
        shows(&Sent { url, ..sent() }, &["POST"]);
    }
    let plain = Sent {
        url: "http://[::1]:80".to_owned(),
        ..sent()
    };
    shows(&plain, &["http://[::1]:80"]);
}
