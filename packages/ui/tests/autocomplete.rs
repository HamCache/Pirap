mod common;

use std::sync::Arc;

use gpui_kit::base::test_support::ElementSnapshot;
use gpui_kit::test::TestQueryExt as _;
use gpui_kit::{Modifiers, TestAppContext};
use pirap_application::ports::{ApiEntry, Payload, ScriptMoment, pm_commands};
use pirap_application::testing::{FakeScripts, FakeSender, answer_to, outcome_of};
use pirap_domain::request::{Body, GraphQl, RawLanguage, Request};
use pirap_domain::{Document, Group, Snippet, Variable};
use pirap_ui::dev::states::variable;

use common::Opened;
use common::requests::{document, in_orders, open_requests, path, request};
use common::shop::Shop;

const BODY: &str = "request-section-3";
const SCRIPT: &str = "request-section-4";
const SCHEMA: &str = r#"{"data":{"__schema":{"queryType":{"name":"Query"},"mutationType":null,"subscriptionType":null,"types":[{"kind":"OBJECT","name":"Query","fields":[{"name":"orders","args":[],"type":{"kind":"SCALAR","name":"String"}},{"name":"owner","args":[],"type":{"kind":"SCALAR","name":"String"}}]},{"kind":"SCALAR","name":"String"}]}}}"#;
const REFUSED: &str = r#"{"errors":[{"message":"made-up: no such field","path":["owner"]}]}"#;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum By {
    Mouse,
    Keyboard,
}

fn shop_of(list: Request) -> Shop {
    let orders = Group {
        name: "Orders".to_owned(),
        order: vec!["list.yaml".to_owned()],
        variables: vec![Variable::plain(variable("shop_host"), "shop.example")],
        ..Group::default()
    };
    let mut shop = Shop::with([
        (
            path("collections/orders/collection.yaml"),
            Document::Collection(orders),
        ),
        (in_orders("list"), document(list)),
    ]);
    shop.fakes.scripts = Arc::new(FakeScripts::new(|order, _, _| outcome_of(order)));
    shop.fakes.sender = Arc::new(FakeSender::new(|order, _| {
        let asks_for_the_schema = body_of(&order.payload).contains("__schema");
        let body = if asks_for_the_schema { SCHEMA } else { REFUSED };
        let headers = [("content-type", "application/json")];
        Ok(answer_to(order, 200, &headers, body.as_bytes().to_vec()))
    }));
    shop
}

fn body_of(payload: &Payload) -> String {
    match payload {
        Payload::Bytes { bytes, .. } => String::from_utf8_lossy(bytes).into_owned(),
        _ => String::new(),
    }
}

fn open_on<'a>(shop: &Shop, section: &'static str, cx: &'a mut TestAppContext) -> Opened<'a> {
    let mut app = open_requests(shop, cx);
    app.click_row("Orders");
    app.click_row("List");
    app.click(section);
    app
}

impl Opened<'_> {
    fn labelled(&mut self, label: &str) -> ElementSnapshot {
        let mut elements = self.cx.update(|window, _| window.elements());
        let of_an_editor = format!("{label}. Press Esc, then Tab to leave.");
        let place = elements.iter().rposition(|one| {
            let name = one.label();
            name == Some(label) || name == Some(&of_an_editor)
        });
        let place = place.unwrap_or_else(|| panic!("no {label} in {:?}", self.labels()));
        elements.swap_remove(place)
    }

    fn click_label(&mut self, label: &str) {
        let place = self.labelled(label).bounds().center();
        self.cx.simulate_click(place, Modifiers::default());
        self.settle();
    }

    fn offers(&mut self, choice: &str) -> bool {
        self.labels().iter().any(|label| label == choice)
    }

    fn choose(&mut self, choice: &str, steps: usize, by: By) {
        assert!(self.offers(choice), "{choice}: {:?}", self.labels());
        match by {
            By::Mouse => self.click_label(choice),
            By::Keyboard => {
                for _ in 0..steps {
                    self.press("down");
                }
                self.press("enter");
            }
        }
        assert!(!self.offers(choice), "the list closes");
    }

    fn send_it(&mut self) {
        self.click("send");
        self.wait_until("the answer", |app| {
            app.settle();
            app.says("200 OK")
        });
    }

    fn tab_to(&mut self, id: &'static str) {
        for _ in 0..80 {
            if self.has(id) && self.is_focused(id) {
                return;
            }
            self.press("tab");
        }
        panic!("the keyboard does not reach {id}: {:?}", self.labels());
    }
}

