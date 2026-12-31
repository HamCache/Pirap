mod common;

use std::collections::BTreeSet;

use common::shop::{Shop, dev, env_file, values};
use common::{Fakes, Opened, open};
use gpui_kit::TestAppContext;
use gpui_kit::test::TestQueryExt as _;
use pirap_domain::Settings;
use pirap_ui::dev::states::environment;
use pirap_ui::model::Menu;
use pirap_ui::parts::Toast;
use pirap_ui::text::Msg;

const ROWS: usize = 32;

fn focused(app: &mut Opened<'_>) -> Option<String> {
    app.cx.update(|window, _| {
        let elements = window.elements().into_iter();
        let mut focused = elements.filter(|element| element.focused() == Some(true));
        focused.find_map(|element| element.label().map(str::to_owned))
    })
}

fn reached(app: &mut Opened<'_>, key: &str, presses: usize) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    for _ in 0..presses {
        app.press(key);
        seen.extend(focused(app));
    }
    seen
}

fn tab_until(app: &mut Opened<'_>, row: (&'static str, usize)) {
    for _ in 0..4 * ROWS {
        if app.has(row) {
            return;
        }
        app.press("tab");
    }
    panic!("{row:?} cannot be reached");
}

fn missing(seen: &BTreeSet<String>, label: impl Fn(usize) -> String) -> Vec<String> {
    (0..ROWS)
        .map(label)
        .filter(|label| !seen.contains(label))
        .collect()
}

fn with_many_variables() -> Shop {
    let names: Vec<String> = (0..ROWS).map(|row| format!("name_{row}")).collect();
    let rows: Vec<(&str, &str)> = names.iter().map(|name| (name.as_str(), "v")).collect();
    Shop::with([(dev(), values(&rows))])
}

fn with_many_environments() -> Shop {
    let names = (0..ROWS).map(|index| environment(&format!("env{index:02}")));
    Shop::with(names.map(|name| (name, values(&[("a", "b")]))))
}

#[gpui_kit::test]
fn every_variable_can_be_reached_with_tab(cx: &mut TestAppContext) {
    let shop = with_many_variables();
    let mut app = shop.open(Menu::Environment, cx);
    app.click(("variable-name", 0_usize));
    app.press("escape");
    let copy = |row| format!("Copy name_{row}");
    let seen = reached(&mut app, "tab", 4 * ROWS + 20);
    assert_eq!(missing(&seen, copy), Vec::<String>::new());

    app.click("add-variable");
    app.press("escape");
    let seen = reached(&mut app, "shift-tab", 4 * ROWS + 20);
    assert_eq!(missing(&seen, copy), Vec::<String>::new());
}

#[gpui_kit::test]
fn every_environment_can_be_reached_with_tab(cx: &mut TestAppContext) {
    let shop = with_many_environments();
    let mut app = shop.open(Menu::Environment, cx);
    app.click("new-environment");
    app.press("escape");
    let seen = reached(&mut app, "tab", 2 * ROWS + 40);
    let named = |index| format!("env{index:02}");
    assert_eq!(missing(&seen, named), Vec::<String>::new());
}

#[gpui_kit::test]
fn every_imported_row_can_be_reached_with_tab(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let lines: Vec<String> = (0..ROWS).map(|row| format!("NAME_{row}=v")).collect();
    shop.fakes.files.put(env_file(), lines.join("\n"));
    let mut app = shop.open(Menu::Environment, cx);
    app.click("import");
    let seen = reached(&mut app, "tab", 3 * ROWS + 40);
    let is_named = |row: usize| {
        let name = format!("NAME_{row}");
        let mut words = seen.iter().map(|label| label.split([' ', ',', ':']));
        words.any(|mut words| words.any(|word| word == name))
    };
    let missing: Vec<usize> = (0..ROWS).filter(|row| !is_named(*row)).collect();
    assert_eq!(missing, Vec::<usize>::new(), "{seen:?}");
}

#[gpui_kit::test]
fn an_import_does_not_move_the_table_below_it(cx: &mut TestAppContext) {
    let shop = with_many_variables();
    let lines: Vec<String> = (0..ROWS).map(|row| format!("NAME_{row}=v")).collect();
    shop.fakes.files.put(env_file(), lines.join("\n"));
    let mut app = shop.open(Menu::Environment, cx);
    app.click(("variable-name", 0_usize));
    app.press("escape");
    let further = ("variable-name", 25_usize);
    tab_until(&mut app, further);
    assert!(!app.has(("variable-name", 0_usize)));
    app.click("import");
    assert!(app.has(("choose-imported", 0_usize)));
    tab_until(&mut app, ("choose-imported", 25_usize));
    assert!(!app.has(("choose-imported", 0_usize)));
    app.click("leave-import");
    assert!(app.has(further));
    app.click("import");
    assert!(app.has(("choose-imported", 0_usize)));
}

#[gpui_kit::test]
fn the_highlight_of_a_long_list_stays_in_view(cx: &mut TestAppContext) {
    let shop = with_many_environments();
    let mut app = shop.open(Menu::Environment, cx);
    app.click("environment");
    for (key, choice) in [("end", ROWS), ("home", 0), ("end", ROWS)] {
        app.press(key);
        let list = app.find("choices").bounds();
        let highlighted = app.find(("choice", choice)).bounds();
        assert!(list.contains(&highlighted.center()), "{key}");
    }
    app.press("enter");
    app.click("environment");
    let list = app.find("choices").bounds();
    let chosen = app.find(("choice", ROWS)).bounds();
    assert!(list.contains(&chosen.center()));
}

#[gpui_kit::test]
fn a_failure_told_over_a_question_can_be_dismissed_after_it(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("set-history");
    app.click("clear-history");
    let shell = app.shell.clone();
    let toasts = shell.read_with(app.cx, |shell, _| shell.toasts.clone());
    let failure = Toast::Problem(Msg::ToastDiskFull);
    app.cx
        .update(|_, cx| toasts.update(cx, |toasts, cx| toasts.show(failure, cx)));
    app.settle();
    let over = reached(&mut app, "tab", 12);
    assert!(
        over.contains("Cancel") && !over.contains("Dismiss"),
        "{over:?}"
    );
    app.click("leave-question");
    let after = reached(&mut app, "tab", 60);
    assert!(after.contains("Dismiss"), "{after:?}");
}
