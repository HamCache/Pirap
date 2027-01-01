use gpui_kit::base::test_support::texts;
use gpui_kit::test::{ElementSnapshot, TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{Bounds, ElementId, Modifiers, Pixels, TestAppContext, px, size};
use pirap_application::ports::DocumentStore as _;
use pirap_application::session::{NewName, Place};
use pirap_domain::{DocPath, Document, Group, SecretValue, Variable, VariableValue};
use pirap_ui::dev::states::variable;
use pirap_ui::screens::request::model::{RequestCommand, TreeCommand};
use pirap_ui::shared::{Command, Menu};

use super::common::requests::{enter, open_requests, path};
use super::common::shop::{Shop, dev, dev_document, head, no_git};
use super::common::{Opened, open_as_saved};
use super::{By, HEADERS, collection, folder, on_disk, open_in, orders, refund, refunds, shop_of};

const BASE_URL: usize = 0;
const LOG: usize = 1;
const TOKEN: usize = 2;
const STORED: &str = "made-up-stored-5e4d3c2b";
const TYPED: &str = "http://typed.test";

#[derive(Debug, Clone, Copy)]
struct Way {
    language: &'static str,
    group: &'static str,
    by: By,
}

impl Way {
    fn path(self) -> DocPath {
        if self.group == "Orders" {
            orders()
        } else {
            refunds()
        }
    }

    fn tab(self) -> &'static str {
        if self.language == "th" {
            "ตัวแปร"
        } else {
            "Vars"
        }
    }
}

fn every_way() -> impl Iterator<Item = Way> {
    let groups = ["en", "th"].map(|language| ["Orders", "Refunds"].map(|group| (language, group)));
    groups.into_iter().flatten().flat_map(|(language, group)| {
        [By::Mouse, By::Keyboard].map(|by| Way {
            language,
            group,
            by,
        })
    })
}

fn variables() -> Vec<Variable> {
    vec![
        Variable::plain(variable("base_url"), "http://localhost:3000"),
        Variable::plain(variable("log"), "info"),
        Variable::secret(variable("api_token")),
    ]
}

fn shop() -> Shop {
    let with_variables = |group: Group| Group {
        variables: variables(),
        ..group
    };
    let shop = shop_of(with_variables(collection()), with_variables(folder()));
    for group in [orders(), refunds()] {
        shop.put_secret(&group, "api_token", STORED);
    }
    shop
}

fn in_every_way(cx: &mut TestAppContext, check: impl Fn(&Shop, &mut Opened<'_>, Way)) {
    for way in every_way() {
        let shop = shop();
        let mut app = open_in(way.language, &shop, cx);
        app.open_group(way.group);
        app.show_tab(way.tab(), way.by);
        check(&shop, &mut app, way);
        app.close();
    }
}

fn saved(shop: &Shop, way: Way) -> Vec<(String, Option<String>, bool)> {
    let variables = on_disk(shop, &way.path()).variables.into_iter();
    variables
        .map(|variable| {
            let value = match variable.value {
                VariableValue::Plain(text) => Some(text),
                VariableValue::Secret => None,
            };
            (variable.name.to_string(), value, variable.enabled)
        })
        .collect()
}

fn row(name: &str, value: &str) -> (String, Option<String>, bool) {
    (name.to_owned(), Some(value.to_owned()), true)
}

fn draft_of(shop: &Shop, document: &DocPath) -> String {
    let draft = shop
        .workspace
        .documents
        .load_draft(&head("main").branch, document);
    let draft = draft.expect("the drafts can be read");
    draft.map_or_else(String::new, |loaded| format!("{:?}", loaded.draft.document))
}

impl Opened<'_> {
    fn reach(&mut self, id: impl Into<ElementId> + Clone) {
        for _ in 0..120 {
            if self.has(id.clone()) && self.is_focused(id.clone()) {
                return;
            }
            let editor = self.text_editor();
            if editor.is_some_and(|editor| editor.focused() == Some(true)) {
                self.press("escape");
            }
            self.press("tab");
        }
        panic!("the keyboard never reaches it: {:?}", self.labels());
    }

    fn use_it(&mut self, id: impl Into<ElementId> + Clone, by: By) {
        match by {
            By::Mouse => self.click(id),
            By::Keyboard => {
                self.reach(id);
                self.press("enter");
            }
        }
    }

    fn change_a_value(&mut self, row: usize, value: &str, by: By) {
        self.use_it(("variable-value", row), by);
        self.replace(value);
        self.press("enter");
    }

    fn pick_from_the_menu(&mut self, row: usize, id: &'static str, place: usize, by: By) {
        self.use_it(("variable-menu", row), by);
        assert!(self.has("menu"), "{by:?}");
        match by {
            By::Mouse => self.click(id),
            By::Keyboard => {
                for _ in 0..place {
                    self.press("down");
                }
                self.press("enter");
            }
        }
        assert!(!self.has("menu"), "{by:?}");
    }

    fn name_in(&mut self, row: usize) -> String {
        let page = self.page();
        let rows = page.group.expect("the page is of a group").rows;
        rows[row].name.to_string()
    }

    fn count_of_rows(&mut self) -> usize {
        let page = self.page();
        page.group.expect("the page is of a group").rows.len()
    }

    fn text_editor(&mut self) -> Option<ElementSnapshot> {
        let elements = self.cx.update(|window, _| window.elements());
        elements.into_iter().find(|one| {
            let name = one.label().unwrap_or_default();
            name.starts_with("Vars as text") || name.starts_with("ตัวแปร แบบข้อความ")
        })
    }

    fn is_shown_as_text(&mut self) -> bool {
        self.text_editor().is_some()
    }

    fn go_into_the_text(&mut self, by: By) {
        match by {
            By::Mouse => {
                let editor = self.text_editor().expect("the text is shown");
                self.cx
                    .simulate_click(editor.bounds().center(), Modifiers::default());
                self.settle();
            }
            By::Keyboard => {
                for _ in 0..120 {
                    let editor = self.text_editor().expect("the text is shown");
                    if editor.focused() == Some(true) {
                        return;
                    }
                    self.press("tab");
                }
                panic!("the keyboard never reaches the text: {:?}", self.labels());
            }
        }
    }

    fn write_the_variables(&mut self, text: &str, by: By) {
        if !self.is_shown_as_text() {
            self.use_it("variables-switch", by);
        }
        self.go_into_the_text(by);
        self.replace(text);
    }

    fn lines(&mut self) -> String {
        let editor = self.text_editor();
        let text = editor.and_then(|editor| editor.value().map(str::to_owned));
        text.unwrap_or_default().trim_end().to_owned()
    }

    fn says_somewhere(&mut self, text: &str) -> bool {
        self.texts().iter().any(|shown| shown.contains(text))
    }

    fn has_a_draft(&mut self) -> bool {
        self.page().item.draft.is_some()
    }
}

