use std::path::PathBuf;

use gpui_kit::TestAppContext;
use pirap_application::ports::{DocumentStore as _, SendError};
use pirap_domain::HeaderEntry;
use pirap_domain::request::{Body, BodyKind, FormRow, FormValue, GraphQl, RawLanguage, Request};

use crate::common::Opened;
use crate::common::requests::{in_orders, request, shop_with};
use crate::common::server::SlowServer;
use crate::common::shop::{Shop, head};
use crate::script::with_variables;
use crate::{BODY, PARAMS, open_list, shop, wait};

const NONE: usize = 0;
const FORM: usize = 1;
const URLENCODED: usize = 2;
const RAW: usize = 3;
const BINARY: usize = 4;
const GRAPHQL: usize = 5;

#[derive(Clone, Copy, PartialEq)]
enum With {
    Mouse,
    Keyboard,
}

impl Opened<'_> {
    fn tab_until(&mut self, what: &str, is_there: impl Fn(&mut Self) -> bool) {
        for _ in 0..80 {
            if is_there(self) {
                return;
            }
            self.press("tab");
        }
        panic!("the keyboard never reaches {what}");
    }

    fn choose_in(&mut self, dropdown: &'static str, choice: usize, with: With) {
        if with == With::Mouse {
            self.pick(dropdown, choice);
            return;
        }
        self.tab_until(dropdown, |app| app.is_focused(dropdown));
        self.press("down");
        self.press("home");
        for _ in 0..choice {
            self.press("down");
        }
        self.press("enter");
    }

    fn fill(&mut self, label: &str, text: &str, with: With) {
        if with == With::Mouse {
            self.write_in(label, text);
            return;
        }
        self.tab_until(label, |app| app.labelled(label).focused() == Some(true));
        self.replace(text);
    }

    fn leave_an_editor(&mut self, with: With) {
        if with == With::Keyboard {
            self.press("escape");
        }
    }

    fn act_on(&mut self, label: &str, with: With) {
        if with == With::Mouse {
            self.click_label(label);
            return;
        }
        self.tab_until(label, |app| app.labelled(label).focused() == Some(true));
        self.press("space");
    }

    fn kind(&mut self) -> BodyKind {
        self.request().body.kind()
    }

    pub(super) fn editor(&mut self, name: &str) -> String {
        let marked = [
            format!("{name}. "),
            format!("{name}, no value"),
            format!("{name}, line"),
        ];
        let found = self
            .labels()
            .into_iter()
            .find(|label| label == name || marked.iter().any(|start| label.starts_with(start)));
        found.unwrap_or_else(|| panic!("no editor {name}: {:?}", self.labels()))
    }

    fn fill_editor(&mut self, name: &str, text: &str, with: With) {
        let label = self.editor(name);
        self.fill(&label, text, with);
        self.leave_an_editor(with);
    }

    fn shown_in_editor(&mut self, name: &str) -> String {
        let label = self.editor(name);
        self.shown_in(&label)
    }

    fn turn_row_into(&mut self, now: &str, choice: usize, with: With) {
        self.act_on(&format!("Type, row 1: {now}"), with);
        if with == With::Mouse {
            self.click(("choice", choice));
            return;
        }
        self.press("home");
        for _ in 0..choice {
            self.press("down");
        }
        self.press("enter");
    }

    fn pick_the_file(&mut self, file: Option<PathBuf>) {
        assert!(self.cx.did_prompt_for_paths(), "no File chooser is open");
        self.cx
            .simulate_path_prompt_response(|_| file.map(|file| vec![file]));
        self.settle();
    }

    fn form_rows(&mut self) -> Vec<FormRow> {
        match self.request().body {
            Body::FormData { rows, .. } => rows,
            other => panic!("not a form: {other:?}"),
        }
    }

    fn raw_body(&mut self) -> (RawLanguage, String) {
        match self.request().body {
            Body::Raw { language, text, .. } => (language, text),
            other => panic!("not raw: {other:?}"),
        }
    }

    fn content_type_headers(&mut self) -> Vec<String> {
        let headers = self.request().headers.into_iter();
        headers
            .filter(|header| header.name == "Content-Type")
            .map(|header| header.value)
            .collect()
    }

    fn leave_and_return(&mut self) {
        self.section(PARAMS);
        self.section(BODY);
    }
}

fn file_in(shop: &Shop, name: &str) -> PathBuf {
    let file = shop.root.as_path().join(name);
    shop.fakes.files.put(file.clone(), "made-up content");
    file
}

fn open_body<'a>(shop: &Shop, cx: &'a mut TestAppContext) -> Opened<'a> {
    let mut app = open_list(shop, cx);
    app.section(BODY);
    app
}

