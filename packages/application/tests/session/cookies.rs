use pirap_application::ports::{DocumentStore, StoreError};
use pirap_application::save_guard::Answers;
use pirap_application::session::{SaveOutcome, SessionError};
use pirap_domain::{Actor, Address, Cookies, Timestamp};

use crate::lab::{Lab, dev, environment, set};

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
