use std::sync::Arc;

use gpui_kit::TestAppContext;
use gpui_kit::test::TestQueryExt as _;
use pirap_application::ports::{ScriptError, ScriptFault};
use pirap_application::testing::{FakeScripts, FakeSender, answer_to, outcome_of};
use pirap_domain::request::Request;
use pirap_domain::{Document, Group, LanguageCode, Settings, Snippet, Variable};
use pirap_ui::dev::states::variable;

use crate::common::requests::{document, enter, in_orders, path, request};
use crate::common::shop::Shop;
use crate::common::{Opened, open};
use crate::{SCRIPT, SETTINGS, open_list, shop, wait};

const PRE: usize = 0;
const POST: usize = 1;
const MARKED: &str = ", line 2 is marked";

fn scripted(before: &str, after: &str) -> Request {
    let mut request = request("List", "GET");
    before.clone_into(&mut request.scripts.before_request);
    after.clone_into(&mut request.scripts.after_response);
    request
}

fn under_groups(request: Request) -> Shop {
    let mut orders = Group {
        name: "Orders".to_owned(),
        order: vec!["list.yaml".to_owned()],
        ..Group::default()
    };
    orders.scripts.after_response = "let one = 1;".to_owned();
    Shop::with([
        (
            path("collections/orders/collection.yaml"),
            Document::Collection(orders),
        ),
        (in_orders("list"), document(request)),
    ])
}

fn failing(mut shop: Shop) -> Shop {
    shop.fakes.scripts = Arc::new(FakeScripts::new(|order, _, _| {
        let mut outcome = outcome_of(order);
        if order.source.contains("boom") {
            outcome.error = Some(ScriptError {
                fault: ScriptFault::Thrown("made-up failure".to_owned()),
                line: Some(2),
                column: None,
            });
        }
        outcome
    }));
    shop.fakes.sender = Arc::new(FakeSender::new(|order, _| {
        Ok(answer_to(order, 200, &[], b"{}".to_vec()))
    }));
    shop
}

impl Opened<'_> {
    fn stage(&mut self, stage: usize) {
        self.click(("switch", stage));
    }

    fn is_stage(&mut self, stage: usize) -> bool {
        self.find(("switch", stage)).selected() == Some(true)
    }

    fn focused(&mut self) -> String {
        self.cx.update(|window, _| {
            let mut elements = window.elements().into_iter();
            let focused = elements.find(|one| one.focused() == Some(true));
            focused
                .and_then(|one| one.label().map(str::to_owned))
                .unwrap_or_default()
        })
    }

    fn tab_until_on(&mut self, label: &str) {
        for _ in 0..80 {
            if self.focused() == label {
                return;
            }
            self.press("tab");
        }
        panic!("the keyboard does not reach {label}: {:?}", self.labels());
    }

    fn has_label(&mut self, part: &str) -> bool {
        self.labels().iter().any(|label| label.contains(part))
    }
}

#[gpui_kit::test]
fn a_typed_script_is_in_the_request_and_marks_its_tab(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_list(&shop, cx);
    app.section(SCRIPT);
    app.write_in("Post-response", "let a = 1;");
    assert_eq!(app.request().scripts.after_response, "let a = 1;");
    assert_eq!(app.section_name(SCRIPT), "Script, filled in");
}

#[gpui_kit::test]
fn the_mouse_and_the_keyboard_move_between_the_two_scripts(cx: &mut TestAppContext) {
    let shop = shop(scripted("", "let after = 1;"));
    let mut app = open_list(&shop, cx);
    app.section(SCRIPT);
    assert!(app.is_stage(POST));
    app.stage(PRE);
    app.write_in("Pre-request", "let before = 1;");
    assert_eq!(app.request().scripts.before_request, "let before = 1;");
    assert_eq!(app.request().scripts.after_response, "let after = 1;");
    app.stage(PRE);
    app.press("right");
    assert!(app.is_stage(POST));
    assert_eq!(app.shown_in("Post-response"), "let after = 1;");
    app.press("left");
    assert_eq!(app.shown_in("Pre-request"), "let before = 1;");
}

#[gpui_kit::test]
fn a_request_with_only_a_pre_request_script_opens_on_it(cx: &mut TestAppContext) {
    let shop = shop(scripted("let before = 1;", ""));
    let mut app = open_list(&shop, cx);
    app.section(SCRIPT);
    assert!(app.is_stage(PRE));
}