fn with_body(body: Body) -> Request {
    Request {
        body,
        ..request("List", "GET")
    }
}

fn a_form_with_a_file(file: &str) -> Request {
    with_body(Body::FormData {
        rows: vec![FormRow {
            name: "slip".to_owned(),
            value: FormValue::Attached(file.to_owned()),
            content_type: String::new(),
            enabled: true,
            description: String::new(),
            extra: Default::default(),
        }],
        extra: Default::default(),
    })
}

fn every_kind_keeps_what_was_typed(with: With, cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_body(&shop, cx);
    assert_eq!(app.kind(), BodyKind::None);
    assert!(app.says("This request has no body."), "{:?}", app.texts());

    app.choose_in("body-kind", RAW, with);
    app.fill_editor("Body", "{{base_url}}", with);
    assert_eq!(app.raw_body().1, "{{base_url}}");
    assert_eq!(app.section_name(BODY), "Body, filled in");

    app.choose_in("body-kind", URLENCODED, with);
    app.fill("Key, row 1", "amount", with);
    app.fill("Value, row 1", "{{base_url}}", with);

    app.choose_in("body-kind", GRAPHQL, with);
    app.fill_editor("Query", "query One { a }", with);
    app.fill_editor("Variables", "{{base_url}}", with);
    app.fill("Operation name", "One{{base_url}}", with);

    app.choose_in("body-kind", NONE, with);
    assert_eq!(app.kind(), BodyKind::None);

    app.choose_in("body-kind", RAW, with);
    assert_eq!(app.raw_body().1, "{{base_url}}");
    assert_eq!(app.shown_in_editor("Body"), "{{base_url}}");

    app.choose_in("body-kind", URLENCODED, with);
    assert_eq!(app.shown_in("Key, row 1"), "amount");
    assert_eq!(app.shown_in_editor("Value, row 1"), "{{base_url}}");

    app.choose_in("body-kind", FORM, with);
    assert_eq!(app.shown_in("Key, row 1"), "amount");
    let rows = app.form_rows();
    assert_eq!(rows[0].value, FormValue::Value("{{base_url}}".to_owned()));

    app.choose_in("body-kind", GRAPHQL, with);
    assert_eq!(app.shown_in_editor("Query"), "query One { a }");
    assert_eq!(app.shown_in_editor("Variables"), "{{base_url}}");
    assert_eq!(app.shown_in_editor("Operation name"), "One{{base_url}}");
    let Body::GraphQl(graphql) = app.request().body else {
        panic!("not GraphQL");
    };
    assert_eq!(graphql.query, "query One { a }");
    assert_eq!(graphql.variables, "{{base_url}}");
    assert_eq!(graphql.operation, "One{{base_url}}");
}

#[gpui_kit::test]
fn every_kind_keeps_what_was_typed_by_mouse(cx: &mut TestAppContext) {
    every_kind_keeps_what_was_typed(With::Mouse, cx);
}

#[gpui_kit::test]
fn every_kind_keeps_what_was_typed_by_keyboard(cx: &mut TestAppContext) {
    every_kind_keeps_what_was_typed(With::Keyboard, cx);
}

fn raw_has_a_language_and_format(with: With, cx: &mut TestAppContext) {
    let shop = shop(with_body(Body::Raw {
        language: RawLanguage::Json,
        text: "{\"a\":1}".to_owned(),
        extra: Default::default(),
    }));
    let mut app = open_body(&shop, cx);
    app.act_on("Format", with);
    assert_eq!(app.raw_body().1, "{\n  \"a\": 1\n}");

    app.fill_editor("Body", "{\n\"a\": }", with);
    app.act_on("Format", with);
    let broken = "Line 2: The JSON is wrong here";
    assert!(app.says(broken), "{:?}", app.texts());
    assert_eq!(app.raw_body().1, "{\n\"a\": }");
    app.fill_editor("Body", "{}", with);
    assert!(!app.says(broken), "{:?}", app.texts());

    app.choose_in("body-language", 1, with);
    assert_eq!(app.raw_body(), (RawLanguage::Text, "{}".to_owned()));
    assert!(!app.has("body-format"));
    app.choose_in("body-language", 0, with);
    assert!(app.has("body-format"));
}

#[gpui_kit::test]
fn raw_has_a_language_and_format_by_mouse(cx: &mut TestAppContext) {
    raw_has_a_language_and_format(With::Mouse, cx);
}

#[gpui_kit::test]
fn raw_has_a_language_and_format_by_keyboard(cx: &mut TestAppContext) {
    raw_has_a_language_and_format(With::Keyboard, cx);
}