#[gpui_kit::test]
fn the_tab_shows_the_variables_and_hides_the_secret(cx: &mut TestAppContext) {
    in_every_way(cx, |_, app, way| {
        assert_eq!(app.label_of_tab(way.tab()), format!("{} 3", way.tab()));
        for shown in [
            "base_url",
            "http://localhost:3000",
            "log",
            "info",
            "api_token",
        ] {
            assert!(app.shows(shown), "{way:?} {shown}");
        }
        assert!(!app.says(STORED), "{way:?}");
        let about = match (way.language, way.group) {
            ("th", "Orders") => {
                "ใช้ได้ทุก request ใน Orders ไม่ขึ้นกับ Environment ที่เลือก ถ้าชื่อตรงกัน ค่าของ Environment ชนะ"
            }
            ("th", _) => {
                "ใช้ได้ทุก request ใน Refunds ชนะ Vars ของ Collection แต่ถ้าชื่อตรงกับ Environment ค่าของ Environment ชนะ"
            }
            (_, "Orders") => {
                "For every request in Orders, whichever environment is selected. When the names match, the environment wins"
            }
            _ => {
                "For every request in Refunds. Wins over the Collection Vars, but the environment wins when the names match"
            }
        };
        assert!(app.shows(about), "{way:?} {:?}", app.texts());
        let label = app.label(("variable-on", LOG));
        let wanted = if way.language == "th" {
            "ใช้ log"
        } else {
            "Use log"
        };
        assert_eq!(label, wanted);
    });
}

#[gpui_kit::test]
fn a_new_variable_is_saved(cx: &mut TestAppContext) {
    in_every_way(cx, |shop, app, way| {
        app.use_it("add-variable", way.by);
        app.write("region");
        app.press("tab");
        app.write("asia");
        app.press("enter");
        assert_eq!(app.label_of_tab(way.tab()), format!("{} 4", way.tab()));
        assert_eq!(saved(shop, way).len(), 3, "{way:?}");
        app.save(way.by);
        assert_eq!(saved(shop, way)[3], row("region", "asia"), "{way:?}");
    });
}

#[gpui_kit::test]
fn a_renamed_variable_is_saved_with_its_value(cx: &mut TestAppContext) {
    in_every_way(cx, |shop, app, way| {
        app.use_it(("variable-name", LOG), way.by);
        app.replace("log_level");
        app.press("enter");
        app.save(way.by);
        assert_eq!(saved(shop, way)[LOG], row("log_level", "info"), "{way:?}");
        assert_eq!(saved(shop, way).len(), 3, "{way:?}");
    });
}

#[gpui_kit::test]
fn a_changed_value_has_a_mark_until_it_is_saved(cx: &mut TestAppContext) {
    in_every_way(cx, |shop, app, way| {
        app.change_a_value(BASE_URL, TYPED, way.by);
        assert!(app.has(("edited", BASE_URL)), "{way:?}");
        assert!(!app.has(("edited", LOG)), "{way:?}");
        app.save(way.by);
        assert!(!app.has(("edited", BASE_URL)), "{way:?}");
        assert_eq!(
            saved(shop, way)[BASE_URL],
            row("base_url", TYPED),
            "{way:?}"
        );
    });
}

#[gpui_kit::test]
fn a_variable_is_turned_off_and_on(cx: &mut TestAppContext) {
    in_every_way(cx, |shop, app, way| {
        app.use_it(("variable-on", LOG), way.by);
        assert_eq!(app.label_of_tab(way.tab()), format!("{} 2", way.tab()));
        app.save(way.by);
        assert!(!saved(shop, way)[LOG].2, "{way:?}");
        app.use_it(("variable-on", LOG), way.by);
        app.save(way.by);
        assert_eq!(saved(shop, way)[LOG], row("log", "info"), "{way:?}");
    });
}

#[gpui_kit::test]
fn a_variable_made_secret_leaves_the_file_and_the_draft(cx: &mut TestAppContext) {
    in_every_way(cx, |shop, app, way| {
        app.pick_from_the_menu(LOG, "menu-label", 2, way.by);
        assert!(app.has(("reveal", LOG)), "{way:?}");
        assert!(!app.says("info"), "{way:?}");
        assert!(!draft_of(shop, &way.path()).contains("info"), "{way:?}");
        app.save(way.by);
        assert_eq!(saved(shop, way)[LOG].1, None, "{way:?}");
        let stored = shop.secret_on_disk(&way.path(), "log");
        assert_eq!(stored, Some(SecretValue::new("info")), "{way:?}");
    });
}

#[gpui_kit::test]
fn a_secret_is_typed_into_its_secret_file_only(cx: &mut TestAppContext) {
    const NEW: &str = "made-up-typed-1f2e3d4c";
    in_every_way(cx, |shop, app, way| {
        app.change_a_value(TOKEN, NEW, way.by);
        assert!(!app.says(NEW), "{way:?}");
        assert!(!draft_of(shop, &way.path()).contains(NEW), "{way:?}");
        app.save(way.by);
        assert_eq!(saved(shop, way)[TOKEN].1, None, "{way:?}");
        let stored = shop.secret_on_disk(&way.path(), "api_token");
        assert_eq!(stored, Some(SecretValue::new(NEW)), "{way:?}");
    });
}