#[gpui_kit::test]
fn each_stage_says_which_scripts_of_the_groups_run_before_the_request(cx: &mut TestAppContext) {
    let shop = under_groups(request("List", "GET"));
    let mut app = open_list(&shop, cx);
    app.section(SCRIPT);
    assert!(app.says("Runs in order: Orders, then this request"));
    app.stage(PRE);
    assert!(app.says("Runs in order: this request"));
}

#[gpui_kit::test]
fn the_switch_turns_the_scripts_of_the_request_off_and_on(cx: &mut TestAppContext) {
    let shop = under_groups(request("List", "GET"));
    let mut app = open_list(&shop, cx);
    app.section(SCRIPT);
    app.click("script-run");
    assert!(!app.request().settings.run_scripts);
    assert_eq!(app.section_name(SETTINGS), "Settings");
    assert!(app.says("Scripts are off for this request, so none of these run"));
    assert!(app.is_focused("script-run"));
    app.press("space");
    assert!(app.request().settings.run_scripts);
    assert!(app.says("Runs in order: Orders, then this request"));
}

#[gpui_kit::test]
fn a_picked_snippet_is_added_to_the_end_of_the_shown_script(cx: &mut TestAppContext) {
    let shop = shop(scripted("", "let a = 1;"));
    let mut app = open_list(&shop, cx);
    app.section(SCRIPT);
    assert_eq!(app.label("script-snippet"), "Snippet: Insert snippet");
    app.pick("script-snippet", 1);
    let with_one = format!("let a = 1;\n{}", Snippet::Status.code());
    assert_eq!(app.request().scripts.after_response, with_one);
    assert_eq!(app.shown_in("Post-response"), with_one);
    app.stage(PRE);
    app.tab_until_on("Snippet: Insert snippet");
    app.press("enter");
    app.press("down");
    app.press("down");
    app.press("enter");
    assert_eq!(
        app.request().scripts.before_request,
        Snippet::ResponseTime.code()
    );
    assert_eq!(app.request().scripts.after_response, with_one);
}

#[gpui_kit::test]
fn every_snippet_of_the_list_inserts_its_own_code(cx: &mut TestAppContext) {
    let shop = shop(request("List", "GET"));
    let mut app = open_list(&shop, cx);
    app.section(SCRIPT);
    let mut written = String::new();
    for (at, snippet) in Snippet::ALL.into_iter().enumerate() {
        app.pick("script-snippet", at + 1);
        if !written.is_empty() {
            written.push('\n');
        }
        written.push_str(snippet.code());
        assert_eq!(app.request().scripts.after_response, written, "{snippet:?}");
    }
    app.pick("script-snippet", 0);
    assert_eq!(app.request().scripts.after_response, written);
}

#[gpui_kit::test]
fn a_stopped_script_is_marked_and_the_answer_jumps_to_its_line(cx: &mut TestAppContext) {
    let shop = failing(shop(scripted("let a = 1;\nboom();", "")));
    let mut app = open_list(&shop, cx);
    app.click("send");
    wait(&mut app, "the error", |app| app.says("made-up failure"));
    app.click_label("Go to line 2");
    assert!(app.is_stage(PRE));
    assert!(app.has_label(MARKED), "{:?}", app.labels());
    app.write("x");
    assert_eq!(app.request().scripts.before_request, "let a = 1;\nxboom();");
    assert!(!app.has_label(MARKED), "{:?}", app.labels());
}

#[gpui_kit::test]
fn the_keyboard_jumps_to_the_line_of_a_problem_after_an_answer(cx: &mut TestAppContext) {
    let shop = failing(shop(scripted("", "let a = 1;\nboom();")));
    let mut app = open_list(&shop, cx);
    app.section(SCRIPT);
    app.stage(PRE);
    app.click("send");
    wait(&mut app, "the answer", |app| app.says("200 OK"));
    app.click_label("Tests");
    app.tab_until_on("Go to line 2");
    app.press("enter");
    assert!(app.is_stage(POST));
    assert!(app.has_label(MARKED), "{:?}", app.labels());
    app.write("x");
    assert_eq!(app.request().scripts.after_response, "let a = 1;\nxboom();");
}

