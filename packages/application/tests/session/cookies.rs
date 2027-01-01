use std::sync::Arc;

use pirap_application::ports::{Clock as _, DocumentStore, StopSwitch, StoreError};
use pirap_application::save_guard::Answers;
use pirap_application::session::{
    CookieForm, CookieFormError, CookiePlace, CookieScope, SaveOutcome, SessionError,
    WorkspaceSession,
};
use pirap_application::testing::{FakeConsent, FakeSender, answer_to};
use pirap_domain::{
    Actor, Address, CookieRefusal, Cookies, DocPath, SameSite, SecretValue, Timestamp,
};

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

fn form(name: &str, value: &str, domain: &str) -> CookieForm {
    CookieForm {
        name: name.to_owned(),
        value: SecretValue::new(value),
        domain: domain.to_owned(),
        path: "/".to_owned(),
        expires: None,
        is_secure: false,
        is_for_subdomains: false,
    }
}

fn server_set(session: &WorkspaceSession, from: &str, text: &str) {
    let from = Address::of(from).unwrap();
    let now = Timestamp::from_millis(2);
    session
        .change_cookies(|cookies| cookies.take(text, &from, now).unwrap())
        .unwrap();
}

fn listed(session: &WorkspaceSession, search: &str) -> Vec<String> {
    let groups = session.cookie_list().unwrap().matching(search).into_iter();
    groups
        .flat_map(|group| {
            let domain = group.domain;
            group.cookies.into_iter().map(move |cookie| {
                let value = cookie.value.expose();
                format!("{domain} {}{} {value}", cookie.name, cookie.path)
            })
        })
        .collect()
}

fn place(session: &WorkspaceSession, name: &str) -> CookiePlace {
    let cookies = session.cookies().unwrap();
    let cookie = cookies.iter().find(|cookie| cookie.name == name).unwrap();
    CookiePlace::of(cookie)
}

fn three_cookies() -> (Lab, Arc<WorkspaceSession>) {
    let lab = Lab::new([]);
    let session = lab.open();
    server_set(&session, "https://shop.test/", "theme=dark; Path=/");
    server_set(&session, "https://auth.test/", "refresh=r1; Path=/");
    server_set(&session, "https://shop.test/", "cart=c1; Path=/");
    (lab, session)
}

#[test]
fn the_cookie_list_is_grouped_by_domain_and_searched_by_domain_or_name() {
    let (_lab, session) = three_cookies();
    assert_eq!(
        listed(&session, ""),
        [
            "shop.test theme/ dark",
            "shop.test cart/ c1",
            "auth.test refresh/ r1"
        ]
    );
    assert_eq!(listed(&session, " AUTH "), ["auth.test refresh/ r1"]);
    assert_eq!(listed(&session, "car"), ["shop.test cart/ c1"]);
    assert_eq!(listed(&session, "dark"), Vec::<String>::new());
    assert_eq!(session.cookie_list().unwrap().count, 3);
}

#[test]
fn the_cookie_list_has_no_cookie_whose_time_is_over() {
    let lab = Lab::new([]);
    let session = lab.open();
    server_set(&session, "https://a.test/", "old=1; Max-Age=60");
    server_set(&session, "https://a.test/", "kept=2");
    assert_eq!(listed(&session, ""), ["a.test kept/ 2"]);
    assert_eq!(session.cookie_list().unwrap().count, 1);
}

#[test]
fn a_cookie_is_added_from_the_form_and_goes_out_with_the_next_send() {
    let lab = Lab::new([]);
    let session = lab.open();
    let typed = CookieForm {
        path: String::new(),
        is_for_subdomains: true,
        ..form(" sid ", " v1 ", " .Shop.Test ")
    };
    session.save_cookie(None, &typed).unwrap();
    assert_eq!(listed(&session, ""), ["shop.test sid/ v1"]);
    let to = Address::of("http://api.shop.test/x").unwrap();
    let cookies = session.cookies().unwrap();
    let header = cookies.header_for(&to, lab.clock.now()).unwrap();
    assert_eq!(header.expose(), "sid=v1");
}