#[gpui_kit::test]
fn a_shown_secret_is_hidden_when_the_tab_is_left(cx: &mut TestAppContext) {
    in_every_way(cx, |_, app, way| {
        app.use_it(("reveal", TOKEN), way.by);
        assert!(app.says(STORED), "{way:?}");
        app.show_tab(HEADERS, By::Mouse);
        app.show_tab(way.tab(), By::Mouse);
        assert!(app.has(("reveal", TOKEN)), "{way:?}");
        assert!(!app.says(STORED), "{way:?}");
    });
}

#[gpui_kit::test]
fn a_removed_variable_leaves_the_file(cx: &mut TestAppContext) {
    in_every_way(cx, |shop, app, way| {
        app.pick_from_the_menu(LOG, "menu-remove", 3, way.by);
        assert_eq!(app.count_of_rows(), 2, "{way:?}");
        app.save(way.by);
        let names: Vec<_> = saved(shop, way).into_iter().map(|one| one.0).collect();
        assert_eq!(names, ["base_url", "api_token"], "{way:?}");
    });
}

#[gpui_kit::test]
fn discard_brings_the_saved_variables_back(cx: &mut TestAppContext) {
    in_every_way(cx, |shop, app, way| {
        app.change_a_value(BASE_URL, TYPED, way.by);
        app.use_it("restore-request", way.by);
        app.use_it("confirm-discard", way.by);
        assert!(app.shows("http://localhost:3000"), "{way:?}");
        assert!(!app.says(TYPED), "{way:?}");
        assert!(!app.has_a_draft(), "{way:?}");
        assert_eq!(on_disk(shop, &way.path()).variables, variables());
    });
}

#[gpui_kit::test]
fn a_restart_brings_the_changed_variables_back(cx: &mut TestAppContext) {
    for way in every_way() {
        let shop = shop();
        let mut app = open_in(way.language, &shop, cx);
        app.open_group(way.group);
        app.show_tab(way.tab(), way.by);
        app.change_a_value(BASE_URL, TYPED, way.by);
        app.close();
        let mut again = enter(&shop, open_as_saved(&shop.fakes, cx));
        let tab = ["Vars", "ตัวแปร"].into_iter().find(|name| {
            let labels = again.labels();
            labels.iter().any(|label| label.starts_with(name))
        });
        again.show_tab(tab.expect("the tab is there"), way.by);
        assert!(again.shows(TYPED), "{way:?}");
        assert!(again.has(("edited", BASE_URL)), "{way:?}");
        again.close();
    }
}

type WayToLeave = (&'static str, fn(&mut Opened<'_>));

const WAYS_TO_LEAVE: [WayToLeave; 5] = [
    ("another tab", |app| app.show_tab(HEADERS, By::Mouse)),
    ("another request", |app| app.click_row("List")),
    ("another menu", |app| app.press("cmd-5")),
    ("the close of the tab", |app| {
        app.press("cmd-w");
        app.click("keep-and-close");
    }),
    ("the end of the app", |app| {
        app.cx.update(|window, cx| window.press("cmd-q", cx));
        app.cx.run_until_parked();
    }),
];

#[gpui_kit::test]
fn a_value_typed_and_not_left_is_kept_on_every_way_out(cx: &mut TestAppContext) {
    for group in ["Orders", "Refunds"] {
        for (what, leave) in WAYS_TO_LEAVE {
            let shop = shop();
            let mut app = open_requests(&shop, cx);
            app.open_group(group);
            if group == "Refunds" && what == "another request" {
                app.row("List");
            }
            app.show_tab("Vars", By::Mouse);
            app.click(("variable-value", BASE_URL));
            app.replace(TYPED);
            leave(&mut app);
            let path = if group == "Orders" {
                orders()
            } else {
                refunds()
            };
            let draft = draft_of(&shop, &path);
            assert!(draft.contains(TYPED), "{group} {what}: {draft}");
            if !app.cx.windows().is_empty() {
                app.close();
            }
        }
    }
}

#[gpui_kit::test]
fn a_value_typed_and_not_left_is_saved_by_save(cx: &mut TestAppContext) {
    in_every_way(cx, |shop, app, way| {
        app.use_it(("variable-value", BASE_URL), way.by);
        app.replace(TYPED);
        app.save(way.by);
        app.wait_until("the value is in the file", |_| {
            saved(shop, way)[BASE_URL] == row("base_url", TYPED)
        });
    });
}

#[gpui_kit::test]
fn a_variable_without_a_name_stops_the_save_and_keeps_its_text(cx: &mut TestAppContext) {
    for group in ["Orders", "Refunds"] {
        let shop = shop();
        let mut app = open_requests(&shop, cx);
        app.open_group(group);
        app.show_tab("Vars", By::Mouse);
        app.change_a_value(BASE_URL, TYPED, By::Mouse);
        app.click("add-variable");
        app.press("tab");
        app.write("asia");
        app.show_tab(HEADERS, By::Mouse);
        app.press("cmd-s");
        assert!(app.is_shown("Vars"), "{group}");
        assert!(app.is_focused("new-variable-name"), "{group}");
        let path = if group == "Orders" {
            orders()
        } else {
            refunds()
        };
        assert_eq!(on_disk(&shop, &path).variables, variables(), "{group}");
        app.write("region");
        app.press("enter");
        app.save(By::Keyboard);
        let last = on_disk(&shop, &path).variables.pop();
        assert_eq!(last, Some(Variable::plain(variable("region"), "asia")));
        app.close();
    }
}

