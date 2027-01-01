use std::path::Path;
use std::sync::Arc;

use pirap_application::ports::DocumentStore as _;
use pirap_application::ports::{Certificate, Proxy, SendOrder};
use pirap_application::save_guard::Answers;
use pirap_application::session::{
    AroundGroup, CertificatePart, GroupCounts, NewName, SaveOutcome, SecretPlace, SessionError,
    WorkspaceSession,
};
use pirap_application::testing::FakeSender;
use pirap_application::{FileUse, SendProblem};
use pirap_domain::request::Request;
use pirap_domain::{
    Actor, CertificateId, CertificateKind, DocPath, Document, Group, SecretSlot, SecretValue,
};

use crate::lab::{Lab, dev, environment, name};
use crate::sending::{collection, create, path, request, send_with};

fn outer() -> DocPath {
    path("collections/orders/new/folder.yaml")
}

fn group(json: &str) -> Group {
    serde_json::from_str(json).unwrap()
}

fn lab(of_the_request: &str, of_the_folder: &str, of_the_collection: &str) -> Lab {
    Lab::new([
        (create(), request(of_the_request)),
        (outer(), Document::Folder(group(of_the_folder))),
        (collection(), Document::Collection(group(of_the_collection))),
    ])
}

fn order_of(session: &WorkspaceSession) -> SendOrder {
    let sender = Arc::new(FakeSender::default());
    send_with(session, &sender).unwrap();
    sender.orders().remove(0)
}

fn headers_of(lab: &Lab) -> Vec<String> {
    let order = order_of(&lab.open());
    let headers = order.headers.iter();
    headers
        .map(|(name, value)| format!("{name}={value}"))
        .collect()
}

#[test]
fn a_header_comes_from_the_request_then_the_folder_then_the_collection() {
    let lab = lab(
        r#"{"url":"http://a.test","headers":[{"name":"x-request","value":"request"}]}"#,
        r#"{"headers":[{"name":"X-Request","value":"folder"},{"name":"x-folder","value":"old"},
                       {"name":"X-FOLDER","value":"folder"}]}"#,
        r#"{"headers":[{"name":"X-Request","value":"c"},{"name":"X-Folder","value":"c"},
                       {"name":"X-Tenant","value":"{{tenant}}"}],
            "variables":[{"name":"tenant","value":"shop"}]}"#,
    );
    assert_eq!(
        headers_of(&lab),
        ["x-request=request", "X-FOLDER=folder", "X-Tenant=shop"]
    );
}

#[test]
fn a_header_that_is_switched_off_nearer_is_not_sent() {
    let of_the_collection = r#"{"headers":[{"name":"X-Row","value":"1"},
        {"name":"X-Name","value":"{{missing}}"},{"name":"X-Folder","value":"1"},
        {"name":"X-Off","value":"1","enabled":false},{"name":"X-Left","value":"1"}]}"#;
    let lab = lab(
        r#"{"url":"http://a.test","added_headers_off":["x-name"],
            "headers":[{"name":"x-row","value":"","enabled":false}]}"#,
        r#"{"headers":[{"name":"x-folder","value":"","enabled":false}]}"#,
        of_the_collection,
    );
    assert_eq!(headers_of(&lab), ["X-Left=1"]);
}

#[test]
fn a_private_header_of_a_collection_is_as_private_as_one_of_the_request() {
    let lab = lab(
        r#"{"url":"http://a.test"}"#,
        "{}",
        r#"{"headers":[{"name":"X-Tenant","value":"{{pass}}"}],
            "variables":[{"name":"pass","secret":true}]}"#,
    );
    lab.put_secret(&collection(), "pass", "made-up-pass");
    let order = order_of(&lab.open());
    assert_eq!(order.private_headers, ["X-Tenant"]);
    assert!(!lab.history_text().contains("made-up-pass"));
}

fn proxy_of(session: &WorkspaceSession) -> String {
    match order_of(session).settings.proxy {
        Proxy::System => "system".to_owned(),
        Proxy::Off => "off".to_owned(),
        Proxy::Custom { url, password, .. } => format!("{url} {}", password.expose()),
    }
}