#[gpui_kit::test]
fn the_tab_is_in_thai(cx: &mut TestAppContext) {
    let shop = under_groups(request("List", "GET"));
    let settings = Settings {
        language: LanguageCode::parse("th").expect("Thai is a language"),
        ..Settings::default()
    };
    let app = open(&shop.fakes, settings, cx);
    app.cx.executor().allow_parking();
    let mut app = enter(&shop, app);
    app.click_row("Orders");
    app.click_row("List");
    app.section(SCRIPT);
    assert_eq!(app.label("script-snippet"), "snippet: แทรก snippet");
    assert_eq!(app.label("script-run"), "รัน script");
    assert!(app.says("รันตามลำดับ: Orders แล้ว request นี้"));
    app.pick("script-snippet", 1);
    assert_eq!(app.request().scripts.after_response, Snippet::Status.code());
}

pub(crate) fn with_variables(request: Request) -> Shop {
    let orders = Group {
        name: "Orders".to_owned(),
        order: vec!["list.yaml".to_owned()],
        variables: vec![Variable::plain(variable("shop_host"), "shop.example")],
        ..Group::default()
    };
    Shop::with([
        (
            path("collections/orders/collection.yaml"),
            Document::Collection(orders),
        ),
        (in_orders("list"), document(request)),
    ])
}

impl Opened<'_> {
    fn write_a_script(&mut self, text: &str) {
        self.click_label("Post-response");
        self.write(text);
    }

    fn after_response(&mut self) -> String {
        self.request().scripts.after_response
    }

    fn offers(&mut self, choice: &str) -> bool {
        self.labels().iter().any(|label| label == choice)
    }
}

fn open_script<'a>(shop: &Shop, cx: &'a mut TestAppContext) -> Opened<'a> {
    let mut app = open_list(shop, cx);
    app.section(SCRIPT);
    app
}

#[gpui_kit::test]
fn a_command_of_pm_is_chosen_by_keyboard(cx: &mut TestAppContext) {
    let shop = with_variables(request("List", "GET"));
    let mut app = open_script(&shop, cx);
    app.write_a_script("pm.res");
    assert!(app.offers("pm.response.json()"), "{:?}", app.labels());
    assert!(app.says("number"), "{:?}", app.texts());
    app.press("down");
    app.press("enter");
    assert_eq!(app.after_response(), "pm.response.code");
    assert!(!app.offers("pm.response.json()"));
    app.write(";\npm.environment.ge");
    app.press("tab");
    assert_eq!(
        app.after_response(),
        "pm.response.code;\npm.environment.get("
    );
}

#[gpui_kit::test]
fn a_command_of_pm_is_chosen_by_mouse(cx: &mut TestAppContext) {
    let shop = with_variables(request("List", "GET"));
    let mut app = open_script(&shop, cx);
    app.write_a_script("pm.res");
    app.click_label("pm.response.code");
    assert_eq!(app.after_response(), "pm.response.code");
}

#[gpui_kit::test]
fn escape_closes_the_commands_and_enter_then_breaks_the_line(cx: &mut TestAppContext) {
    let shop = with_variables(request("List", "GET"));
    let mut app = open_script(&shop, cx);
    app.write_a_script("pm.res");
    assert!(app.offers("pm.response.code"), "{:?}", app.labels());
    app.press("escape");
    assert!(!app.offers("pm.response.code"), "{:?}", app.texts());
    app.press("enter");
    assert_eq!(app.after_response(), "pm.res\n");
}

#[gpui_kit::test]
fn thai_words_open_no_list_and_keep_enter(cx: &mut TestAppContext) {
    let shop = with_variables(request("List", "GET"));
    let mut app = open_script(&shop, cx);
    app.write_a_script("// ตรวจ pm.res");
    app.press("enter");
    app.write("const ชื่อ");
    app.press("enter");
    assert_eq!(app.after_response(), "// ตรวจ pm.res\nconst ชื่อ\n");
    app.write("pm.res");
    assert!(app.offers("pm.response.code"), "{:?}", app.labels());
}

#[gpui_kit::test]
fn a_name_of_a_variable_is_written_after_two_braces(cx: &mut TestAppContext) {
    let shop = with_variables(request("List", "GET"));
    let mut app = open_script(&shop, cx);
    app.write_a_script("send('{{shop");
    assert!(app.offers("shop_host"), "{:?}", app.texts());
    app.press("enter");
    assert_eq!(app.after_response(), "send('{{shop_host}}')");
}
