use std::path::Path;
use std::sync::Arc;

use pirap_application::FileUse;
use pirap_application::ports::{HistoryCursor, HistoryQuery};
use pirap_application::session::WorkspaceSession;
use pirap_application::testing::{FakeSender, answer_to};
use pirap_domain::{
    Actor, Event, HistoryMenu, KeptBodies, KeptContent, KeptValue, LoggedEvent, SecretSlot,
    SecretValue,
};

use crate::lab::{Lab, dev, environment, query};
use crate::sending::{create, request, send_with};

const JSON: (&str, &str) = ("Content-Type", "application/json");

fn opened(session: &WorkspaceSession) -> Option<KeptBodies> {
    let requests = HistoryQuery {
        menu: HistoryMenu::Request,
        ..query()
    };
    let page = session.history(&requests, "").unwrap();
    let mut entries = page.newest_first.iter();
    let sent = entries.find(|entry| {
        let LoggedEvent::Known(event) = &entry.event else {
            return false;
        };
        matches!(event, Event::RequestSent { .. })
    });
    let stamp = &sent.unwrap().stamp;
    let of = HistoryCursor {
        at: stamp.at,
        id: stamp.id,
    };
    session.history_bodies(of).unwrap()
}

fn kept(
    json: &str,
    headers: &'static [(&'static str, &'static str)],
    answer: &'static [u8],
) -> KeptBodies {
    let lab = Lab::new([(create(), request(json))]);
    let session = lab.open();
    let sender = Arc::new(FakeSender::new(move |order, _| {
        Ok(answer_to(order, 200, headers, answer))
    }));
    send_with(&session, &sender).unwrap();
    opened(&session).unwrap()
}

fn text(content: &KeptContent) -> &str {
    match content {
        KeptContent::Text { text } | KeptContent::GraphQl { text } => text.as_str(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_token_in_the_answer_of_a_login_is_hidden_by_its_name() {
    let json = r#"{
        "method":"POST","url":"a.test/login",
        "headers":[{"name":"X-Note","value":"n"}],
        "body":{"kind":"raw","language":"json","text":"{\"user\":\"ann\",\"password\":\"blue horse\"}"}}"#;
    let answer = br#"{"access_token":"green-field","name":"ann"}"#;
    let bodies = kept(json, &[JSON], answer);
    let sent = bodies.request.as_ref().unwrap();
    assert_eq!(text(&sent.content), r#"{"user":"ann","password":"***"}"#);
    let came = bodies.answer.as_ref().unwrap();
    assert_eq!(
        text(&came.content),
        r#"{"access_token":"***","name":"ann"}"#
    );
    assert_eq!(
        came.media_type.as_ref().unwrap().as_str(),
        "application/json"
    );
    let names = bodies.written_headers.iter().map(ToString::to_string);
    assert_eq!(names.collect::<Vec<_>>(), ["X-Note"]);
}

#[test]
fn credentials_in_a_form_xml_or_plain_text_are_hidden() {
    let form = r#"{"url":"a.test","body":{"kind":"urlencoded","rows":[
        {"name":"client_secret","value":"green-field"},{"name":"page","value":"2"}]}}"#;
    let bodies = kept(
        form,
        &[("Content-Type", "application/xml")],
        b"<a><password>green-field</password><n>1</n></a>",
    );
    let KeptContent::Urlencoded { rows } = &bodies.request.unwrap().content else {
        panic!("a form was sent");
    };
    let rows = rows.iter().map(|row| match &row.value {
        KeptValue::Text(text) => format!("{}={text}", row.name),
        KeptValue::Attached(_) => panic!("no file was sent"),
    });
    assert_eq!(rows.collect::<Vec<_>>(), ["client_secret=***", "page=2"]);
    assert_eq!(
        text(&bodies.answer.unwrap().content),
        "<a><password>***</password><n>1</n></a>"
    );
    let plain = kept(
        r#"{"url":"a.test"}"#,
        &[("Content-Type", "text/plain")],
        b"hello\npassword=green-field\nAuthorization: Bearer green-field",
    );
    assert_eq!(plain.request, None);
    let plain = plain.answer.unwrap();
    assert!(
        !text(&plain.content).contains("green-field"),
        "{}",
        text(&plain.content)
    );
    assert!(text(&plain.content).starts_with("hello\n"));
}

#[test]
fn a_value_that_became_secret_since_is_hidden_when_the_entry_opens() {
    let json = r#"{"url":"a.test","body":{"kind":"raw","language":"text","text":"say {{word}}"}}"#;
    let lab = Lab::new([
        (create(), request(json)),
        (dev(), environment(&[("word", "later-horse")])),
    ]);
    let session = lab.open();
    session
        .switch_environment(Some(&dev()), &Actor::User)
        .unwrap();
    let sender = Arc::new(FakeSender::new(|order, _| {
        Ok(answer_to(order, 200, &[], "heard later-horse"))
    }));
    send_with(&session, &sender).unwrap();
    let shown = |session: &WorkspaceSession| {
        let bodies = opened(session).unwrap();
        [bodies.request, bodies.answer].map(|body| text(&body.unwrap().content).to_owned())
    };
    assert_eq!(shown(&session), ["say later-horse", "heard later-horse"]);
    drop(session);
    lab.put_secret(&dev(), "other", "later-horse");
    assert_eq!(shown(&lab.open()), ["say ***", "heard ***"]);
}