#[test]
fn the_proxy_of_the_nearest_level_that_has_one_is_used_with_its_own_password() {
    let own = |host: &str| format!(r#"{{"proxy":{{"custom":{{"url":"http://{host}"}}}}}}"#);
    let of_the_request =
        |proxy: &str| format!(r#"{{"url":"http://a.test","settings":{{"timeout_ms":1{proxy}}}}}"#);
    let from = |request: &str, folder: &str| {
        let session = lab(&of_the_request(request), folder, &own("c.test:1")).open();
        for (holder, password) in [
            (collection(), "of-c"),
            (outer(), "of-f"),
            (create(), "of-r"),
        ] {
            let fields = session.secret_fields(&holder);
            if !fields.is_empty() {
                let value = SecretValue::new(password);
                let slot = SecretSlot::proxy_password();
                session.set_secret_field(&holder, &slot, value).unwrap();
            }
        }
        proxy_of(&session)
    };
    assert_eq!(from("", "{}"), "http://c.test:1 of-c");
    assert_eq!(from("", &own("f.test:1")), "http://f.test:1 of-f");
    assert_eq!(from("", r#"{"proxy":"off"}"#), "off");
    assert_eq!(from(r#","proxy":"system""#, &own("f.test:1")), "system");
    let mine = r#","proxy":{"custom":{"url":"http://r.test:1"}}"#;
    assert_eq!(from(mine, &own("f.test:1")), "http://r.test:1 of-r");
}

#[test]
fn the_presets_of_the_nearest_group_fill_a_new_request_only() {
    let old = r#"{"url":"http://a.test"}"#;
    let lab = lab(
        old,
        r#"{"presets":{"url":"{{base}}/new"}}"#,
        r#"{"presets":{"kind":"http","method":"POST","url":"{{base}}/"}}"#,
    );
    let session = lab.open();
    let made = |into: &DocPath, title: &str| {
        let name = NewName::parse(title).unwrap();
        let path = session.create_request(into, &name, &Actor::User).unwrap();
        let (Document::Request(request), _) = lab.on_disk(&path).unwrap() else {
            panic!("a request is made");
        };
        (request.method, request.url)
    };
    let both = |method: &str, url: &str| (method.to_owned(), url.to_owned());
    assert_eq!(made(&outer(), "a"), both("POST", "{{base}}/new"));
    assert_eq!(made(&collection(), "b"), both("POST", "{{base}}/"));
    let (Document::Request(kept), _) = lab.on_disk(&create()).unwrap() else {
        panic!("the old request is a request");
    };
    assert_eq!(*kept, serde_json::from_str::<Request>(old).unwrap());
}

const ROWS: &str = r#"{"client_certificates":[
    {"id":"off","host":"pay.test","kind":"pfx","enabled":false},
    {"id":"pay","host":"pay.test","kind":"pem"},
    {"id":"again","host":"*.test","kind":"pfx"},
    {"id":"gone","host":"gone.example","kind":"pfx"}],
    "variables":[{"name":"host","value":"pay.test"}]}"#;

fn choose(lab: &Lab, session: &WorkspaceSession, row: &str, part: CertificatePart, file: &str) {
    lab.files.put(file, "x");
    let row = CertificateId::parse(row).unwrap();
    session
        .choose_certificate_file(&collection(), &row, part, Path::new(file))
        .unwrap();
}

fn certificate_for(url: &str, settings: &str) -> Result<String, SendProblem> {
    let of_the_request = format!(r#"{{"url":"{url}","settings":{{{settings}}}}}"#);
    let lab = lab(&of_the_request, "{}", ROWS);
    let session = lab.open();
    let pem = [
        (CertificatePart::Certificate, "/keys/pay.pem"),
        (CertificatePart::Key, "/keys/pay.key"),
    ];
    for (part, file) in pem {
        choose(&lab, &session, "pay", part, file);
    }
    choose(
        &lab,
        &session,
        "again",
        CertificatePart::Pfx,
        "/keys/any.p12",
    );
    lab.files.put("/keys/own.p12", "x");
    session
        .choose_file(FileUse::Certificate, Path::new("/keys/own.p12"))
        .unwrap();
    let slot = SecretSlot::certificate_of_a_row(&CertificateId::parse("pay").unwrap());
    let words = SecretValue::new("made-up-words");
    session
        .set_secret_field(&collection(), &slot, words)
        .unwrap();
    let sender = Arc::new(FakeSender::default());
    if let Err(problem) = send_with(&session, &sender) {
        assert!(sender.orders().is_empty());
        return Err(problem);
    }
    assert!(!lab.history_text().contains("made-up-words"));
    Ok(
        match sender.orders().remove(0).settings.client_certificate {
            None => "none".to_owned(),
            Some(Certificate::Pem {
                certificate,
                key,
                passphrase,
            }) => format!(
                "{} {} {}",
                certificate.display(),
                key.display(),
                passphrase.expose()
            ),
            Some(Certificate::Pfx { file, .. }) => file.display().to_string(),
        },
    )
}

#[test]
fn the_topmost_certificate_row_of_the_host_is_used_over_https() {
    let pay = "/keys/pay.pem /keys/pay.key made-up-words";
    for (url, used) in [
        ("https://pay.test/x", pay),
        ("https://{{host}}/x", pay),
        ("http://pay.test/x", "none"),
        ("https://a.pay.test/x", "/keys/any.p12"),
        ("https://other.example/x", "none"),
    ] {
        assert_eq!(certificate_for(url, "").unwrap(), used, "{url}");
    }
}

#[test]
fn the_certificate_of_the_request_goes_before_a_row() {
    let own = r#""client_certificate":{"pfx":{"file":"/keys/own.p12"}}"#;
    let used = certificate_for("https://pay.test/x", own).unwrap();
    assert_eq!(used, "/keys/own.p12");
}

#[test]
fn a_row_without_its_files_stops_only_requests_to_its_host() {
    let missing = SendProblem::NoCertificateFiles {
        collection: collection(),
        host: "gone.example".to_owned(),
    };
    let refused = certificate_for("https://gone.example/x", "").unwrap_err();
    assert_eq!(refused, missing);
}

#[test]
fn a_change_to_a_collection_is_a_draft_until_it_is_saved() {
    let lab = lab("{}", "{}", "{}");
    let session = lab.open();
    session
        .edit_group(&collection(), |group| {
            "1.4.0".clone_into(&mut group.version)
        })
        .unwrap();
    assert_eq!(session.group(&collection()).unwrap().version, "1.4.0");
    let (on_disk, _) = lab.on_disk(&collection()).unwrap();
    assert_eq!(on_disk, Document::Collection(Group::default()));
    assert_eq!(session.group(&create()), None);
}

#[test]
fn a_group_tells_what_is_in_it_and_what_comes_from_above() {
    let of_the_collection = r#"{"name":"Orders","auth":{"type":"bearer","token":"{{t}}"},
        "headers":[{"name":"Accept","value":"a"},{"name":"X-Tenant","value":"b"},
                   {"name":"X-Off","value":"c","enabled":false}],
        "variables":[{"name":"url","value":"1"},{"name":"mine","value":"2"}]}"#;
    let inner = path("collections/orders/new/deep/folder.yaml");
    let lab = Lab::new([
        (create(), request("{}")),
        (
            path("collections/orders/own.yaml"),
            request(r#"{"auth":{"type":"none"}}"#),
        ),
        (path("collections/orders/list.yaml"), request("{}")),
        (path("collections/other/list.yaml"), request("{}")),
        (
            path("collections/other/collection.yaml"),
            Document::Collection(group("{}")),
        ),
        (
            outer(),
            Document::Folder(group(r#"{"headers":[{"name":"accept","value":"f"}]}"#)),
        ),
        (inner.clone(), Document::Folder(group("{}"))),
        (collection(), Document::Collection(group(of_the_collection))),
        (dev(), environment(&[("url", "3")])),
    ]);
    let session = lab.open();
    session
        .switch_environment(Some(&dev()), &Actor::User)
        .unwrap();
    let of_the_collection = session.around_group(&collection()).unwrap();
    let counts = GroupCounts {
        requests: 3,
        folders: 2,
        environments: 1,
        variables: 2,
        requests_with_its_auth: 2,
    };
    assert_eq!(of_the_collection.counts, counts);
    assert_eq!(of_the_collection.auth_above, None);
    let covered = of_the_collection.covered_by_the_environment;
    assert_eq!(covered, [name("url")].into());

    let of_the_folder = session.around_group(&outer()).unwrap();
    assert_eq!(of_the_folder.counts.requests, 1);
    assert_eq!(of_the_folder.auth_above.as_ref().unwrap().title, "Orders");
    let names = |around: AroundGroup| -> Vec<String> {
        let above = around.headers_above.into_iter();
        above.map(|one| one.name).collect()
    };
    assert_eq!(names(of_the_folder), ["X-Tenant"]);
    let of_the_inner_folder = session.around_group(&inner).unwrap();
    assert_eq!(names(of_the_inner_folder), ["accept", "X-Tenant"]);
    assert_eq!(session.around_group(&create()), None);
}

#[test]
fn every_secret_of_a_collection_and_its_folders_is_listed_with_its_place() {
    let lab = lab(
        r#"{"auth":{"type":"bearer","token":""}}"#,
        r#"{"name":"Refunds","variables":[{"name":"refund_key","secret":true}]}"#,
        r#"{"name":"Orders","auth":{"type":"bearer","token":"{{key}}"},
            "proxy":{"custom":{"url":"http://p.test"}},
            "client_certificates":[{"id":"pay","host":"pay.test","kind":"pem"}],
            "variables":[{"name":"key","secret":true},{"name":"plain","value":"1"}]}"#,
    );
    lab.put_secret(&collection(), "key", "made-up-key");
    let session = lab.open();
    let listed = || -> Vec<(String, String, bool)> {
        let secrets = session.secrets_of_a_collection(&collection()).into_iter();
        secrets
            .map(|secret| (secret.title, secret.slot.to_string(), secret.is_here))
            .collect()
    };
    let expected = |password: bool| {
        [
            ("Orders", "variables/key", true),
            ("Orders", "proxy/password", password),
            ("Orders", "certificate/pay", false),
            ("Refunds", "variables/refund_key", false),
        ]
        .map(|(title, slot, is_here)| (title.to_owned(), slot.to_owned(), is_here))
    };
    assert_eq!(listed(), expected(false));
    let of_the_row = &session.secrets_of_a_collection(&collection())[2];
    let place = SecretPlace::Certificate {
        id: CertificateId::parse("pay").unwrap(),
        host: "pay.test".to_owned(),
    };
    assert_eq!(of_the_row.place, place);

    let value = SecretValue::new("made-up-password");
    session
        .set_secret_field(&collection(), &SecretSlot::proxy_password(), value)
        .unwrap();
    assert_eq!(listed(), expected(true));
}

#[test]
fn the_files_of_each_certificate_row_say_whether_they_are_on_this_computer() {
    let lab = lab("{}", "{}", ROWS);
    let session = lab.open();
    choose(
        &lab,
        &session,
        "again",
        CertificatePart::Pfx,
        "/keys/any.p12",
    );
    choose(
        &lab,
        &session,
        "pay",
        CertificatePart::Certificate,
        "/keys/pay.pem",
    );
    let here = || -> Vec<(String, bool)> {
        let rows = session
            .certificate_files(&collection())
            .unwrap()
            .into_iter();
        rows.map(|row| (row.id.to_string(), row.are_here)).collect()
    };
    let expected = |pay: bool| {
        [
            ("off", false),
            ("pay", pay),
            ("again", true),
            ("gone", false),
        ]
        .map(|(id, is_here)| (id.to_owned(), is_here))
    };
    assert_eq!(here(), expected(false));
    choose(&lab, &session, "pay", CertificatePart::Key, "/keys/pay.key");
    assert_eq!(here(), expected(true));
}

#[test]
fn a_new_request_takes_each_preset_from_the_nearest_saved_group() {
    let lab = lab(
        "{}",
        r#"{"name":"Refunds","presets":{"method":" ","url":"{{refunds}}/"}}"#,
        r#"{"name":"Orders","presets":{"method":"POST","url":"{{orders}}/"}}"#,
    );
    let session = lab.open();
    session
        .edit_group(&outer(), |group| {
            group.presets.method = Some("PUT".to_owned());
        })
        .unwrap();
    let told = session.presets_for_new_requests(&outer());
    let (method, url) = (told.method.unwrap(), told.url.unwrap());
    assert_eq!((&*method.value, &*method.title), ("POST", "Orders"));
    assert_eq!((&*url.value, &*url.title), ("{{refunds}}/", "Refunds"));
    let above = session.around_group(&outer()).unwrap().presets_above;
    assert_eq!(above.url.unwrap().value, "{{orders}}/");

    let title = NewName::parse("Pay back").unwrap();
    let made = session
        .create_request(&outer(), &title, &Actor::User)
        .unwrap();
    let (Document::Request(made), _) = lab.on_disk(&made).unwrap() else {
        panic!("not a request");
    };
    assert_eq!((made.method, made.url), (method.value, url.value));
}

#[test]
fn a_folder_tells_which_proxy_it_takes_from_above() {
    let above = |of_the_collection: &str| {
        let lab = lab("{}", r#"{"proxy":"off"}"#, of_the_collection);
        let around = lab.open().around_group(&outer()).unwrap();
        around.proxy_above.map(|above| (above.title, above.proxy))
    };
    let proxy = pirap_domain::request::ProxyChoice::Off;
    assert_eq!(
        above(r#"{"name":"Orders","proxy":"off"}"#),
        Some(("Orders".to_owned(), proxy))
    );
    assert_eq!(above(r#"{"name":"Orders"}"#), None);
}

#[test]
fn a_collection_without_auth_gives_its_folders_none_to_tell() {
    let lab = lab("{}", "{}", r#"{"auth":{"type":"none"}}"#);
    let around = lab.open().around_group(&outer()).unwrap();
    assert_eq!(around.auth_above, None);
}

fn row_ids(session: &WorkspaceSession) -> Vec<String> {
    let group = session.group(&collection()).unwrap();
    let rows = group.client_certificates.iter();
    rows.map(|row| row.id.to_string()).collect()
}

#[test]
fn a_certificate_row_is_added_moved_and_kept_as_a_draft() {
    let lab = lab("{}", "{}", ROWS);
    let session = lab.open();
    let kind = CertificateKind::Pem;
    let first = session.add_certificate_row(&collection(), kind).unwrap();
    let second = session.add_certificate_row(&collection(), kind).unwrap();
    let (first, second) = (first.to_string(), second.to_string());
    assert_eq!(
        row_ids(&session),
        ["off", "pay", "again", "gone", &*first, &*second]
    );
    let pay = CertificateId::parse("pay").unwrap();
    let to = |place: usize| {
        session
            .move_certificate_row(&collection(), &pay, place)
            .unwrap();
        row_ids(&session)
    };
    assert_eq!(to(0)[..2], ["pay", "off"]);
    assert_eq!(to(2)[..3], ["off", "again", "pay"]);
    assert_eq!(to(99).last().unwrap(), "pay");
    let (on_disk, _) = lab.on_disk(&collection()).unwrap();
    assert_eq!(on_disk, Document::Collection(group(ROWS)));
    let in_a_folder = session.add_certificate_row(&outer(), kind);
    assert_eq!(in_a_folder, Err(SessionError::NotOpen(outer())));
}

#[test]
fn a_certificate_row_that_is_removed_takes_its_paths_and_its_passphrase_with_it() {
    let lab = lab("{}", "{}", ROWS);
    let session = lab.open();
    let pay = CertificateId::parse("pay").unwrap();
    let again = CertificateId::parse("again").unwrap();
    let save = || {
        let saved = session.save(&collection(), &Answers::default(), &Actor::User);
        assert!(matches!(saved, Ok(SaveOutcome::Saved { .. })), "{saved:?}");
    };
    for row in [&pay, &again] {
        let slot = SecretSlot::certificate_of_a_row(row);
        let value = SecretValue::new(format!("made-up-{row}"));
        session
            .set_secret_field(&collection(), &slot, value)
            .unwrap();
    }
    save();
    choose(
        &lab,
        &session,
        "pay",
        CertificatePart::Certificate,
        "/keys/pay.pem",
    );
    choose(
        &lab,
        &session,
        "again",
        CertificatePart::Pfx,
        "/keys/any.p12",
    );

    session.remove_certificate_row(&collection(), &pay).unwrap();
    save();

    assert_eq!(row_ids(&session), ["off", "again", "gone"]);
    let (_, secrets) = lab.on_disk(&collection()).unwrap();
    let slots: Vec<String> = secrets.keys().map(ToString::to_string).collect();
    assert_eq!(slots, ["certificate/again"]);
    let paths = lab
        .workspace
        .documents
        .load_certificates(&collection())
        .unwrap();
    assert_eq!(paths.keys().collect::<Vec<_>>(), [&again]);
}

fn rows_with_paths(lab: &Lab) -> Vec<String> {
    let documents = &lab.workspace.documents;
    let paths = documents.load_certificates(&collection()).unwrap();
    paths.keys().map(ToString::to_string).collect()
}

#[test]
fn a_certificate_row_that_returns_when_the_draft_is_discarded_still_has_its_files() {
    let lab = lab("{}", "{}", ROWS);
    let session = lab.open();
    let again = CertificateId::parse("again").unwrap();
    choose(
        &lab,
        &session,
        "again",
        CertificatePart::Pfx,
        "/keys/any.p12",
    );

    session
        .remove_certificate_row(&collection(), &again)
        .unwrap();
    session.discard_draft(&collection(), &Actor::User).unwrap();

    let rows = session.certificate_files(&collection()).unwrap();
    let back = rows.iter().find(|row| row.id == again).unwrap();
    assert!(back.are_here, "{back:?}");
}

#[test]
fn a_certificate_row_that_is_removed_keeps_its_paths_while_another_branch_has_the_collection() {
    let lab = lab("{}", "{}", ROWS);
    lab.workspace.git.put_on_another_branch(collection());
    let session = lab.open();
    choose(
        &lab,
        &session,
        "again",
        CertificatePart::Pfx,
        "/keys/any.p12",
    );
    let again = CertificateId::parse("again").unwrap();

    session
        .remove_certificate_row(&collection(), &again)
        .unwrap();
    let saved = session.save(&collection(), &Answers::default(), &Actor::User);

    assert!(matches!(saved, Ok(SaveOutcome::Saved { .. })), "{saved:?}");
    assert!(!row_ids(&session).contains(&"again".to_owned()));
    assert_eq!(rows_with_paths(&lab), ["again"]);
}

#[test]
fn a_certificate_row_that_was_never_saved_loses_its_files_when_it_is_removed() {
    let lab = lab("{}", "{}", ROWS);
    let session = lab.open();
    let added = session
        .add_certificate_row(&collection(), CertificateKind::Pfx)
        .unwrap();
    choose(
        &lab,
        &session,
        added.as_str(),
        CertificatePart::Pfx,
        "/keys/new.p12",
    );
    assert_eq!(rows_with_paths(&lab), [added.to_string()]);

    session
        .remove_certificate_row(&collection(), &added)
        .unwrap();

    assert_eq!(rows_with_paths(&lab), Vec::<String>::new());
}

#[test]
fn a_certificate_row_that_is_back_before_its_files_are_forgotten_keeps_them() {
    let lab = lab("{}", "{}", ROWS);
    let session = lab.open();
    let added = session
        .add_certificate_row(&collection(), CertificateKind::Pfx)
        .unwrap();
    choose(
        &lab,
        &session,
        added.as_str(),
        CertificatePart::Pfx,
        "/keys/new.p12",
    );
    let before = Document::Collection(session.group(&collection()).unwrap());

    let gone = session
        .take_out_certificate_row(&collection(), &added)
        .unwrap()
        .unwrap();
    session
        .edit_document(&collection(), |document| *document = before)
        .unwrap();
    session.forget_the_files_of(&gone).unwrap();

    assert_eq!(rows_with_paths(&lab), [added.to_string()]);
}

#[test]
fn the_names_with_a_value_on_a_group_include_its_own_variables() {
    let lab = Lab::new([
        (
            collection(),
            Document::Collection(group(
                r#"{"variables":[{"name":"of_the_collection","value":"1"}]}"#,
            )),
        ),
        (
            outer(),
            Document::Folder(group(
                r#"{"variables":[{"name":"of_the_folder","value":"2"}]}"#,
            )),
        ),
    ]);
    let session = lab.open();
    let names = |path: &DocPath| session.around_group(path).unwrap().names;
    let (above, own) = (name("of_the_collection"), name("of_the_folder"));
    assert!(names(&outer()).contains(&above) && names(&outer()).contains(&own));
    assert!(names(&collection()).contains(&above) && !names(&collection()).contains(&own));
}

#[test]
fn a_passphrase_typed_in_one_of_two_rows_with_the_same_id_is_not_saved_in_the_document() {
    for (first, second) in [
        ("", "off"),
        ("", "./made-up-words"),
        ("", "made-up-words"),
        ("./made-up-words", ""),
        ("./made-up-words", "{{pass}}"),
        ("{{pass}}", "./made-up-words"),
        ("", ""),
    ] {
        let rows = format!(
            r#"{{"client_certificates":[
                {{"id":"c1","host":"a.test","kind":"pem","passphrase":"{first}"}},
                {{"id":"c1","host":"b.test","kind":"pfx","passphrase":"{second}"}}]}}"#
        );
        let lab = lab("{}", "{}", &rows);
        let session = lab.open();
        let rename = |document: &mut Document| {
            if let Document::Collection(group) = document {
                group.name = "Orders".to_owned();
            }
        };
        session.edit_document(&collection(), rename).unwrap();
        let saved = session.save(&collection(), &Answers::default(), &Actor::User);
        assert!(matches!(saved, Ok(SaveOutcome::Saved { .. })), "{saved:?}");
        let (document, secrets) = lab.on_disk(&collection()).unwrap();
        let fields = document.secret_fields();
        assert!(fields.iter().all(|field| field.text.is_none()));
        let typed = [first, second]
            .into_iter()
            .find(|text| !text.is_empty() && !text.starts_with('{'));
        assert_eq!(secrets.values().next().map(SecretValue::expose), typed);
    }
}