fn written(app: &mut Opened<'_>, moment: ScriptMoment) -> String {
    let scripts = app.page().request.scripts;
    match moment {
        ScriptMoment::BeforeRequest => scripts.before_request,
        ScriptMoment::AfterAnswer => scripts.after_response,
    }
}

fn name_in_the_list(entry: &ApiEntry) -> String {
    let brackets = if entry.signature.starts_with('(') {
        "()"
    } else {
        ""
    };
    format!("{}{brackets}", entry.name)
}

fn commands_of(moment: ScriptMoment) -> impl Iterator<Item = &'static ApiEntry> {
    let commands = pm_commands().iter();
    let members = commands.filter(|entry| entry.name.contains('.'));
    members.filter(move |entry| entry.only_in.is_none_or(|only| only == moment))
}

fn assert_every_command_is_offered(moment: ScriptMoment, cx: &mut TestAppContext) {
    let shop = shop_of(request("List", "GET"));
    let mut app = open_on(&shop, SCRIPT, cx);
    let (stage, editor) = match moment {
        ScriptMoment::BeforeRequest => (0_usize, "Pre-request"),
        ScriptMoment::AfterAnswer => (1, "Post-response"),
    };
    app.click(("switch", stage));
    app.click_label(editor);
    let mut offered = 0;
    for entry in commands_of(moment) {
        let (start, _) = entry.name.split_at(entry.name.len() - 1);
        app.replace(start);
        let choice = name_in_the_list(entry);
        app.choose(&choice, 0, By::Mouse);
        let text = written(&mut app, moment);
        assert!(text.starts_with(entry.name), "{choice} wrote {text}");
        offered += 1;
    }
    assert!(offered > 50, "{offered}");
}

#[gpui_kit::test]
fn every_command_that_works_before_a_request_is_offered(cx: &mut TestAppContext) {
    assert_every_command_is_offered(ScriptMoment::BeforeRequest, cx);
}

#[gpui_kit::test]
fn every_command_that_works_after_an_answer_is_offered(cx: &mut TestAppContext) {
    assert_every_command_is_offered(ScriptMoment::AfterAnswer, cx);
}

#[gpui_kit::test]
fn a_command_that_needs_the_answer_is_not_offered_before_it(cx: &mut TestAppContext) {
    let shop = shop_of(request("List", "GET"));
    let mut app = open_on(&shop, SCRIPT, cx);
    let after = pm_commands()
        .iter()
        .find(|entry| entry.only_in == Some(ScriptMoment::AfterAnswer));
    let after = name_in_the_list(after.expect("some commands need an answer"));
    let (start, _) = after.split_at(6);
    app.click_label("Post-response");
    app.write(start);
    assert!(app.offers(&after), "{after}: {:?}", app.labels());
    app.click(("switch", 0_usize));
    app.click_label("Pre-request");
    app.write(start);
    assert!(!app.offers(&after), "{after}: {:?}", app.labels());
}

fn a_chosen_command_runs(by: By, cx: &mut TestAppContext) {
    let shop = shop_of(request("List", "GET"));
    let mut app = open_on(&shop, SCRIPT, cx);
    app.click_label("Post-response");
    app.write("pm.res");
    app.choose("pm.response.code", 1, by);
    assert_eq!(
        written(&mut app, ScriptMoment::AfterAnswer),
        "pm.response.code"
    );
    app.send_it();
    let ran = shop.fakes.scripts.ran();
    let sources: Vec<&str> = ran.iter().map(|order| order.source.as_str()).collect();
    assert_eq!(sources, ["pm.response.code"], "{by:?}");
}

#[gpui_kit::test]
fn a_command_chosen_by_mouse_is_run_when_the_request_is_sent(cx: &mut TestAppContext) {
    a_chosen_command_runs(By::Mouse, cx);
}

#[gpui_kit::test]
fn a_command_chosen_by_keyboard_is_run_when_the_request_is_sent(cx: &mut TestAppContext) {
    a_chosen_command_runs(By::Keyboard, cx);
}