#[test]
fn a_changed_cookie_keeps_what_the_server_set_and_leaves_its_old_place() {
    let lab = Lab::new([]);
    let session = lab.open();
    server_set(
        &session,
        "https://a.test/",
        "sid=v1; HttpOnly; SameSite=Strict",
    );
    let before = place(&session, "sid");
    let changed = CookieForm {
        path: "/api".to_owned(),
        ..form("sid2", "v2", "b.test")
    };
    session.save_cookie(Some(&before), &changed).unwrap();
    assert_eq!(listed(&session, ""), ["b.test sid2/api v2"]);
    let cookies = session.cookies().unwrap();
    let cookie = cookies.iter().next().unwrap();
    assert!(cookie.is_http_only);
    assert_eq!(cookie.same_site, Some(SameSite::Strict));
    assert_eq!(cookie.created_at, Timestamp::from_millis(2));
}

#[test]
fn a_cookie_stays_private_to_its_scripts_until_the_user_types_another_value() {
    let lab = Lab::new([]);
    let session = lab.open();
    let scripts_of: DocPath = "collections/shop/collection.yaml".parse().unwrap();
    let from = Address::of("https://a.test/").unwrap();
    session
        .change_cookies(|cookies| {
            let now = Timestamp::from_millis(2);
            cookies
                .take_private("sid=v1", &from, now, &scripts_of)
                .unwrap();
        })
        .unwrap();
    let private_to = || {
        let cookies = session.cookies().unwrap();
        cookies.iter().next().unwrap().private_to_scripts_of.clone()
    };
    let moved = form("sid", "v1", "b.test");
    let before = place(&session, "sid");
    session.save_cookie(Some(&before), &moved).unwrap();
    assert_eq!(private_to(), Some(scripts_of.clone()));
    let before = place(&session, "sid");
    let typed = form("sid", "v2", "b.test");
    session.save_cookie(Some(&before), &typed).unwrap();
    assert_eq!(private_to(), None);
}

#[test]
fn a_form_that_no_cookie_can_come_from_is_refused_and_changes_nothing() {
    let (_lab, session) = three_cookies();
    let before = place(&session, "cart");
    let good = || form("a", "1", "a.test");
    let on = |domain: &str| form("a", "1", domain);
    let over = Timestamp::from_millis(1);
    let refused = [
        (
            on("co.th"),
            CookieFormError::SharedDomain("co.th".to_owned()),
        ),
        (
            on(".GitHub.io"),
            CookieFormError::SharedDomain("github.io".to_owned()),
        ),
        (
            CookieForm {
                is_for_subdomains: true,
                ..on("com")
            },
            CookieFormError::SharedDomain("com".to_owned()),
        ),
        (on(""), CookieFormError::NotADomain),
        (on("a.test:80"), CookieFormError::NotADomain),
        (on("https://a.test"), CookieFormError::NotADomain),
        (on("a.test/x"), CookieFormError::NotADomain),
        (on("a b"), CookieFormError::NotADomain),
        (
            CookieForm {
                path: "x".to_owned(),
                ..good()
            },
            CookieFormError::Path,
        ),
        (
            CookieForm {
                expires: Some(over),
                ..good()
            },
            CookieFormError::AlreadyOver,
        ),
        (
            form("", "", "a.test"),
            CookieFormError::Refused(CookieRefusal::Empty),
        ),
        (
            form("a", "1;2", "a.test"),
            CookieFormError::Refused(CookieRefusal::Character),
        ),
        (
            form("__Secure-a", "1", "a.test"),
            CookieFormError::Refused(CookieRefusal::BrokenPromise),
        ),
    ];
    let kept = session.cookies().unwrap();
    for (typed, error) in refused {
        assert_eq!(
            session.save_cookie(Some(&before), &typed),
            Err(error),
            "{typed:?}"
        );
        assert_eq!(session.cookies().unwrap(), kept, "{typed:?}");
    }
    session.save_cookie(None, &on("localhost")).unwrap();
    session.save_cookie(None, &on("127.0.0.1")).unwrap();
    session.save_cookie(None, &on("shop.co.th")).unwrap();
}

