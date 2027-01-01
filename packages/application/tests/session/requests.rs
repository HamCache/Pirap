use pirap_application::ports::WatchEvent;
use pirap_application::save_guard::{Answers, Remedy};
use pirap_application::session::{FieldState, Landed, SaveOutcome, SessionError, WorkspaceSession};
use pirap_domain::request::{Body, FormRow, FormValue, RawLanguage, Request};
use pirap_domain::{Actor, DocPath, Document, HeaderEntry, SecretSlot, SecretValue};

use crate::lab::{Lab, branch, dev, environment, set};

const TOKEN: &str = "blue-horse-7";

fn create() -> DocPath {
    "collections/orders/create.yaml".parse().unwrap()
}

fn field(text: &str) -> SecretSlot {
    SecretSlot::parse(text).unwrap()
}

fn request(json: &str) -> Document {
    Document::Request(Box::new(serde_json::from_str(json).unwrap()))
}

fn with_bearer(token: &str) -> Document {
    request(&format!(
        r#"{{"method":"POST","url":"http://a.test","auth":{{"type":"bearer","token":"{token}"}}}}"#
    ))
}

fn without_token() -> Document {
    request(r#"{"method":"POST","url":"http://a.test","auth":{"type":"bearer"}}"#)
}

fn change(session: &WorkspaceSession, change: impl FnOnce(&mut Request)) {
    let edit = |document: &mut Document| {
        let Document::Request(request) = document else {
            panic!("a request is open");
        };
        change(request);
    };
    session.edit_document(&create(), edit).unwrap();
}

fn save(session: &WorkspaceSession) -> SaveOutcome {
    let answers = Answers::default();
    session.save(&create(), &answers, &Actor::User).unwrap()
}

fn is_saved(session: &WorkspaceSession) -> bool {
    matches!(save(session), SaveOutcome::Saved { .. })
}

fn states(session: &WorkspaceSession) -> Vec<(String, FieldState)> {
    let fields = session.secret_fields(&create()).into_iter();
    fields
        .map(|field| (field.slot.to_string(), field.state))
        .collect()
}

fn token(session: &WorkspaceSession) -> Option<String> {
    let value = session.reveal_field(&create(), &field("auth/token")).ok()?;
    Some(value.expose().to_owned())
}

#[test]
fn a_token_typed_in_the_auth_form_goes_to_the_secret_file_and_never_to_yaml() {
    let lab = Lab::new([(create(), without_token())]);
    let session = lab.open();
    change(&session, |request| {
        let auth = request.auth.as_mut().unwrap();
        auth.0.insert("token".to_owned(), TOKEN.into());
    });
    assert!(!format!("{:?}", session.request(&create())).contains(TOKEN));
    let on_this_computer = ("auth/token".to_owned(), FieldState::OnThisComputer);
    assert_eq!(states(&session), std::slice::from_ref(&on_this_computer));
    let changes = session.draft_differences(&create());
    let changes: Vec<_> = changes.iter().map(|change| change.field.as_str()).collect();
    assert_eq!(changes, ["auth/token"]);
    session.flush().unwrap();
    let (draft, secrets) = lab.draft_on_disk("main", &create()).unwrap();
    assert!(!draft.contains(TOKEN));
    assert_eq!(secrets[&field("auth/token")].expose(), TOKEN);

    assert!(is_saved(&session));
    let (document, secrets) = lab.on_disk(&create()).unwrap();
    assert_eq!(document, without_token());
    assert_eq!(secrets[&field("auth/token")].expose(), TOKEN);
    assert_eq!(states(&session), [on_this_computer]);
    assert!(session.document(&create()).unwrap().summary.draft.is_none());
    assert_eq!(token(&session).as_deref(), Some(TOKEN));
    assert!(lab.history_text().contains("auth/token"));
    assert!(!lab.history_text().contains(TOKEN));
}

#[test]
fn a_field_that_a_variable_fills_stays_in_yaml_and_drops_the_old_secret() {
    let lab = Lab::new([(create(), with_bearer("{{token}}"))]);
    let session = lab.open();
    let by_a_variable = FieldState::FilledByAVariable("{{token}}".to_owned());
    assert_eq!(states(&session)[0].1, by_a_variable);
    let slot = field("auth/token");
    let put = |text: &str| session.set_secret_field(&create(), &slot, SecretValue::new(text));
    put(TOKEN).unwrap();
    assert!(is_saved(&session));
    assert_eq!(lab.on_disk(&create()).unwrap().0, without_token());
    put(" {{token}} ").unwrap();
    assert_eq!(states(&session)[0].1, by_a_variable);
    assert!(is_saved(&session));
    let (document, secrets) = lab.on_disk(&create()).unwrap();
    assert_eq!(document, with_bearer("{{token}}"));
    assert!(secrets.is_empty(), "{secrets:?}");
}

#[test]
fn an_emptied_field_is_empty_before_and_after_the_save() {
    let lab = Lab::new([(create(), without_token())]);
    let session = lab.open();
    let slot = field("auth/token");
    let put = |text: &str| session.set_secret_field(&create(), &slot, SecretValue::new(text));
    put(TOKEN).unwrap();
    assert!(is_saved(&session));
    put("").unwrap();
    assert_eq!(states(&session)[0].1, FieldState::Empty);
    assert_eq!(token(&session), None);
    session.flush().unwrap();
    let again = lab.open();
    assert_eq!(states(&again)[0].1, FieldState::Empty);
    assert!(is_saved(&again));
    assert!(lab.on_disk(&create()).unwrap().1.is_empty());
    let unknown = again.set_secret_field(&create(), &field("auth/other"), SecretValue::new("a"));
    assert_eq!(unknown, Err(SessionError::NoSuchField(field("auth/other"))));
}

#[test]
fn an_emptied_field_stays_empty_when_another_branch_has_the_document() {
    let settings = r#""settings":{"proxy":{"custom":{"url":"http://p"}},
        "client_certificate":{"pfx":{"file":"c.pfx"}}}"#;
    let json = format!(r#"{{"url":"http://a.test","auth":{{"type":"bearer"}},{settings}}}"#);
    let empty = |slot: &str| (slot.to_owned(), FieldState::Empty);
    let slots = ["auth/token", "proxy/password", "certificate/pfx_passphrase"];
    let lab = Lab::new([(create(), request(&json))]);
    let session = lab.open();
    let put_everywhere = |text: &str| {
        for slot in slots {
            session
                .set_secret_field(&create(), &field(slot), SecretValue::new(text))
                .unwrap();
        }
    };
    put_everywhere(TOKEN);
    assert!(is_saved(&session));
    lab.workspace.git.put_on_another_branch(create());
    put_everywhere("");
    assert!(is_saved(&session));
    assert_eq!(states(&session), slots.map(empty));
    assert_eq!(token(&session), None);
    assert!(session.document(&create()).unwrap().summary.draft.is_none());
    assert_eq!(states(&lab.open()), slots.map(empty));
    let (_, secrets) = lab.on_disk(&create()).unwrap();
    assert!(secrets.values().all(|value| value.expose().is_empty()));

    put_everywhere("");
    assert!(session.document(&create()).unwrap().summary.draft.is_none());
    put_everywhere(TOKEN);
    assert!(is_saved(&session));
    assert_eq!(token(&session).as_deref(), Some(TOKEN));
}

#[test]
fn a_field_that_is_not_used_here_keeps_its_value_for_another_branch() {
    let slot = field("auth/token");
    type Edit = fn(&WorkspaceSession, &SecretSlot);
    let fills_it_with_a_variable: Edit = |session, slot| {
        for text in ["", "{{token}}"] {
            session
                .set_secret_field(&create(), slot, SecretValue::new(text))
                .unwrap();
        }
    };
    let types_a_variable_in_the_document: Edit = |session, slot| {
        session
            .set_secret_field(&create(), slot, SecretValue::new(""))
            .unwrap();
        change(session, |request| {
            let auth = request.auth.as_mut().unwrap();
            auth.0.insert("token".to_owned(), "{{token}}".into());
        });
    };
    let removes_the_auth: Edit = |session, _| change(session, |request| request.auth = None);
    for edit in [
        fills_it_with_a_variable,
        types_a_variable_in_the_document,
        removes_the_auth,
    ] {
        let lab = Lab::new([(create(), without_token())]);
        let session = lab.open();
        session
            .set_secret_field(&create(), &slot, SecretValue::new(TOKEN))
            .unwrap();
        assert!(is_saved(&session));
        lab.workspace.git.put_on_another_branch(create());
        edit(&session, &slot);
        assert!(is_saved(&session));
        let (_, secrets) = lab.on_disk(&create()).unwrap();
        assert_eq!(secrets[&slot].expose(), TOKEN);
    }
}

#[test]
fn a_look_at_another_kind_of_auth_keeps_what_was_typed() {
    let lab = Lab::new([(create(), without_token())]);
    let session = lab.open();
    let slot = field("auth/token");
    session
        .set_secret_field(&create(), &slot, SecretValue::new(TOKEN))
        .unwrap();
    let bearer = session.request(&create()).unwrap().auth;
    change(&session, |request| {
        request.auth = serde_json::from_str(r#"{"type":"basic","username":"ann"}"#).unwrap();
    });
    assert_eq!(states(&session)[0].1, FieldState::Empty);
    change(&session, |request| request.auth = bearer);
    assert_eq!(token(&session).as_deref(), Some(TOKEN));
    change(&session, |request| request.auth = None);
    assert!(is_saved(&session));
    assert!(lab.on_disk(&create()).unwrap().1.is_empty());
}

#[test]
fn a_token_written_in_yaml_by_hand_is_secret_everywhere_and_leaves_yaml_at_the_next_save() {
    let written = with_bearer(TOKEN);
    let lab = Lab::new([(create(), written), (dev(), environment(&[("note", "x")]))]);
    let session = lab.open();
    session.edit_variable(&dev(), set("note", TOKEN)).unwrap();
    let answers = Answers::default();
    let outcome = session.save(&dev(), &answers, &Actor::User).unwrap();
    assert!(
        matches!(outcome, SaveOutcome::NeedsAnswer(_)),
        "{outcome:?}"
    );
    change(&session, |request| request.method = "PUT".to_owned());
    assert!(is_saved(&session));
    let (document, secrets) = lab.on_disk(&create()).unwrap();
    assert!(!serde_json::to_string(&document).unwrap().contains(TOKEN));
    assert_eq!(secrets[&field("auth/token")].expose(), TOKEN);
    assert!(!lab.history_text().contains(TOKEN));
}

#[test]
fn the_passwords_of_a_proxy_and_a_certificate_leave_yaml_too() {
    let lab = Lab::new([(
        create(),
        request(
            r#"{"url":"http://a.test","settings":{"proxy":{"custom":{"url":"http://p","username":"ann","password":"red-fox-1"}},
                "client_certificate":{"pem":{"certificate":"c.pem","key":"k.pem","passphrase":"old-owl-2"}}}}"#,
        ),
    )]);
    let session = lab.open();
    change(&session, |request| request.method = "PUT".to_owned());
    assert!(is_saved(&session));
    let (document, secrets) = lab.on_disk(&create()).unwrap();
    let yaml = serde_json::to_string(&document).unwrap();
    assert!(
        !yaml.contains("red-fox-1") && !yaml.contains("old-owl-2"),
        "{yaml}"
    );
    assert_eq!(secrets[&field("proxy/password")].expose(), "red-fox-1");
    assert_eq!(
        secrets[&field("certificate/passphrase")].expose(),
        "old-owl-2"
    );
}