fn the_content_type_follows_the_kind_and_can_be_changed(with: With, cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_body(&shop, cx);
    assert!(!app.has("body-content-type"));
    let kinds = [
        (FORM, "multipart/form-data"),
        (URLENCODED, "application/x-www-form-urlencoded"),
        (RAW, "application/json"),
        (BINARY, "Automatic"),
        (GRAPHQL, "application/json"),
    ];
    for (kind, said) in kinds {
        app.choose_in("body-kind", kind, with);
        let hints = app.placeholders();
        assert!(hints.iter().any(|one| one == said), "{said}: {hints:?}");
        assert!(app.content_type_headers().is_empty());
    }
    app.fill("Content-Type", "text/{{base_url}}", with);
    assert_eq!(app.content_type_headers(), ["text/{{base_url}}"]);
    app.replace("");
    app.press("backspace");
    assert!(app.content_type_headers().is_empty());
}

#[gpui_kit::test]
fn the_content_type_follows_the_kind_and_can_be_changed_by_mouse(cx: &mut TestAppContext) {
    the_content_type_follows_the_kind_and_can_be_changed(With::Mouse, cx);
}

#[gpui_kit::test]
fn the_content_type_follows_the_kind_and_can_be_changed_by_keyboard(cx: &mut TestAppContext) {
    the_content_type_follows_the_kind_and_can_be_changed(With::Keyboard, cx);
}

fn a_form_row_holds_text_or_a_chosen_file(with: With, cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let first = file_in(&shop, "files/slip.pdf");
    let second = file_in(&shop, "files/other.pdf");
    let mut app = open_body(&shop, cx);
    app.choose_in("body-kind", FORM, with);
    app.fill("Key, row 1", "slip", with);
    app.fill("Value, row 1", "typed", with);
    assert_eq!(
        app.form_rows()[0].value,
        FormValue::Value("typed".to_owned())
    );

    app.turn_row_into("Text", 1, with);
    assert_eq!(app.form_rows()[0].value, FormValue::Attached(String::new()));

    app.turn_row_into("File", 0, with);
    assert_eq!(
        app.form_rows()[0].value,
        FormValue::Value("typed".to_owned())
    );
    app.turn_row_into("Text", 1, with);

    app.act_on("Choose file", with);
    app.pick_the_file(None);
    assert_eq!(app.form_rows()[0].value, FormValue::Attached(String::new()));

    app.act_on("Choose file", with);
    app.pick_the_file(Some(first));
    let chosen = FormValue::Attached("files/slip.pdf".to_owned());
    wait(&mut app, "the file is in the row", |app| {
        app.form_rows()[0].value == chosen
    });

    app.act_on("files/slip.pdf, choose another file", with);
    app.pick_the_file(Some(second));
    let chosen = FormValue::Attached("files/other.pdf".to_owned());
    wait(&mut app, "the other file is in the row", |app| {
        app.form_rows()[0].value == chosen
    });

    app.choose_in("body-kind", RAW, with);
    app.choose_in("body-kind", FORM, with);
    assert_eq!(app.form_rows()[0].value, chosen);

    app.turn_row_into("File", 0, with);
    assert_eq!(
        app.form_rows()[0].value,
        FormValue::Value("typed".to_owned())
    );
    assert_eq!(app.shown_in_editor("Value, row 1"), "typed");
}

#[gpui_kit::test]
fn a_form_row_holds_text_or_a_chosen_file_by_mouse(cx: &mut TestAppContext) {
    a_form_row_holds_text_or_a_chosen_file(With::Mouse, cx);
}

#[gpui_kit::test]
fn a_form_row_holds_text_or_a_chosen_file_by_keyboard(cx: &mut TestAppContext) {
    a_form_row_holds_text_or_a_chosen_file(With::Keyboard, cx);
}

fn a_form_file_not_chosen_here_is_said_and_chosen(with: With, cx: &mut TestAppContext) {
    let shop = shop(a_form_with_a_file("files/slip.pdf"));
    let mine = file_in(&shop, "files/slip.pdf");
    let mut app = open_body(&shop, cx);
    let said = "files/slip.pdf has not been chosen on this Mac";
    wait(&mut app, "the notice is shown", |app| app.says(said));
    app.act_on(&format!("Choose file: {said}"), with);
    app.pick_the_file(Some(mine));
    wait(&mut app, "the notice is gone", |app| !app.says(said));
}

#[gpui_kit::test]
fn a_form_file_not_chosen_here_is_said_and_chosen_by_mouse(cx: &mut TestAppContext) {
    a_form_file_not_chosen_here_is_said_and_chosen(With::Mouse, cx);
}

