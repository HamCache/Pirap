use std::sync::Arc;

use pirap_application::ports::{DocumentStore, StopSwitch, StoreError};
use pirap_application::save_guard::Answers;
use pirap_application::session::{SaveOutcome, SessionError, WorkspaceSession};
use pirap_application::testing::{FakeConsent, FakeSender, answer_to};
use pirap_domain::{Actor, Address, Cookies, DocPath, Timestamp};

use crate::lab::{Lab, dev, environment, set};
use crate::sending::{create, path, ports, request, send_with};

fn take(cookies: &mut Cookies, text: &str) {
    let from = Address::of("https://a.test/").unwrap();
    let now = Timestamp::from_millis(1);
    cookies.take(text, &from, now).unwrap();
}

#[test]
fn the_value_of_a_cookie_is_hidden_in_history_when_it_is_long_or_looks_secret() {
    let lab = Lab::new([(dev(), environment(&[("a", ""), ("b", "")]))]);
    let session = lab.open();
    session
        .change_cookies(|cookies| {
            take(cookies, "id=blue-horse");
            take(cookies, "theme=dark");
        })
        .unwrap();
    session
        .edit_variable(&dev(), set("a", "x blue-horse"))
        .unwrap();
    session.edit_variable(&dev(), set("b", "dark")).unwrap();
    let answers = Answers::default();
    let outcome = session.save(&dev(), &answers, &Actor::User).unwrap();
    assert!(matches!(outcome, SaveOutcome::Saved { .. }), "{outcome:?}");
    let history = lab.history_text();
    assert!(!history.contains("blue-horse"), "{history}");
    assert!(history.contains("x ***"), "{history}");
    assert!(history.contains("dark"), "{history}");
}

#[test]
fn cookies_that_cannot_be_read_stop_a_save_until_they_can() {
    for error in [
        StoreError::NotFound("cookies".into()),
        StoreError::Parse {
            file: "cookies.secret".to_owned(),
            line: Some(1),
        },
    ] {
        let lab = Lab::new([(dev(), environment(&[("a", "")]))]);
        lab.workspace.documents.refuse_cookies(Some(error.clone()));
        let session = lab.open();
        assert_eq!(session.cookies(), Err(SessionError::Store(error.clone())));
        session.edit_variable(&dev(), set("a", "1")).unwrap();
        let save = || session.save(&dev(), &Answers::default(), &Actor::User);
        assert_eq!(save(), Err(SessionError::SecretsUnread(error)));
        lab.workspace.documents.refuse_cookies(None);
        assert!(matches!(save(), Ok(SaveOutcome::Saved { .. })));
    }
}

#[test]
fn a_change_of_the_cookies_reaches_the_file() {
    let lab = Lab::new([]);
    let session = lab.open();
    let added = session
        .change_cookies(|cookies| take(cookies, "a=1"))
        .unwrap();
    assert_eq!(lab.workspace.documents.load_cookies().unwrap(), added);
    let one = added.iter().next().unwrap();
    let left = session
        .change_cookies(|cookies| cookies.remove(one))
        .unwrap();
    assert_eq!(left, Cookies::default());
    assert_eq!(session.cookies(), Ok(left));
}

fn history_after_saving(lab: &Lab, session: &WorkspaceSession, text: &str) -> String {
    session.edit_variable(&dev(), set("a", text)).unwrap();
    let outcome = session.save(&dev(), &Answers::default(), &Actor::User);
    assert!(
        matches!(outcome, Ok(SaveOutcome::Saved { .. })),
        "{outcome:?}"
    );
    lab.history_text()
}

fn login() -> DocPath {
    path("collections/orders/new/login.yaml")
}

#[test]
fn a_slow_request_does_not_bring_back_the_cookies_from_before_a_login() {
    let lab = Lab::new([
        (create(), request(r#"{"url":"http://a.test/slow"}"#)),
        (login(), request(r#"{"url":"http://a.test/login"}"#)),
        (dev(), environment(&[("a", "")])),
    ]);
    let session = lab.open();
    let logs_in = Arc::new(FakeSender::new(|order, _| {
        let cookie = ("Set-Cookie", "basket=blue-horse-7");
        Ok(answer_to(order, 200, &[cookie], ""))
    }));
    let meanwhile = session.clone();
    let slow = Arc::new(FakeSender::new(move |order, _| {
        let (consent, stop) = (FakeConsent::yes(), StopSwitch::default());
        meanwhile
            .send(&ports(&logs_in), &login(), &Actor::User, &consent, &stop)
            .unwrap();
        Ok(answer_to(order, 200, &[], ""))
    }));
    send_with(&session, &slow).unwrap();
    let history = history_after_saving(&lab, &session, "x blue-horse-7");
    assert!(!history.contains("blue-horse-7"), "{history}");
    assert!(history.contains("x ***"), "{history}");
}

#[test]
fn a_cookie_that_was_replaced_or_removed_stays_hidden_while_the_workspace_is_open() {
    let lab = Lab::new([
        (create(), request(r#"{"url":"http://a.test/"}"#)),
        (dev(), environment(&[("a", "")])),
    ]);
    let session = lab.open();
    let replaces_it = Arc::new(FakeSender::new(|order, _| {
        let jar = order.cookies.as_ref().unwrap();
        jar.take(&order.url, &["id=blue-horse-7".to_owned()]);
        jar.take(&order.url, &["id=red-cow-88".to_owned()]);
        Ok(answer_to(order, 200, &[], ""))
    }));
    send_with(&session, &replaces_it).unwrap();
    let left = session.change_cookies(|cookies| {
        let all: Vec<_> = cookies.iter().cloned().collect();
        all.iter().for_each(|cookie| cookies.remove(cookie));
    });
    assert_eq!(left, Ok(Cookies::default()));
    let history = history_after_saving(&lab, &session, "x blue-horse-7 y red-cow-88");
    assert!(!history.contains("blue-horse-7"), "{history}");
    assert!(!history.contains("red-cow-88"), "{history}");
}