#[test]
fn a_secret_in_a_header_or_a_body_stops_the_save_and_offers_to_move() {
    let lab = Lab::new([(create(), without_token()), (dev(), environment(&[]))]);
    let session = lab.open();
    let key = "sk_live_51demoNOTREAL00000000";
    change(&session, |request| {
        request.headers.push(HeaderEntry::new("X-Key", key));
        request.body = Body::raw(RawLanguage::Json, format!("{{\"a\":\"{key}\"}}"));
    });
    let SaveOutcome::NeedsAnswer(findings) = save(&session) else {
        panic!("the guard asks");
    };
    assert_eq!(findings.len(), 2, "{findings:?}");
    let can_move = |remedy: &Remedy| matches!(remedy, Remedy::MoveToSecretVariable);
    assert!(
        findings.iter().all(|finding| can_move(&finding.remedy)),
        "{findings:?}"
    );
    session.flush().unwrap();
    let (draft, _) = lab.draft_on_disk("main", &create()).unwrap();
    assert!(!draft.contains(key));
    let again = lab.open();
    assert_eq!(again.request(&create()), session.request(&create()));
}

#[test]
fn the_kind_of_a_body_and_its_language_come_back_when_a_secret_has_the_same_text() {
    let lab = Lab::new([
        (create(), without_token()),
        (dev(), environment(&[("a", ""), ("b", "")])),
    ]);
    lab.put_secret(&dev(), "a", "form_data");
    lab.put_secret(&dev(), "b", "system");
    let session = lab.open();
    let row = FormRow {
        name: "qty".to_owned(),
        value: FormValue::Value("1".to_owned()),
        content_type: String::new(),
        enabled: true,
        description: String::new(),
        extra: Default::default(),
    };
    change(&session, |request| {
        request.settings.timeout_ms = 5;
        request.body = Body::FormData {
            rows: vec![row],
            extra: Default::default(),
        };
    });
    session.flush().unwrap();
    assert_eq!(lab.open().request(&create()), session.request(&create()));
    assert!(is_saved(&session));
}