#[gpui_kit::test]
fn a_form_file_not_chosen_here_is_said_and_chosen_by_keyboard(cx: &mut TestAppContext) {
    a_form_file_not_chosen_here_is_said_and_chosen(With::Keyboard, cx);
}

#[gpui_kit::test]
fn a_file_of_another_mac_is_named_without_its_folders(cx: &mut TestAppContext) {
    let shop = shop(a_form_with_a_file("/other/mac/slip.pdf"));
    let mine = file_in(&shop, "files/slip.pdf");
    let mut app = open_body(&shop, cx);
    let said = "slip.pdf cannot be found";
    wait(&mut app, "the notice is shown", |app| app.says(said));
    app.click_label(&format!("Choose file: {said}"));
    app.pick_the_file(Some(mine));
    wait(&mut app, "the notice is gone", |app| !app.says(said));
    let chosen = FormValue::Attached("files/slip.pdf".to_owned());
    assert_eq!(app.form_rows()[0].value, chosen);
}

fn fields_of_a_newer_pirap(mark: &str) -> pirap_domain::Extra {
    [("newer".to_owned(), mark.into())].into_iter().collect()
}

#[gpui_kit::test]
fn a_deleted_form_row_comes_back_with_everything_it_had(cx: &mut TestAppContext) {
    let row = |name: &str| FormRow {
        name: name.to_owned(),
        value: FormValue::Value("1".to_owned()),
        content_type: String::new(),
        enabled: true,
        description: String::new(),
        extra: fields_of_a_newer_pirap(name),
    };
    let rows = vec![row("a"), row("b"), row("c")];
    let shop = shop(with_body(Body::FormData {
        rows: rows.clone(),
        extra: Default::default(),
    }));
    let mut app = open_body(&shop, cx);
    app.act_on("Delete row 2", With::Keyboard);
    assert_eq!(app.form_rows().len(), 2);
    app.press("cmd-z");
    assert_eq!(app.form_rows(), rows);
}

#[gpui_kit::test]
fn a_deleted_urlencoded_row_comes_back_with_everything_it_had(cx: &mut TestAppContext) {
    let row = |name: &str| pirap_domain::HeaderEntry {
        extra: fields_of_a_newer_pirap(name),
        ..pirap_domain::HeaderEntry::new(name, "1")
    };
    let rows = vec![row("a"), row("b"), row("c")];
    let shop = shop(with_body(Body::Urlencoded {
        rows: rows.clone(),
        extra: Default::default(),
    }));
    let mut app = open_body(&shop, cx);
    app.act_on("Delete row 2", With::Mouse);
    app.press("cmd-z");
    let Body::Urlencoded { rows: after, .. } = app.request().body else {
        panic!("not urlencoded");
    };
    assert_eq!(after, rows);
}

#[gpui_kit::test]
fn a_file_chosen_after_leaving_the_request_goes_into_no_request(cx: &mut TestAppContext) {
    let named = |name: &str| Request {
        name: name.to_owned(),
        ..a_form_with_a_file("")
    };
    let shop = shop_with([
        (in_orders("list"), named("List")),
        (in_orders("create"), named("Create")),
    ]);
    let file = file_in(&shop, "files/slip.pdf");
    let mut app = open_body(&shop, cx);
    app.act_on("Choose file", With::Mouse);
    app.click_row("Create");
    app.section(BODY);
    app.pick_the_file(Some(file));

    let said = "The file was not added, because the row that asked for it is no longer shown. \
                Choose it again.";
    let empty = FormValue::Attached(String::new());
    assert_eq!(app.form_rows()[0].value, empty, "the request now shown");
    app.click_row("List");
    assert_eq!(app.form_rows()[0].value, empty, "the request that asked");
    wait(&mut app, "the refusal is said", |app| app.says(said));
}