#[gpui_kit::test]
fn save_and_close_shows_the_variable_without_a_name_instead_of_the_question(
    cx: &mut TestAppContext,
) {
    let shop = shop();
    let mut app = open_requests(&shop, cx);
    app.open_group("Orders");
    app.show_tab("Vars", By::Mouse);
    app.change_a_value(BASE_URL, TYPED, By::Mouse);
    app.click("add-variable");
    app.press("tab");
    app.write("asia");
    app.show_tab(HEADERS, By::Mouse);
    app.press("cmd-w");
    app.click("save-and-close");
    assert!(!app.has("save-and-close"));
    assert!(app.is_shown("Vars"));
    assert!(app.is_focused("new-variable-name"));
    assert_eq!(on_disk(&shop, &orders()).variables, variables());
}

#[gpui_kit::test]
fn a_text_of_a_folder_is_not_shown_in_another_group(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_requests(&shop, cx);
    app.open_group("Refunds");
    app.show_tab("Vars", By::Mouse);
    app.click("add-variable");
    app.press("tab");
    app.write("asia");
    app.click_row("Orders");
    app.show_tab("Vars", By::Mouse);
    assert!(!app.has("new-variable-value"));
    app.click_row("Refunds");
    app.show_tab("Vars", By::Mouse);
    app.click("new-variable-name");
    app.write("region");
    app.press("enter");
    app.save(By::Mouse);
    let last = on_disk(&shop, &refunds()).variables.pop();
    assert_eq!(last, Some(Variable::plain(variable("region"), "asia")));
    assert_eq!(on_disk(&shop, &orders()).variables, variables());
}

#[gpui_kit::test]
fn a_name_the_environment_has_too_says_who_wins(cx: &mut TestAppContext) {
    for (language, tab, words) in [
        ("en", "Vars", "dev uses the environment value"),
        ("th", "ตัวแปร", "dev ใช้ค่าของ Environment แทน"),
    ] {
        for group in ["Orders", "Refunds"] {
            let shop = shop();
            let mut app = open_in(language, &shop, cx);
            app.open_group(group);
            app.show_tab(tab, By::Mouse);
            assert!(!app.shows(words), "{group}");
            app.send(Command::UseEnvironment(Some(dev())));
            app.wait_until("the page knows the environment", |app| app.shows(words));
            let said = app.texts().into_iter().filter(|text| text == words);
            assert_eq!(said.count(), 2, "base_url and api_token are in dev too");
            app.close();
        }
    }
}

#[gpui_kit::test]
fn a_value_of_a_script_is_kept_in_the_group_when_asked(cx: &mut TestAppContext) {
    for way in every_way() {
        let shop = shop();
        shop.put_local(&way.path(), "order_id", "1042");
        let mut app = open_in(way.language, &shop, cx);
        app.open_group(way.group);
        app.show_tab(way.tab(), way.by);
        let place = (0..app.count_of_rows()).find(|place| app.name_in(*place) == "order_id");
        let place = place.expect("the value of the script is shown");
        assert_eq!(app.find(("variable-on", place)).disabled(), Some(true));
        app.use_it(("save-local", place), way.by);
        app.wait_until("the value is in the file", |_| {
            saved(&shop, way).contains(&row("order_id", "1042"))
        });
        app.close();
    }
}

#[gpui_kit::test]
fn a_right_click_opens_the_menu_and_another_document_closes_it(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_requests(&shop, cx);
    app.open_group("Orders");
    app.show_tab("Vars", By::Mouse);
    app.cx
        .update(|window, cx| window.right_click(("variable-value", LOG), cx));
    app.settle();
    assert!(app.has("menu-rename"));
    app.send(Command::Request(RequestCommand::Show(refunds())));
    assert_eq!(app.menu(), Menu::Request);
    assert!(!app.has("menu-rename"));
}

const AS_TEXT: &str = "base_url: http://localhost:3000\nlog: info\napi_token: ***";
const BROKEN: &str = "base_url: http://typed.test\nlog\napi_token: ***";

fn path_of(group: &str) -> DocPath {
    if group == "Orders" {
        orders()
    } else {
        refunds()
    }
}

#[gpui_kit::test]
fn the_text_has_a_line_for_each_variable_and_hides_the_secret(cx: &mut TestAppContext) {
    in_every_way(cx, |_, app, way| {
        app.use_it("variables-switch", way.by);
        assert!(app.is_shown_as_text(), "{way:?} {:?}", app.labels());
        assert_eq!(app.lines(), AS_TEXT, "{way:?}");
        assert!(!app.says_somewhere(STORED), "{way:?}");
        assert!(!app.has("add-variable"), "{way:?}");
        let (hint, back) = if way.language == "th" {
            ("บรรทัดละหนึ่งตัวแปร เขียนเป็น ชื่อ: ค่า", "กลับไปตาราง")
        } else {
            (
                "One variable per line, as name: value.",
                "Back to the table",
            )
        };
        assert!(app.says_somewhere(hint), "{way:?} {:?}", app.texts());
        assert_eq!(app.label("variables-switch"), back);
    });
}

#[gpui_kit::test]
fn the_variables_are_saved_as_their_text_says(cx: &mut TestAppContext) {
    in_every_way(cx, |shop, app, way| {
        let text = "base_url: http://typed.test\n# log: info\nregion: asia\napi_token: ***";
        app.write_the_variables(text, way.by);
        app.save(way.by);
        let off = ("log".to_owned(), Some("info".to_owned()), false);
        let secret = ("api_token".to_owned(), None, true);
        let wanted = [row("base_url", TYPED), off, row("region", "asia"), secret];
        assert_eq!(saved(shop, way), wanted, "{way:?}");
        let stored = shop.secret_on_disk(&way.path(), "api_token");
        assert_eq!(stored, Some(SecretValue::new(STORED)), "{way:?}");
        assert!(app.is_shown_as_text(), "{way:?}");
        assert_eq!(app.label_of_tab(way.tab()), format!("{} 3", way.tab()));
    });
}

