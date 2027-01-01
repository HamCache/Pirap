use gpui_kit::test::{ElementSnapshot, TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{ElementId, Modifiers, TestAppContext};
use pirap_application::ports::DocumentStore as _;
use pirap_domain::{DocPath, Document, Group, SecretValue, Variable, VariableValue};
use pirap_ui::dev::states::variable;
use pirap_ui::screens::request::model::RequestCommand;
use pirap_ui::shared::{Command, Menu};

use super::common::requests::{enter, open_requests};
use super::common::shop::{Shop, dev, head};
use super::common::{Opened, open_as_saved};
use super::{By, HEADERS, collection, folder, on_disk, open_in, orders, refunds, shop_of};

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