#[gpui_kit::test]
fn typed_text_outlives_choosing_a_lost_file_again(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let first = file_in(&shop, "files/slip.pdf");
    let second = file_in(&shop, "files/other.pdf");
    let mut app = open_body(&shop, cx);
    app.choose_in("body-kind", FORM, With::Mouse);
    app.fill("Key, row 1", "slip", With::Mouse);
    app.fill("Value, row 1", "typed", With::Mouse);
    app.turn_row_into("Text", 1, With::Mouse);
    app.act_on("Choose file", With::Mouse);
    app.pick_the_file(Some(first.clone()));
    wait(&mut app, "the file is in the row", |app| {
        app.form_rows()[0].value == FormValue::Attached("files/slip.pdf".to_owned())
    });
    wait(&mut app, "the draft is on disk without the text", |_| {
        let documents = &shop.workspace.documents;
        let draft = documents.load_draft(&head("main").branch, &in_orders("list"));
        let draft = draft.expect("the drafts can be read");
        draft.is_some_and(|loaded| {
            let written = format!("{:?}", loaded.draft.document);
            written.contains("files/slip.pdf") && !written.contains("typed")
        })
    });

    shop.fakes.files.remove(&first);
    app.fill("Content-Type", "image/png", With::Mouse);
    let said = "files/slip.pdf cannot be found";
    wait(&mut app, "the loss is said", |app| app.says(said));
    app.click_label(&format!("Choose file: {said}"));
    app.pick_the_file(Some(second));
    wait(&mut app, "the other file is in the row", |app| {
        app.form_rows()[0].value == FormValue::Attached("files/other.pdf".to_owned())
    });

    app.turn_row_into("File", 0, With::Mouse);
    let typed = FormValue::Value("typed".to_owned());
    assert_eq!(app.form_rows()[0].value, typed);
    assert_eq!(app.shown_in_editor("Value, row 1"), "typed");
}

#[gpui_kit::test]
fn choosing_a_file_again_changes_only_the_row_of_that_file(cx: &mut TestAppContext) {
    let row = |file: &str| FormRow {
        name: "slip".to_owned(),
        value: FormValue::Attached(file.to_owned()),
        content_type: String::new(),
        enabled: true,
        description: String::new(),
        extra: Default::default(),
    };
    let shop = shop(with_body(Body::FormData {
        rows: vec![row("a/report.pdf"), row("report.pdf")],
        extra: Default::default(),
    }));
    file_in(&shop, "a/report.pdf");
    file_in(&shop, "report.pdf");
    let other = file_in(&shop, "files/new.pdf");
    let mut app = open_body(&shop, cx);
    let said = "a/report.pdf has not been chosen on this Mac";
    wait(&mut app, "the notice is shown", |app| app.says(said));
    app.click_label(&format!("Choose file: {said}"));
    app.pick_the_file(Some(other));
    let chosen = FormValue::Attached("files/new.pdf".to_owned());
    wait(&mut app, "the file is in the row", |app| {
        app.form_rows()[0].value == chosen
    });
    let untouched = FormValue::Attached("report.pdf".to_owned());
    assert_eq!(app.form_rows()[1].value, untouched);
}

fn a_binary_body_is_chosen_and_said_when_it_disappears(with: With, cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let photo = file_in(&shop, "files/photo.png");
    let mut app = open_body(&shop, cx);
    app.choose_in("body-kind", BINARY, with);
    assert!(app.says("Choose a file to send"), "{:?}", app.texts());

    app.act_on("Choose file", with);
    app.pick_the_file(None);
    assert!(app.says("Choose a file to send"));

    app.act_on("Choose file", with);
    app.pick_the_file(Some(photo.clone()));
    wait(
        &mut app,
        "the file is in the body",
        |app| matches!(app.request().body, Body::Binary { file, .. } if file == "files/photo.png"),
    );
    assert!(app.says("files/photo.png"), "{:?}", app.texts());

    app.choose_in("body-kind", RAW, with);
    app.choose_in("body-kind", BINARY, with);
    assert!(app.says("files/photo.png"), "{:?}", app.texts());

    app.act_on("Choose another file", with);
    app.pick_the_file(None);
    assert!(app.says("files/photo.png"));

    shop.fakes.files.remove(&photo);
    app.fill("Content-Type", "image/png", with);
    let said = "files/photo.png cannot be found";
    wait(&mut app, "the loss is said", |app| app.says(said));

    let again = file_in(&shop, "files/photo.png");
    app.act_on("Choose file", with);
    app.pick_the_file(Some(again));
    wait(&mut app, "the notice is gone", |app| !app.says(said));
}

#[gpui_kit::test]
fn a_binary_body_is_chosen_and_said_when_it_disappears_by_mouse(cx: &mut TestAppContext) {
    a_binary_body_is_chosen_and_said_when_it_disappears(With::Mouse, cx);
}

#[gpui_kit::test]
fn a_binary_body_is_chosen_and_said_when_it_disappears_by_keyboard(cx: &mut TestAppContext) {
    a_binary_body_is_chosen_and_said_when_it_disappears(With::Keyboard, cx);
}