#[gpui_kit::test]
fn a_line_taken_out_of_the_text_takes_its_variable_out(cx: &mut TestAppContext) {
    in_every_way(cx, |shop, app, way| {
        app.write_the_variables("log: info", way.by);
        app.save(way.by);
        assert_eq!(saved(shop, way), [row("log", "info")], "{way:?}");
        let stored = shop.secret_on_disk(&way.path(), "api_token");
        assert_eq!(stored, None, "{way:?}");
    });
}

#[gpui_kit::test]
fn a_secret_typed_in_the_text_goes_to_its_secret_file_only(cx: &mut TestAppContext) {
    const NEW: &str = "made-up-typed-1f2e3d4c";
    in_every_way(cx, |shop, app, way| {
        app.write_the_variables(&AS_TEXT.replace("***", NEW), way.by);
        app.press("escape");
        app.press("tab");
        assert_eq!(app.lines(), AS_TEXT, "{way:?}");
        assert!(!app.says_somewhere(NEW), "{way:?} {:?}", app.texts());
        assert!(!draft_of(shop, &way.path()).contains(NEW), "{way:?}");
        app.save(way.by);
        assert_eq!(saved(shop, way)[TOKEN].1, None, "{way:?}");
        let stored = shop.secret_on_disk(&way.path(), "api_token");
        assert_eq!(stored, Some(SecretValue::new(NEW)), "{way:?}");
    });
}

#[gpui_kit::test]
fn the_way_back_shows_what_was_typed_in_the_table(cx: &mut TestAppContext) {
    in_every_way(cx, |_, app, way| {
        app.write_the_variables(&AS_TEXT.replace("info", "debug"), way.by);
        if way.by == By::Keyboard {
            app.press("escape");
        }
        app.use_it("variables-switch", way.by);
        assert!(!app.is_shown_as_text(), "{way:?}");
        assert!(app.says("debug"), "{way:?} {:?}", app.texts());
        assert!(app.has(("edited", LOG)), "{way:?}");
        assert!(!app.has(("edited", BASE_URL)), "{way:?}");
    });
}

#[gpui_kit::test]
fn a_line_that_cannot_be_read_stops_the_save_and_says_why(cx: &mut TestAppContext) {
    in_every_way(cx, |shop, app, way| {
        app.write_the_variables(BROKEN, way.by);
        app.show_tab(HEADERS, By::Mouse);
        app.press("cmd-s");
        assert!(app.is_shown(way.tab()), "{way:?}");
        let editor = app.text_editor().expect("the text is shown");
        assert_eq!(editor.focused(), Some(true), "{way:?}");
        assert_eq!(on_disk(shop, &way.path()).variables, variables());
        assert_eq!(app.lines(), BROKEN, "{way:?}");
        let why = if way.language == "th" {
            "เขียนบรรทัดนี้เป็น ชื่อ: ค่า"
        } else {
            "Write this line as name: value"
        };
        assert!(app.says_somewhere(why), "{way:?} {:?}", app.texts());

        app.replace(&BROKEN.replace("log", "log: debug"));
        assert!(!app.says_somewhere(why), "{way:?}");
        app.save(way.by);
        assert_eq!(saved(shop, way)[LOG], row("log", "debug"), "{way:?}");
    });
}

#[gpui_kit::test]
fn a_text_typed_and_not_left_is_kept_on_every_way_out(cx: &mut TestAppContext) {
    for group in ["Orders", "Refunds"] {
        for (what, leave) in WAYS_TO_LEAVE {
            let shop = shop();
            let mut app = open_requests(&shop, cx);
            app.open_group(group);
            if group == "Refunds" && what == "another request" {
                app.row("List");
            }
            app.show_tab("Vars", By::Mouse);
            app.write_the_variables(&AS_TEXT.replace("info", "typed-level"), By::Mouse);
            leave(&mut app);
            let draft = draft_of(&shop, &path_of(group));
            assert!(draft.contains("typed-level"), "{group} {what}: {draft}");
            if !app.cx.windows().is_empty() {
                app.close();
            }
        }
    }
}

#[gpui_kit::test]
fn the_app_asks_before_it_ends_with_a_text_it_cannot_read(cx: &mut TestAppContext) {
    in_every_way(cx, |_, app, way| {
        app.write_the_variables(BROKEN, way.by);
        app.press("cmd-q");
        assert!(app.has("stay-here"), "{way:?} {:?}", app.labels());
        let words = if way.language == "th" {
            format!("ข้อความที่พิมพ์ไว้ใน {} ยังไม่อยู่ในร่าง", way.group)
        } else {
            format!("Text you typed in {} is not in your draft", way.group)
        };
        assert!(app.says_somewhere(&words), "{way:?} {:?}", app.texts());
        app.use_it("stay-here", way.by);
        assert_eq!(app.lines(), BROKEN, "{way:?}");
    });
}

#[gpui_kit::test]
fn a_text_that_cannot_be_read_waits_in_its_own_group(cx: &mut TestAppContext) {
    for (group, other) in [("Orders", "Refunds"), ("Refunds", "Orders")] {
        let shop = shop();
        let mut app = open_requests(&shop, cx);
        app.click_arrow("Orders");
        app.click_row(group);
        app.show_tab("Vars", By::Mouse);
        app.write_the_variables(BROKEN, By::Mouse);
        app.click_row(other);
        app.show_tab("Vars", By::Mouse);
        assert!(!app.is_shown_as_text(), "{group}");
        assert!(!app.says_somewhere(TYPED), "{group}");
        assert_eq!(app.label("variables-switch"), "Bulk edit", "{group}");
        app.click("variables-switch");
        assert_eq!(app.lines(), AS_TEXT, "{group}");
        app.click_row(group);
        app.show_tab("Vars", By::Mouse);
        assert_eq!(app.lines(), BROKEN, "{group}");
        app.close();
    }
}