fn a_snippet_runs(by: By, cx: &mut TestAppContext) {
    let shop = shop_of(request("List", "GET"));
    let mut app = open_on(&shop, SCRIPT, cx);
    match by {
        By::Mouse => app.pick("script-snippet", 1),
        By::Keyboard => {
            app.tab_to("script-snippet");
            app.press("enter");
            app.press("down");
            app.press("enter");
        }
    }
    app.send_it();
    let ran = shop.fakes.scripts.ran();
    assert_eq!(ran.len(), 1, "{by:?}");
    assert_eq!(ran[0].source, Snippet::Status.code(), "{by:?}");
    assert_eq!(ran[0].moment, ScriptMoment::AfterAnswer);
}

#[gpui_kit::test]
fn a_snippet_inserted_by_mouse_is_run_when_the_request_is_sent(cx: &mut TestAppContext) {
    a_snippet_runs(By::Mouse, cx);
}

#[gpui_kit::test]
fn a_snippet_inserted_by_keyboard_is_run_when_the_request_is_sent(cx: &mut TestAppContext) {
    a_snippet_runs(By::Keyboard, cx);
}

fn a_chosen_variable_is_filled(by: By, cx: &mut TestAppContext) {
    let list = Request {
        body: Body::Raw {
            language: RawLanguage::Text,
            text: String::new(),
            extra: Default::default(),
        },
        ..request("List", "POST")
    };
    let shop = shop_of(list);
    let mut app = open_on(&shop, BODY, cx);
    app.click_label("Body");
    app.write("to {{shop");
    app.choose("shop_host", 0, by);
    app.send_it();
    let orders = shop.fakes.sender.orders();
    assert_eq!(body_of(&orders[0].payload), "to shop.example", "{by:?}");
}

#[gpui_kit::test]
fn a_variable_chosen_by_mouse_is_sent_with_its_value(cx: &mut TestAppContext) {
    a_chosen_variable_is_filled(By::Mouse, cx);
}

#[gpui_kit::test]
fn a_variable_chosen_by_keyboard_is_sent_with_its_value(cx: &mut TestAppContext) {
    a_chosen_variable_is_filled(By::Keyboard, cx);
}

fn graph(variables: &str) -> Request {
    Request {
        body: Body::GraphQl(GraphQl {
            variables: variables.to_owned(),
            ..GraphQl::default()
        }),
        ..request("List", "POST")
    }
}

fn a_chosen_field_is_sent(by: By, cx: &mut TestAppContext) {
    let shop = shop_of(graph(r#"{"id": 7}"#));
    let mut app = open_on(&shop, BODY, cx);
    app.click("graphql-schema");
    app.wait_until("the schema", |app| {
        app.settle();
        app.label("graphql-schema") == "Load again"
    });
    app.click_label("Query");
    app.write("{ o");
    app.choose("owner", 1, by);
    shop.fakes.clock.advance_millis(1000);
    app.send_it();
    let orders = shop.fakes.sender.orders();
    assert_eq!(
        body_of(&orders[1].payload),
        r#"{"query":"{ owner}","variables":{"id": 7}}"#,
        "{by:?}"
    );
}

#[gpui_kit::test]
fn a_field_of_the_schema_chosen_by_mouse_is_sent_with_the_variables(cx: &mut TestAppContext) {
    a_chosen_field_is_sent(By::Mouse, cx);
}

#[gpui_kit::test]
fn a_field_of_the_schema_chosen_by_keyboard_is_sent_with_the_variables(cx: &mut TestAppContext) {
    a_chosen_field_is_sent(By::Keyboard, cx);
}

#[gpui_kit::test]
fn the_errors_of_a_graphql_answer_are_shown_although_its_status_is_200(cx: &mut TestAppContext) {
    let shop = shop_of(graph("{}"));
    let mut app = open_on(&shop, BODY, cx);
    app.click_label("Query");
    app.write("{ owner }");
    app.send_it();
    let shown = app.labelled("Body").value().unwrap_or_default().to_owned();
    assert!(shown.contains("\"errors\": ["), "{shown}");
    assert!(shown.contains("made-up: no such field"), "{shown}");
}

#[gpui_kit::test]
fn graphql_variables_that_are_no_object_are_refused_before_the_send(cx: &mut TestAppContext) {
    let shop = shop_of(graph("[1]"));
    let mut app = open_on(&shop, BODY, cx);
    app.click("send");
    app.wait_until("the refusal", |app| {
        app.settle();
        app.says("The GraphQL variables are not a JSON object")
    });
    assert!(shop.fakes.sender.orders().is_empty());
}