fn urlencoded_rows_can_be_typed_as_text(with: With, cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_body(&shop, cx);
    app.choose_in("body-kind", URLENCODED, with);
    app.fill("Key, row 1", "a", with);
    app.act_on("Bulk edit", with);
    let text_form = app.editor("x-www-form-urlencoded as text");
    app.fill(&text_form, "b: {{base_url}}", with);
    app.leave_an_editor(with);
    let Body::Urlencoded { rows, .. } = app.request().body else {
        panic!("not urlencoded");
    };
    assert_eq!(
        (rows[0].name.as_str(), rows[0].value.as_str()),
        ("b", "{{base_url}}")
    );
    app.act_on("Back to the table", with);
    assert_eq!(app.shown_in("Key, row 1"), "b");
    app.leave_and_return();
    assert_eq!(app.shown_in("Key, row 1"), "b");
}

#[gpui_kit::test]
fn urlencoded_rows_can_be_typed_as_text_by_mouse(cx: &mut TestAppContext) {
    urlencoded_rows_can_be_typed_as_text(With::Mouse, cx);
}

#[gpui_kit::test]
fn urlencoded_rows_can_be_typed_as_text_by_keyboard(cx: &mut TestAppContext) {
    urlencoded_rows_can_be_typed_as_text(With::Keyboard, cx);
}

#[gpui_kit::test]
fn a_content_type_typed_again_keeps_its_note_and_its_place(cx: &mut TestAppContext) {
    let first = HeaderEntry {
        description: "needed by the gateway".to_owned(),
        ..HeaderEntry::new("Content-Type", "a/b")
    };
    let mut request = request("List", "POST");
    request.headers = vec![first.clone(), HeaderEntry::new("X-One", "1")];
    let shop = shop(request);
    let mut app = open_body(&shop, cx);
    app.choose_in("body-kind", URLENCODED, With::Mouse);
    app.click_label("Content-Type");
    for _ in 0..3 {
        app.press("backspace");
    }
    assert_eq!(app.content_type_headers(), Vec::<String>::new());
    app.write("c/d");
    let again = HeaderEntry {
        value: "c/d".to_owned(),
        ..first
    };
    let headers = app.request().headers;
    assert_eq!(headers, [again, HeaderEntry::new("X-One", "1")]);
}

#[gpui_kit::test]
fn an_empty_certificate_path_does_not_take_a_body_file_for_a_certificate(cx: &mut TestAppContext) {
    let mut one = a_form_with_a_file("a.png");
    one.settings.client_certificate = Some(pirap_domain::request::ClientCertificate::Pem {
        certificate: "client.pem".to_owned(),
        key: String::new(),
        passphrase: String::new(),
        extra: Default::default(),
    });
    let shop = shop_with([(in_orders("list"), one)]);
    shop.fakes.files.put("/work/shop/a.png", "x");
    let mut app = crate::common::requests::open_requests(&shop, cx);
    app.click_row("Orders");
    app.click_row("List");
    let place = app.page().place.expect("a request on the screen");
    app.send(pirap_ui::shared::Command::Request(
        pirap_ui::screens::request::model::RequestCommand::ChooseFile {
            place,
            wanted: pirap_ui::screens::request::model::FilePlace::Again("a.png".into()),
            file: "/work/shop/a.png".into(),
        },
    ));
    app.settle();
    assert!(app.page().around.unready_files.is_empty());
}

const GRAPH: &str = "http://shop.test/graphql";
const ABOUT: &str = "Autocomplete uses the schema the server answers";
const SCHEMA: &str = r#"{"data":{"__schema":{"queryType":{"name":"Query"},"mutationType":null,"subscriptionType":null,"types":[{"kind":"OBJECT","name":"Query","fields":[]}]}}}"#;

fn graph_shop() -> (Shop, SlowServer) {
    let server = SlowServer::default();
    let mut graph = request("List", "POST");
    graph.url = GRAPH.to_owned();
    graph.body = Body::GraphQl(GraphQl::default());
    let mut shop = shop(graph);
    shop.fakes.sender = server.sender();
    (shop, server)
}

fn open_the_query<'a>(shop: &Shop, cx: &'a mut TestAppContext) -> Opened<'a> {
    let mut app = open_list(shop, cx);
    app.section(BODY);
    app
}

fn press_button(app: &mut Opened<'_>, label: &str, with: With) {
    if with == With::Mouse {
        app.click_label(label);
        return;
    }
    for _ in 0..80 {
        if app.labelled(label).focused() == Some(true) {
            app.press("space");
            return;
        }
        app.press("escape");
        app.press("tab");
    }
    panic!("the keyboard never reaches {label}");
}

fn later(shop: &Shop) {
    shop.fakes.clock.advance_millis(1000);
}