#[gpui_kit::test]
fn discard_drops_a_text_that_cannot_be_read(cx: &mut TestAppContext) {
    in_every_way(cx, |shop, app, way| {
        app.write_the_variables(&AS_TEXT.replace("info", "debug"), way.by);
        app.show_tab(HEADERS, By::Mouse);
        app.show_tab(way.tab(), By::Mouse);
        app.write_the_variables(BROKEN, way.by);
        app.show_tab(HEADERS, By::Mouse);
        app.show_tab(way.tab(), By::Mouse);
        app.use_it("restore-request", way.by);
        app.use_it("confirm-discard", way.by);
        assert_eq!(app.lines(), AS_TEXT, "{way:?}");
        assert!(!app.has_a_draft(), "{way:?}");
        assert_eq!(on_disk(shop, &way.path()).variables, variables());
    });
}

#[gpui_kit::test]
fn a_text_typed_over_newer_values_asks_which_one_stays(cx: &mut TestAppContext) {
    for answer in ["use-typed-text", "use-new-values"] {
        in_every_way(cx, |shop, app, way| {
            app.write_the_variables(&AS_TEXT.replace("info", "debug"), way.by);
            let newer = |group: Group| Group {
                variables: vec![
                    Variable::plain(variable("log"), "newer"),
                    Variable::secret(variable("api_token")),
                ],
                ..group
            };
            let document = if way.group == "Orders" {
                Document::Collection(newer(collection()))
            } else {
                Document::Folder(newer(folder()))
            };
            shop.edit_outside(&way.path(), document);
            app.settle();
            app.show_tab(HEADERS, By::Mouse);
            app.show_tab(way.tab(), By::Mouse);
            assert!(app.lines().contains("log: debug"), "{way:?}");
            app.use_it(answer, way.by);
            assert!(!app.has(answer), "{way:?}");
            let (kept, given_up) = if answer == "use-typed-text" {
                ("log: debug", "log: newer")
            } else {
                ("log: newer", "log: debug")
            };
            assert!(app.lines().contains(kept), "{way:?}");
            assert!(!app.lines().contains(given_up), "{way:?}");
            assert_eq!(app.has_a_draft(), answer == "use-typed-text", "{way:?}");
        });
    }
}

#[gpui_kit::test]
fn a_variable_named_docs_has_no_mark_when_only_the_docs_changed(cx: &mut TestAppContext) {
    for (group, tab) in [("Orders", "Overview"), ("Refunds", "Docs")] {
        let with_docs = |group: Group| Group {
            variables: vec![Variable::plain(variable("docs"), "on")],
            ..group
        };
        let shop = shop_of(with_docs(collection()), with_docs(folder()));
        let mut app = open_requests(&shop, cx);
        app.open_group(group);
        app.show_tab(tab, By::Mouse);
        app.click("docs-start");
        app.write("How to start");
        app.show_tab("Vars", By::Mouse);
        assert!(app.has_a_draft(), "{group}");
        assert!(!app.has(("edited", 0_usize)), "{group}");
        app.change_a_value(0, "off", By::Mouse);
        assert!(app.has(("edited", 0_usize)), "{group}");
        app.close();
    }
}

fn in_returns(below: &str) -> DocPath {
    path(&format!("collections/orders/returns/{below}"))
}

fn shop_of_three_folders() -> Shop {
    let shop = shop();
    let named = |name: &str| {
        Document::Folder(Group {
            name: name.to_owned(),
            variables: variables(),
            ..Group::default()
        })
    };
    let documents = &shop.workspace.documents;
    documents.edit_outside(in_returns("folder.yaml"), named("Returns"));
    documents.edit_outside(
        path("collections/orders/refunds/partial/folder.yaml"),
        named("Partial"),
    );
    shop
}

impl Opened<'_> {
    fn place_of_text(&mut self, text: &str) -> Bounds<Pixels> {
        let elements = self.cx.update(|window, _| texts(window));
        let found = elements.into_iter().find(|one| one.text() == text);
        found.expect("the text is shown").bounds()
    }

    fn open_vars_of(&mut self, group: &str) {
        self.click_arrow("Orders");
        if group == "Partial" {
            self.click_arrow("Refunds");
        }
        self.click_row(group);
        self.show_tab("Vars", By::Mouse);
    }

    fn move_refunds_to_returns(&mut self) {
        let row = self.row("Refunds");
        self.click(("row-menu", row));
        self.click("tree-move-to");
        self.click("destination-1");
        self.wait_until("the move is said", |app| {
            app.says("Moved \"Refunds\" to \"Returns\"")
        });
    }

    fn take_the_move_back(&mut self) {
        self.click("tree-undo");
        self.wait_until("the move is undone", |app| app.says("Moved back"));
    }
}

#[gpui_kit::test]
fn a_text_that_cannot_be_read_goes_with_its_folder(cx: &mut TestAppContext) {
    for (group, home, new_home) in [
        ("Refunds", refunds(), in_returns("refunds/folder.yaml")),
        (
            "Partial",
            path("collections/orders/refunds/partial/folder.yaml"),
            in_returns("refunds/partial/folder.yaml"),
        ),
    ] {
        for is_taken_back in [false, true] {
            let what = format!("{group}, taken back: {is_taken_back}");
            let shop = shop_of_three_folders();
            let mut app = open_requests(&shop, cx);
            app.open_vars_of(group);
            app.write_the_variables(BROKEN, By::Mouse);
            app.move_refunds_to_returns();
            if is_taken_back {
                app.take_the_move_back();
            }
            let now = if is_taken_back { &home } else { &new_home };
            assert_eq!(app.page().item.path, *now, "{what}");
            app.show_tab("Vars", By::Mouse);
            assert!(app.is_shown_as_text(), "{what}");
            assert_eq!(app.lines(), BROKEN, "{what}");
            app.go_into_the_text(By::Mouse);
            app.replace(&AS_TEXT.replace("info", "debug"));
            app.save(By::Mouse);
            let log = on_disk(&shop, now).variables.swap_remove(LOG);
            assert_eq!(log, Variable::plain(variable("log"), "debug"), "{what}");
            app.close();
        }
    }
}