#[test]
fn a_secret_that_was_sent_is_hidden_in_both_bodies() {
    let json = r#"{"url":"a.test","auth":{"type":"bearer"},
        "body":{"kind":"raw","language":"text","text":"say blue horse/7"}}"#;
    let lab = Lab::new([(create(), request(json))]);
    let session = lab.open();
    let token = SecretSlot::parse("auth/token").unwrap();
    session
        .set_secret_field(&create(), &token, SecretValue::new("blue horse/7"))
        .unwrap();
    let sender = Arc::new(FakeSender::new(|order, _| {
        Ok(answer_to(order, 200, &[], "heard blue+horse%2F7"))
    }));
    send_with(&session, &sender).unwrap();
    let bodies = opened(&session).unwrap();
    assert_eq!(text(&bodies.request.unwrap().content), "say ***");
    assert_eq!(text(&bodies.answer.unwrap().content), "heard ***");
}

#[test]
fn a_file_keeps_its_name_and_never_its_bytes_or_a_path_outside_the_workspace() {
    let json = r#"{"url":"a.test","body":{"kind":"form_data","rows":[
        {"name":"in","file":"files/a.txt"},{"name":"out","file":"/home/me/b.txt"}]}}"#;
    let lab = Lab::new([(create(), request(json))]);
    let session = lab.open();
    for file in ["/work/shop/files/a.txt", "/home/me/b.txt"] {
        lab.files.put(file, "words of the file");
        session.choose_file(FileUse::Body, Path::new(file)).unwrap();
    }
    let sender = Arc::new(FakeSender::new(|order, _| {
        let picture = [("Content-Type", "image/png")];
        Ok(answer_to(order, 200, &picture, [137, 80, 78, 71, 0]))
    }));
    send_with(&session, &sender).unwrap();
    let bodies = opened(&session).unwrap();
    assert_eq!(bodies.answer.unwrap().content, KeptContent::Binary);
    let KeptContent::FormData { rows } = bodies.request.unwrap().content else {
        panic!("a form with files was sent");
    };
    let files = rows.iter().map(|row| match &row.value {
        KeptValue::Attached(file) => file.as_str(),
        KeptValue::Text(text) => panic!("{text} is no file"),
    });
    assert_eq!(files.collect::<Vec<_>>(), ["files/a.txt", "b.txt"]);
    let written = lab.history_text();
    assert!(!written.contains("/home/me"), "{written}");
    assert!(!written.contains("words of"), "{written}");
}

#[test]
fn a_body_that_names_the_wrong_charset_shows_no_secret() {
    let turned = |text: &str| text.encode_utf16().flat_map(u16::to_be_bytes).collect();
    let utf_16 = "text/plain; charset=utf-16";
    let latin = "text/plain; charset=iso-8859-1";
    let cases: [(&'static str, Vec<u8>, Option<&str>); 8] = [
        (utf_16, b"say blue-horse-7".to_vec(), Some("say ***")),
        (latin, "say bl\u{e5}-h\u{e4}st-7".into(), Some("say ***")),
        (
            utf_16,
            br#"{"access_token":"green-field"}"#.to_vec(),
            Some(r#"{"access_token":"***"}"#),
        ),
        (utf_16, turned("say blue-horse-7"), None),
        (
            latin,
            b"caf\xe9 blue-horse-7".to_vec(),
            Some("caf\u{e9} ***"),
        ),
        (
            latin,
            [b"caf\xe9 ", "bl\u{e5}-h\u{e4}st-7".as_bytes()].concat(),
            Some("caf\u{fffd} ***"),
        ),
        (
            latin,
            [b"caf\xe9 blue-horse-7 ", "bl\u{e5}-h\u{e4}st-7".as_bytes()].concat(),
            None,
        ),
        (utf_16, b"a\0b\0".to_vec(), Some("ab")),
    ];
    for (content_type, body, expected) in cases {
        let lab = Lab::new([
            (create(), request(r#"{"url":"a.test"}"#)),
            (dev(), environment(&[])),
        ]);
        lab.put_secret(&dev(), "one", "blue-horse-7");
        lab.put_secret(&dev(), "two", "bl\u{e5}-h\u{e4}st-7");
        let session = lab.open();
        let sender = Arc::new(FakeSender::new(move |order, _| {
            let headers = [("Content-Type", content_type)];
            Ok(answer_to(order, 200, &headers, body.clone()))
        }));
        send_with(&session, &sender).unwrap();
        let content = opened(&session).unwrap().answer.unwrap().content;
        match expected {
            Some(expected) => assert_eq!(text(&content), expected),
            None => assert_eq!(content, KeptContent::Binary),
        }
    }
}