#[test]
fn a_delete_can_be_undone_until_the_window_closes() {
    let (_lab, session) = three_cookies();
    let all = listed(&session, "");
    let undone = || session.cookie_list().unwrap().deleted;

    let one = CookieScope::One(place(&session, "cart"));
    session.delete_cookies(&one).unwrap();
    let without_cart = [all[0].clone(), all[2].clone()];
    assert_eq!(listed(&session, ""), without_cart);
    let said = undone().unwrap();
    assert_eq!((said.domain.as_deref(), said.count), (Some("shop.test"), 1));
    session.undo_cookie_delete().unwrap();
    assert_eq!(listed(&session, ""), all);
    assert_eq!(undone(), None);

    let domain = CookieScope::Domain("shop.test".to_owned());
    session.delete_cookies(&domain).unwrap();
    assert_eq!(listed(&session, ""), all[2..]);
    assert_eq!(undone().unwrap().count, 2);
    session.delete_cookies(&CookieScope::All).unwrap();
    assert_eq!(listed(&session, ""), Vec::<String>::new());
    let said = undone().unwrap();
    assert_eq!((said.domain, said.count), (None, 1));
    session.undo_cookie_delete().unwrap();
    assert_eq!(listed(&session, ""), all[2..]);

    session.delete_cookies(&CookieScope::All).unwrap();
    session.forget_deleted_cookies();
    assert_eq!(undone(), None);
    session.undo_cookie_delete().unwrap();
    assert_eq!(listed(&session, ""), Vec::<String>::new());
}

#[test]
fn an_undone_delete_does_not_cover_a_cookie_that_came_after_it() {
    let (_lab, session) = three_cookies();
    session.delete_cookies(&CookieScope::All).unwrap();
    server_set(&session, "https://shop.test/", "cart=newer; Path=/");
    session.undo_cookie_delete().unwrap();
    assert_eq!(listed(&session, "cart"), ["shop.test cart/ newer"]);
    assert_eq!(listed(&session, "").len(), 3);
}

#[test]
fn each_undo_puts_back_the_last_delete_that_is_left() {
    let (_lab, session) = three_cookies();
    let all = listed(&session, "");
    for name in ["cart", "refresh"] {
        let one = CookieScope::One(place(&session, name));
        session.delete_cookies(&one).unwrap();
    }
    assert_eq!(listed(&session, ""), all[..1]);

    let said = || session.cookie_list().unwrap().deleted;
    assert_eq!(said().unwrap().domain.as_deref(), Some("auth.test"));
    session.undo_cookie_delete().unwrap();
    assert_eq!(listed(&session, ""), [all[0].clone(), all[2].clone()]);
    assert_eq!(said().unwrap().domain.as_deref(), Some("shop.test"));
    session.undo_cookie_delete().unwrap();
    assert_eq!(listed(&session, ""), all);
    assert_eq!(said(), None);
}

#[test]
fn a_cookie_that_is_gone_is_not_made_again_by_its_form() {
    let (_lab, session) = three_cookies();
    let before = place(&session, "cart");
    let renamed = form("basket", "c1", "shop.test");
    session.save_cookie(Some(&before), &renamed).unwrap();
    let kept = session.cookies().unwrap();

    let again = session.save_cookie(Some(&before), &renamed);
    assert_eq!(again, Err(CookieFormError::Gone));
    let other = form("wagon", "c1", "shop.test");
    let late = session.save_cookie(Some(&before), &other);
    assert_eq!(late, Err(CookieFormError::Gone));
    assert_eq!(session.cookies().unwrap(), kept);
}

#[test]
fn a_cookie_does_not_take_the_place_of_another() {
    let (_lab, session) = three_cookies();
    let kept = session.cookies().unwrap();
    let before = place(&session, "cart");
    let named_like_another = form("theme", "c1", "shop.test");
    let taken = || Err(CookieFormError::NameTaken("shop.test".to_owned()));

    let renamed = session.save_cookie(Some(&before), &named_like_another);
    assert_eq!(renamed, taken());
    let added = session.save_cookie(None, &named_like_another);
    assert_eq!(added, taken());
    assert_eq!(session.cookies().unwrap(), kept);

    let elsewhere = CookieForm {
        path: "/api".to_owned(),
        ..named_like_another
    };
    session.save_cookie(Some(&before), &elsewhere).unwrap();
    assert_eq!(session.cookie_list().unwrap().count, 3);
}

#[test]
fn a_cookie_whose_time_is_over_does_not_hold_its_name() {
    let lab = Lab::new([]);
    let session = lab.open();
    server_set(&session, "https://a.test/", "sid=old; Max-Age=60; Path=/");
    session
        .save_cookie(None, &form("sid", "new", "a.test"))
        .unwrap();
    assert_eq!(listed(&session, ""), ["a.test sid/ new"]);
}