#[gpui_kit::test]
fn a_variable_without_a_name_goes_with_its_folder(cx: &mut TestAppContext) {
    for (is_undone, home) in [
        (false, in_returns("refunds/folder.yaml")),
        (true, refunds()),
    ] {
        let shop = shop_of_three_folders();
        let mut app = open_requests(&shop, cx);
        app.open_vars_of("Refunds");
        app.click("add-variable");
        app.press("tab");
        app.write("asia");
        app.move_refunds_to_returns();
        if is_undone {
            app.take_the_move_back();
        }
        app.show_tab("Vars", By::Mouse);
        assert!(app.has("new-variable-name"), "undone: {is_undone}");
        app.click("new-variable-name");
        app.write("region");
        app.press("enter");
        app.save(By::Mouse);
        let last = on_disk(&shop, &home).variables.pop();
        assert_eq!(last, Some(Variable::plain(variable("region"), "asia")));
        app.close();
    }
}

#[gpui_kit::test]
fn a_text_that_cannot_be_read_stays_in_a_renamed_folder(cx: &mut TestAppContext) {
    let shop = shop();
    let mut app = open_requests(&shop, cx);
    app.open_vars_of("Refunds");
    app.write_the_variables(BROKEN, By::Mouse);
    let name = NewName::parse("Money back").expect("the name is free");
    let path = refunds();
    app.send(Command::Request(RequestCommand::Tree(
        TreeCommand::Rename { path, name },
    )));
    app.wait_until("the folder has its new name", |app| {
        app.page().item.name == "Money back"
    });
    assert_eq!(app.lines(), BROKEN);
    app.close();
}

fn shop_of_two_folders_with_one_file_name() -> Shop {
    let shop = shop_of_three_folders();
    for (file, name) in [("later", "Later"), ("later/returns", "Money back")] {
        let file = format!("collections/orders/{file}/folder.yaml");
        let folder = Group {
            name: name.to_owned(),
            variables: variables(),
            ..Group::default()
        };
        let documents = &shop.workspace.documents;
        documents.edit_outside(path(&file), Document::Folder(folder));
    }
    shop
}

#[gpui_kit::test]
fn a_text_that_cannot_be_read_stays_with_its_folder_where_another_one_was(cx: &mut TestAppContext) {
    let shop = shop_of_two_folders_with_one_file_name();
    let mut app = open_requests(&shop, cx);
    app.click_arrow("Orders");
    app.click_arrow("Later");
    app.click_row("Money back");
    app.show_tab("Vars", By::Mouse);
    app.write_the_variables(BROKEN, By::Mouse);
    let money_back = path("collections/orders/later/returns/folder.yaml");
    let steps = [
        (in_returns("folder.yaml"), refunds(), "Returns", "Refunds"),
        (money_back, orders(), "Money back", "Orders"),
    ];
    for (item, into, name, group) in steps {
        let place = Place::at_the_end_of(&into);
        let command = TreeCommand::Move { item, place };
        app.send(Command::Request(RequestCommand::Tree(command)));
        let said = format!("Moved \"{name}\" to \"{group}\"");
        app.wait_until("the move is said", |app| app.says(&said));
    }
    let now = in_returns("folder.yaml");
    assert_eq!(app.page().item.path, now);
    app.show_tab("Vars", By::Mouse);
    app.go_into_the_text(By::Mouse);
    app.replace(&AS_TEXT.replace("info", "debug"));
    app.save(By::Mouse);
    let first = path("collections/orders/refunds/returns/folder.yaml");
    for (folder, value) in [(now, "debug"), (first, "info")] {
        let log = on_disk(&shop, &folder).variables.swap_remove(LOG);
        assert_eq!(log, Variable::plain(variable("log"), value), "{folder}");
    }
    app.close();
}

#[gpui_kit::test]
fn a_text_that_cannot_be_read_stays_when_the_folder_becomes_a_repository(cx: &mut TestAppContext) {
    let shop = shop();
    shop.workspace.git.switch_to(no_git());
    let mut app = open_requests(&shop, cx);
    app.open_vars_of("Refunds");
    app.write_the_variables(BROKEN, By::Mouse);
    shop.switch_git_to("main");
    app.settle();
    assert!(app.is_shown_as_text());
    assert_eq!(app.lines(), BROKEN);
    app.close();
}

#[gpui_kit::test]
fn a_value_and_its_labels_fit_in_the_smallest_window(cx: &mut TestAppContext) {
    for (language, tab, covered, secret) in [
        ("en", "Vars", "dev uses the environment value", "Secret"),
        ("th", "ตัวแปร", "dev ใช้ค่าของ Environment แทน", "ลับ"),
    ] {
        let shop = shop();
        let mut app = open_in(language, &shop, cx);
        app.cx.simulate_resize(size(px(900.), px(624.)));
        app.open_group("Orders");
        app.show_tab(tab, By::Mouse);
        app.send(Command::UseEnvironment(Some(dev())));
        app.wait_until("the page knows the environment", |app| app.shows(covered));
        let header = app.place_of_text("Value").left();
        let value = app.place_of_text("http://localhost:3000").left();
        assert!((header - value).abs() < px(2.), "{header:?} {value:?}");
        for (row, value, label) in [
            (BASE_URL, "http://localhost:3000", covered),
            (TOKEN, "••••••••••••", secret),
        ] {
            let value = app.place_of_text(value);
            let label = app.place_of_text(label);
            let line = app.find(("variable-value", row)).bounds();
            assert!(line.size.height <= px(42.), "{language} {row}: {line:?}");
            let next = app.find(("copy", row)).bounds();
            assert!(value.size.width > px(90.), "{language} {row}: {value:?}");
            assert!(!value.intersects(&label), "{language} {row}: {label:?}");
            assert!(value.right() <= next.left(), "{language} {row}: {value:?}");
            for shown in [value, label] {
                assert!(shown.top() >= line.top(), "{language} {row}: {shown:?}");
                assert!(
                    shown.bottom() <= line.bottom(),
                    "{language} {row}: {shown:?}"
                );
            }
        }
        app.close();
    }
}