#[test]
fn an_edit_of_a_variable_keeps_the_secret_of_the_auth_form() {
    let collection: DocPath = "collections/orders/collection.yaml".parse().unwrap();
    let json = r#"{"auth":{"type":"bearer"},"variables":[{"name":"a","value":"1"}]}"#;
    let group = Document::Collection(serde_json::from_str(json).unwrap());
    let session = Lab::new([(collection.clone(), group)]).open();
    let slot = field("auth/token");
    session
        .set_secret_field(&collection, &slot, SecretValue::new(TOKEN))
        .unwrap();
    session.edit_variable(&collection, set("a", "2")).unwrap();
    let kept = session.reveal_field(&collection, &slot).unwrap();
    assert_eq!(kept.expose(), TOKEN);
}

#[test]
fn a_draft_of_a_request_waits_on_its_own_branch() {
    let lab = Lab::new([(create(), without_token())]);
    let session = lab.open();
    let slot = field("auth/token");
    session
        .set_secret_field(&create(), &slot, SecretValue::new(TOKEN))
        .unwrap();
    lab.switch_git_to("other");
    assert_eq!(states(&session)[0].1, FieldState::Empty);
    assert_eq!(session.current_branch(), branch("other"));
    lab.switch_git_to("main");
    assert_eq!(token(&session).as_deref(), Some(TOKEN));
}