fn load_and_answer(with: With, cx: &mut TestAppContext) {
    let (shop, server) = graph_shop();
    let mut app = open_the_query(&shop, cx);
    assert!(app.says(ABOUT), "{:?}", app.texts());
    assert!(server.got().is_empty());

    press_button(&mut app, "Load schema", with);
    wait(&mut app, "the loading", |app| {
        app.says("Loading the schema…")
    });
    assert_eq!(app.label("graphql-schema"), "Stop");
    wait(&mut app, "it is sent", |_| server.got() == [GRAPH]);
    server.answer(GRAPH, 200, SCHEMA);
    wait(&mut app, "the schema", |app| {
        app.label("graphql-schema") == "Load again"
    });
    let loaded = app.label("graphql-schema-state");
    assert!(loaded.starts_with("Schema loaded at "), "{loaded}");
    assert!(!app.says("200 OK"), "{:?}", app.texts());

    later(&shop);
    press_button(&mut app, "Load again", with);
    wait(&mut app, "it is sent again", |_| server.got().len() == 2);
    server.answer(GRAPH, 200, "<html>");
    wait(&mut app, "the failure", |app| {
        app.label("graphql-schema") == "Load again"
    });
    let kept = app.label("graphql-schema-state");
    assert!(
        kept.starts_with("The answer is not JSON (status 200). The schema of "),
        "{kept}"
    );
}

#[gpui_kit::test]
fn a_schema_is_loaded_and_loaded_again_by_mouse(cx: &mut TestAppContext) {
    load_and_answer(With::Mouse, cx);
}

#[gpui_kit::test]
fn a_schema_is_loaded_and_loaded_again_by_keyboard(cx: &mut TestAppContext) {
    load_and_answer(With::Keyboard, cx);
}

fn stop_a_load(with: With, cx: &mut TestAppContext) {
    let (shop, server) = graph_shop();
    let mut app = open_the_query(&shop, cx);
    press_button(&mut app, "Load schema", with);
    wait(&mut app, "it is sent", |_| server.got() == [GRAPH]);
    later(&shop);
    press_button(&mut app, "Stop", with);
    wait(&mut app, "the stop", |app| app.says(ABOUT));
    wait(&mut app, "the server sees it", |_| server.saw_a_stop(GRAPH));
    assert_eq!(app.label("graphql-schema"), "Load schema");
}

#[gpui_kit::test]
fn loading_a_schema_is_stopped_by_mouse(cx: &mut TestAppContext) {
    stop_a_load(With::Mouse, cx);
}

#[gpui_kit::test]
fn loading_a_schema_is_stopped_by_keyboard(cx: &mut TestAppContext) {
    stop_a_load(With::Keyboard, cx);
}

#[gpui_kit::test]
fn a_schema_that_does_not_load_says_why_and_can_be_tried_again(cx: &mut TestAppContext) {
    let (shop, server) = graph_shop();
    let mut app = open_the_query(&shop, cx);
    app.click("graphql-schema");
    wait(&mut app, "it is sent", |_| server.got().len() == 1);
    server.answer(
        GRAPH,
        200,
        r#"{"errors":[{"message":"introspection is off"}]}"#,
    );
    wait(&mut app, "the refusal", |app| {
        app.says("The server gave no schema: introspection is off")
    });
    assert_eq!(app.label("graphql-schema"), "Load schema");

    later(&shop);
    app.click("graphql-schema");
    wait(&mut app, "it is sent again", |_| server.got().len() == 2);
    server.reply(GRAPH, |order| {
        Err(SendError::HostNotFound(order.url.clone()))
    });
    wait(&mut app, "the send failure", |app| {
        let said = app.label("graphql-schema-state");
        said.contains("shop.test")
    });
}

#[gpui_kit::test]
fn the_words_of_the_schema_are_thai_when_the_app_is(cx: &mut TestAppContext) {
    let (shop, server) = graph_shop();
    let mut app = open_the_query(&shop, cx);
    app.pick("language", 1);
    assert!(app.says("autocomplete มาจาก schema ที่ server ตอบ"));
    assert_eq!(app.label("graphql-schema"), "โหลด schema");
    app.click("graphql-schema");
    wait(&mut app, "the loading", |app| app.says("กำลังโหลด schema…"));
    wait(&mut app, "it is sent", |_| server.got().len() == 1);
    server.answer(GRAPH, 200, SCHEMA);
    wait(&mut app, "the schema", |app| {
        app.label("graphql-schema") == "โหลดอีกครั้ง"
    });
    let loaded = app.label("graphql-schema-state");
    assert!(loaded.starts_with("โหลด schema เมื่อ "), "{loaded}");
}