#[gpui_kit::test]
fn the_name_of_a_folder_follows_the_rules_of_the_tree(cx: &mut TestAppContext) {
    for (language, tab, taken, invalid) in [
        (
            "en",
            "Settings",
            "This name is in use",
            "This cannot be a file name. Use a letter or a number.",
        ),
        (
            "th",
            "Settings",
            "ชื่อนี้มีแล้ว",
            "ใช้เป็นชื่อไฟล์ไม่ได้ ใส่ตัวอักษรหรือตัวเลขด้วย",
        ),
    ] {
        for by in [By::Mouse, By::Keyboard] {
            let shop = shop_of_three_folders();
            let mut app = open_in(language, &shop, cx);
            app.open_group("Refunds");
            app.click_arrow("Orders");
            app.show_tab(tab, by);
            for (typed, why) in [("returns", taken), (" Returns ", taken), ("...", invalid)] {
                app.type_in("folder-name", typed, by);
                assert!(
                    app.says(why),
                    "{language} {by:?} {typed}: {:?}",
                    app.texts()
                );
                app.save(by);
                let name = on_disk(&shop, &refunds()).name;
                assert_eq!(name, "Refunds", "{language} {by:?} {typed}");
            }
            app.type_in("folder-name", "Money ", by);
            app.write("back ");
            assert!(!app.says(taken) && !app.says(invalid), "{language} {by:?}");
            app.save(by);
            let name = on_disk(&shop, &refunds()).name;
            assert_eq!(name, "Money back", "{language} {by:?}");
            app.close();
        }
    }
}

#[gpui_kit::test]
fn the_app_ends_without_asking_about_the_text_of_a_deleted_folder(cx: &mut TestAppContext) {
    for is_deleted_here in [true, false] {
        for returns in [false, true] {
            let what = format!("here: {is_deleted_here}, returns: {returns}");
            let shop = shop();
            let mut app = open_requests(&shop, cx);
            app.open_vars_of("Refunds");
            app.write_the_variables(BROKEN, By::Mouse);
            app.show_tab(HEADERS, By::Mouse);
            let file = shop.workspace.documents.load(&refunds());
            let file = file.expect("the folder is there").document;
            if is_deleted_here {
                let row = app.row("Refunds");
                app.click(("row-menu", row));
                app.click("tree-delete");
                app.click("confirm-delete");
            } else {
                shop.delete_outside(&refund());
                shop.delete_outside(&refunds());
            }
            app.wait_until("the folder is gone", |app| {
                app.settle();
                app.tabs().is_empty()
            });
            if returns {
                shop.edit_outside(&refunds(), file);
                app.settle();
                app.click_row("Refunds");
                app.show_tab("Vars", By::Mouse);
                assert_eq!(app.is_shown_as_text(), !is_deleted_here, "{what}");
                if !is_deleted_here {
                    assert_eq!(app.lines(), BROKEN, "{what}");
                }
            }
            let asks = returns && !is_deleted_here;
            app.cx.simulate_keystrokes("cmd-q");
            let is_open = !app.cx.windows().is_empty();
            assert_eq!(is_open, asks, "{what}");
            if is_open {
                assert!(app.has("stay-here"), "{what}");
                app.close();
            }
        }
    }
}

#[gpui_kit::test]
fn a_long_environment_name_ends_inside_its_label(cx: &mut TestAppContext) {
    let shop = shop();
    let name = "a-very-long-name-of-an-environment-".repeat(4);
    let Document::Environment(mut environment) = dev_document() else {
        unreachable!("dev is an environment");
    };
    environment.name.clone_from(&name);
    let documents = &shop.workspace.documents;
    documents.edit_outside(dev(), Document::Environment(environment));
    let mut app = open_requests(&shop, cx);
    app.cx.simulate_resize(size(px(900.), px(624.)));
    app.open_group("Orders");
    app.show_tab("Vars", By::Mouse);
    app.send(Command::UseEnvironment(Some(dev())));
    let covered = format!("{name} uses the environment value");
    app.wait_until("the page knows the environment", |app| app.shows(&covered));
    let label = app.place_of_text(&covered);
    let line = app.find(("variable-value", BASE_URL)).bounds();
    assert!(label.right() < line.right(), "{label:?} {line:?}");
}

#[gpui_kit::test]
fn a_variable_just_added_to_a_folder_is_whole_in_the_smallest_window(cx: &mut TestAppContext) {
    for count in (4..12_usize).chain([40]) {
        let rows = (0..count).map(|index| Variable::plain(variable(&format!("name_{index}")), "1"));
        let with_many = Group {
            variables: rows.collect(),
            ..folder()
        };
        let shop = shop_of(collection(), with_many);
        let mut app = open_requests(&shop, cx);
        app.cx.simulate_resize(size(px(900.), px(624.)));
        app.open_vars_of("Refunds");
        app.click("add-variable");
        app.write("zone");
        app.press("enter");
        assert!(app.shows_the_whole_variable(count), "{count}");
        app.close();
    }
}

#[gpui_kit::test]
fn a_value_opened_after_a_new_variable_of_a_collection_stays_on_the_screen(
    cx: &mut TestAppContext,
) {
    let rows = (0..40).map(|index| Variable::plain(variable(&format!("name_{index}")), "1"));
    let with_many = Group {
        variables: rows.collect(),
        ..collection()
    };
    let shop = shop_of(with_many, folder());
    let mut app = open_requests(&shop, cx);
    app.cx.simulate_resize(size(px(900.), px(624.)));
    app.open_vars_of("Orders");
    app.click("add-variable");
    app.write("zone");
    app.press("tab");
    app.write("here");
    app.click(("variable-value", 0_usize));

    assert_eq!(app.count_of_rows(), 41);
    assert!(app.has("edit-value-0"), "{:?}", app.texts());
    app.replace("typed-after");
    app.press("enter");
    assert!(app.says("typed-after"), "{:?}", app.texts());
    app.close();
}