#[test]
fn a_field_that_was_open_during_a_switch_ends_on_the_branch_it_was_typed_on() {
    let lab = Lab::new([(create(), without_token())]);
    let session = lab.open();
    let slot = field("auth/token");
    let place = session.document(&create()).unwrap().place;
    let put = |text: &str| session.set_secret_field_at(&place, &slot, SecretValue::new(text));
    let use_method = |method: &str| {
        session.edit_document_at(&place, |document| {
            let Document::Request(request) = document else {
                panic!("a request is open");
            };
            request.method = method.to_owned();
        })
    };
    let method_at_the_place = || session.request_at(&place).unwrap().method;
    lab.switch_git_to("other");
    assert_eq!(method_at_the_place(), "POST");
    assert_eq!(put(TOKEN), Ok(Landed::OnTheBranchItCameFrom));
    assert_eq!(use_method("PUT"), Ok(Landed::OnTheBranchItCameFrom));
    assert_eq!(method_at_the_place(), "PUT");
    let unknown = field("auth/other");
    assert_eq!(
        session.set_secret_field_at(&place, &unknown, SecretValue::new("a")),
        Err(SessionError::NoSuchField(unknown))
    );
    assert_eq!(states(&session)[0].1, FieldState::Empty);
    assert_eq!(session.request(&create()).unwrap().method, "POST");
    session.flush().unwrap();
    assert_eq!(lab.draft_on_disk("other", &create()), None);
    let (draft, secrets) = lab.draft_on_disk("main", &create()).unwrap();
    assert!(draft.contains(r#""method":"PUT""#) && !draft.contains(TOKEN));
    assert_eq!(secrets[&slot].expose(), TOKEN);

    lab.switch_git_to("main");
    assert_eq!(token(&session).as_deref(), Some(TOKEN));
    assert_eq!(session.request(&create()).unwrap().method, "PUT");
    assert_eq!(put(""), Ok(Landed::OnTheShownBranch));
    assert_eq!(method_at_the_place(), "PUT");
    assert_eq!(use_method("POST"), Ok(Landed::OnTheShownBranch));
    assert_eq!(method_at_the_place(), "POST");
    assert_eq!(states(&session)[0].1, FieldState::Empty);
    assert!(session.document(&create()).unwrap().summary.draft.is_none());
}

#[test]
fn a_token_in_the_draft_of_another_branch_is_still_secret() {
    let lab = Lab::new([
        (create(), without_token()),
        (dev(), environment(&[("note", "x")])),
    ]);
    let session = lab.open();
    let slot = field("auth/token");
    session
        .set_secret_field(&create(), &slot, SecretValue::new(TOKEN))
        .unwrap();
    session.flush().unwrap();
    lab.switch_git_to("other");
    session.edit_variable(&dev(), set("note", TOKEN)).unwrap();
    let answers = Answers::default();
    let outcome = session.save(&dev(), &answers, &Actor::User).unwrap();
    let SaveOutcome::NeedsAnswer(findings) = outcome else {
        panic!("{outcome:?}");
    };
    let holder = findings[0].copy_of.clone().unwrap();
    assert_eq!(holder.document, create());
}

#[test]
fn a_request_changed_outside_is_read_again() {
    let lab = Lab::new([(create(), without_token())]);
    let session = lab.open();
    lab.edit_outside(&create(), with_bearer("{{token}}"));
    assert!(matches!(
        states(&session)[0].1,
        FieldState::FilledByAVariable(_)
    ));
    let gone = WatchEvent::DocumentsChanged(vec![create()]);
    lab.workspace.documents.delete_outside(&create());
    lab.workspace.watcher.send(&gone);
    assert_eq!(session.request(&create()), None);
}

fn log_in_with(session: &WorkspaceSession, kind: &str) {
    let auth = format!(r#"{{"type":"{kind}","username":"ann"}}"#);
    change(session, |request| {
        request.auth = serde_json::from_str(&auth).unwrap();
    });
}

fn put_password(session: &WorkspaceSession, text: &str) {
    let value = SecretValue::new(text);
    let slot = field("auth/password");
    session.set_secret_field(&create(), &slot, value).unwrap();
}

fn password(session: &WorkspaceSession) -> Option<String> {
    let value = session.reveal_field(&create(), &field("auth/password"));
    Some(value.ok()?.expose().to_owned())
}

const FIRST: &str = "made-up-first";
const SECOND: &str = "made-up-second";

#[test]
fn each_kind_of_auth_keeps_the_secret_typed_for_it() {
    let lab = Lab::new([(create(), without_token())]);
    let session = lab.open();
    log_in_with(&session, "basic");
    put_password(&session, FIRST);
    log_in_with(&session, "digest");
    assert_eq!(password(&session).as_deref(), Some(FIRST));
    put_password(&session, SECOND);
    log_in_with(&session, "basic");
    assert_eq!(password(&session).as_deref(), Some(FIRST));
    log_in_with(&session, "digest");
    assert_eq!(password(&session).as_deref(), Some(SECOND));
    put_password(&session, "");
    log_in_with(&session, "basic");
    log_in_with(&session, "digest");
    assert_eq!(password(&session), None);
}

#[test]
fn a_secret_left_with_its_kind_of_auth_outlives_a_look_at_the_saved_one() {
    let lab = Lab::new([(create(), without_token())]);
    let session = lab.open();
    log_in_with(&session, "basic");
    put_password(&session, FIRST);
    assert!(is_saved(&session));
    log_in_with(&session, "digest");
    put_password(&session, SECOND);
    log_in_with(&session, "basic");
    assert_eq!(password(&session).as_deref(), Some(FIRST));
    assert!(session.draft_differences(&create()).is_empty());
    log_in_with(&session, "digest");
    assert_eq!(password(&session).as_deref(), Some(SECOND));
}

#[test]
fn a_secret_left_with_its_kind_of_auth_is_still_known_as_a_secret() {
    for is_first_saved in [false, true] {
        let documents = [
            (create(), without_token()),
            (dev(), environment(&[("note", "x")])),
        ];
        let lab = Lab::new(documents);
        let session = lab.open();
        log_in_with(&session, "basic");
        put_password(&session, FIRST);
        if is_first_saved {
            assert!(is_saved(&session));
        }
        log_in_with(&session, "digest");
        put_password(&session, SECOND);
        log_in_with(&session, "basic");
        session.edit_variable(&dev(), set("note", SECOND)).unwrap();
        let answers = Answers::default();
        let outcome = session.save(&dev(), &answers, &Actor::User).unwrap();
        let is_asked = matches!(outcome, SaveOutcome::NeedsAnswer(_));
        assert!(is_asked, "{is_first_saved}: {outcome:?}");
    }
}

#[test]
fn a_new_secret_wins_over_the_one_left_with_its_kind_of_auth() {
    let lab = Lab::new([(create(), without_token())]);
    let session = lab.open();
    log_in_with(&session, "basic");
    put_password(&session, FIRST);
    log_in_with(&session, "digest");
    change(&session, |request| {
        let auth = format!(r#"{{"type":"basic","password":"{SECOND}"}}"#);
        request.auth = serde_json::from_str(&auth).unwrap();
    });
    assert_eq!(password(&session).as_deref(), Some(SECOND));
    log_in_with(&session, "digest");
    change(&session, |request| {
        let auth = r#"{"type":"basic","password":"{{shop_password}}"}"#;
        request.auth = serde_json::from_str(auth).unwrap();
    });
    let filled = FieldState::FilledByAVariable("{{shop_password}}".to_owned());
    assert_eq!(states(&session), [("auth/password".to_owned(), filled)]);
}

#[test]
fn a_secret_of_a_field_that_was_left_can_be_forgotten() {
    let lab = Lab::new([(create(), without_token())]);
    let session = lab.open();
    session
        .set_secret_field(&create(), &field("auth/token"), SecretValue::new(TOKEN))
        .unwrap();
    change(&session, |request| request.auth = None);
    session
        .set_secret_field(&create(), &field("auth/token"), SecretValue::new(""))
        .unwrap();
    change(&session, |request| {
        request.auth = serde_json::from_str(r#"{"type":"bearer"}"#).unwrap();
    });
    assert_eq!(token(&session), None);
}