const ORDERS: &str = r#"{"data":{"__schema":{"queryType":{"name":"Query"},"mutationType":null,"subscriptionType":null,"types":[{"kind":"OBJECT","name":"Query","fields":[{"name":"orders","args":[],"type":{"kind":"SCALAR","name":"String"}},{"name":"owner","args":[],"type":{"kind":"SCALAR","name":"String"}}]},{"kind":"SCALAR","name":"String"}]}}}"#;

#[gpui_kit::test]
fn the_query_offers_the_fields_of_a_loaded_schema(cx: &mut TestAppContext) {
    let (shop, server) = graph_shop();
    let mut app = open_the_query(&shop, cx);
    press_button(&mut app, "Load schema", With::Mouse);
    wait(&mut app, "it is sent", |_| server.got() == [GRAPH]);
    server.answer(GRAPH, 200, ORDERS);
    wait(&mut app, "the schema", |app| {
        app.label("graphql-schema") == "Load again"
    });
    let query = app.editor("Query");
    app.click_label(&query);
    app.write("{ o");
    assert!(
        app.labels().contains(&"owner".to_owned()),
        "{:?}",
        app.labels()
    );
    app.press("down");
    app.press("enter");
    let Body::GraphQl(written) = app.request().body else {
        panic!("not a GraphQL body");
    };
    assert_eq!(written.query, "{ owner}");
}

#[gpui_kit::test]
fn a_raw_body_offers_the_names_of_variables(cx: &mut TestAppContext) {
    let shop = with_variables(with_body(Body::Raw {
        language: RawLanguage::Text,
        text: String::new(),
        extra: Default::default(),
    }));
    let mut app = open_body(&shop, cx);
    let editor = app.editor("Body");
    app.click_label(&editor);
    app.write("{{shop");
    app.press("enter");
    assert_eq!(app.raw_body().1, "{{shop_host}}");
}

#[gpui_kit::test]
fn choose_file_of_a_body_without_a_file_leaves_the_certificate_alone(cx: &mut TestAppContext) {
    let server = SlowServer::default();
    let mut one = a_form_with_a_file("");
    one.url = "https://shop.test/List".to_owned();
    one.settings.client_certificate = Some(pirap_domain::request::ClientCertificate::Pfx {
        file: String::new(),
        passphrase: String::new(),
        extra: Default::default(),
    });
    let mut shop = shop(one);
    shop.fakes.sender = server.sender();
    let mut app = open_list(&shop, cx);
    app.section(PARAMS);
    assert!(!app.has("body-kind"));
    app.click("send");
    wait(&mut app, "the failure", |app| {
        app.labels().iter().any(|label| label == "Choose file")
    });
    app.click_label("Choose file");
    assert!(!app.cx.did_prompt_for_paths());
    assert!(app.has("body-kind"));
}

#[gpui_kit::test]
fn the_variables_of_a_query_do_not_offer_its_fields(cx: &mut TestAppContext) {
    let (shop, server) = graph_shop();
    let mut app = open_the_query(&shop, cx);
    press_button(&mut app, "Load schema", With::Mouse);
    wait(&mut app, "it is sent", |_| server.got() == [GRAPH]);
    server.answer(GRAPH, 200, ORDERS);
    wait(&mut app, "the schema", |app| {
        app.label("graphql-schema") == "Load again"
    });
    let variables = app.editor("Variables");
    app.click_label(&variables);
    app.write("{ o");
    let labels = app.labels();
    assert!(!labels.contains(&"owner".to_owned()), "{labels:?}");
}

#[gpui_kit::test]
fn a_cleared_content_type_leaves_no_second_one_behind(cx: &mut TestAppContext) {
    let mut one = request("List", "POST");
    let noted = HeaderEntry {
        description: "needed by the gateway".to_owned(),
        ..HeaderEntry::new("content-type", "c/d")
    };
    one.headers = vec![
        HeaderEntry::new("Content-Type", "a/b"),
        HeaderEntry::new("X-One", "1"),
        noted.clone(),
    ];
    let shop = shop(one);
    let mut app = open_body(&shop, cx);
    app.choose_in("body-kind", URLENCODED, With::Mouse);
    app.click_label("Content-Type");
    app.press("cmd-a");
    app.press("backspace");
    assert_eq!(app.shown_in("Content-Type"), "");
    assert_eq!(app.request().headers, [HeaderEntry::new("X-One", "1")]);
    app.write("e/f");
    let headers = app.request().headers;
    let again = HeaderEntry::new("Content-Type", "e/f");
    assert_eq!(headers, [again, HeaderEntry::new("X-One", "1"), noted]);
}
