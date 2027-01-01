mod common;

use common::Opened;
use common::requests::{self, in_orders, open_requests};
use common::shop::{Shop, dev, dev_document, pairs, staging, values};
use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
use gpui_kit::{MouseButton, TestAppContext, px, size};
use pirap_application::ports::{DocumentStore as _, StoreError};
use pirap_domain::{Document, FormatVersion};
use pirap_ui::screens::environment::model::EnvironmentModel;
use pirap_ui::screens::environment::states::guarded;
use pirap_ui::screens::request::model::{Question, RequestModel};
use pirap_ui::shared::Menu;

const BASE_URL: usize = 0;
const LOG: usize = 1;
const API_TOKEN: usize = 2;
const ORDER_ID: usize = 3;
const DEV: usize = 0;
const STAGING: usize = 1;
const HIDDEN: &str = "••••••••••••";

#[derive(Debug, Clone, Copy)]
enum By {
    Mouse,
    RightClick,
    Keys,
}

const EACH_WAY: [By; 3] = [By::Mouse, By::RightClick, By::Keys];

fn open_menu(app: &mut Opened<'_>, of: &'static str, index: usize, by: By) {
    let (more, row) = match of {
        "variable" => ("variable-menu", "variable-value"),
        _ => ("environment-menu", "environment"),
    };
    match by {
        By::Mouse => app.click((more, index)),
        By::RightClick => {
            app.cx
                .update(|window, cx| window.right_click((row, index), cx));
            app.settle();
        }
        By::Keys => {
            app.click((more, index));
            app.press("escape");
            assert!(!app.has("menu"));
            app.press("enter");
        }
    }
    assert!(app.has("menu"), "{by:?}");
}

fn pick(app: &mut Opened<'_>, of: &'static str, index: usize, by: By, item: (&'static str, usize)) {
    open_menu(app, of, index, by);
    let (id, place) = item;
    match by {
        By::Mouse | By::RightClick => app.click(id),
        By::Keys => {
            for _ in 0..place {
                app.press("down");
            }
            app.press("enter");
        }
    }
    assert!(!app.has("menu"), "{by:?}");
}

fn in_each_way(cx: &mut TestAppContext, check: impl Fn(&Shop, &mut Opened<'_>, By)) {
    for by in EACH_WAY {
        let shop = Shop::usual();
        shop.put_local(&dev(), "order_id", "1042");
        let mut app = shop.open(Menu::Environment, cx);
        check(&shop, &mut app, by);
        assert!(!app.has("toast") || app.says("Deleted dev"), "{by:?}");
        app.close();
    }
}

fn enabled_on_disk(shop: &Shop, name: &str) -> bool {
    let loaded = shop.workspace.documents.load(&dev());
    let loaded = loaded.expect("the document is there");
    let Document::Environment(environment) = loaded.document else {
        unreachable!("dev is an environment");
    };
    let mut rows = environment.variables.into_iter();
    rows.any(|row| row.name.as_str() == name && row.enabled)
}

#[gpui_kit::test]
fn a_variable_is_renamed_from_its_menu(cx: &mut TestAppContext) {
    in_each_way(cx, |shop, app, by| {
        pick(app, "variable", BASE_URL, by, ("menu-rename", 0));
        app.replace("host");
        app.press("enter");
        assert!(app.says("host"));
        app.click("save");
        assert_eq!(shop.on_disk(&dev())[0].0, "host");
    });
}

#[gpui_kit::test]
fn a_variable_is_turned_off_and_on(cx: &mut TestAppContext) {
    in_each_way(cx, |shop, app, by| {
        pick(app, "variable", LOG, by, ("menu-turn-off", 1));
        assert!(app.says("Off"));
        assert!(app.says("Draft, 1 edit"));
        assert!(enabled_on_disk(shop, "LOG"));
        app.click("save");
        assert!(!enabled_on_disk(shop, "LOG"));
        assert_eq!(shop.on_disk(&dev())[LOG].1, "info");
        pick(app, "variable", LOG, by, ("menu-turn-on", 1));
        app.click("save");
        assert!(enabled_on_disk(shop, "LOG"));
    });
}

#[gpui_kit::test]
fn a_saved_variable_is_labelled_and_the_label_is_removed(cx: &mut TestAppContext) {
    in_each_way(cx, |shop, app, by| {
        pick(app, "variable", LOG, by, ("menu-label", 2));
        assert!(!app.says("info"));
        app.click("save");
        assert_eq!(shop.on_disk(&dev())[LOG].1, "secret");
        let kept = shop.secret_on_disk(&dev(), "LOG");
        assert_eq!(
            kept.map(|kept| kept.expose().to_owned()).as_deref(),
            Some("info")
        );
        pick(app, "variable", LOG, by, ("menu-unlabel", 2));
        assert!(app.says("info"));
        app.click("save");
        assert_eq!(shop.on_disk(&dev())[LOG].1, "info");
        assert_eq!(shop.secret_on_disk(&dev(), "LOG"), None);
    });
}

#[gpui_kit::test]
fn a_real_secret_without_its_label_is_still_guarded(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    shop.put_secret(&dev(), "api_token", "sk_test_abcdefghij0123456789");
    let mut app = shop.open(Menu::Environment, cx);
    assert!(app.says(HIDDEN));
    pick(
        &mut app,
        "variable",
        API_TOKEN,
        By::Mouse,
        ("menu-unlabel", 2),
    );
    app.click("save");
    assert!(app.says("Save a credential in a workspace file?"));
    assert_eq!(shop.on_disk(&dev())[API_TOKEN].1, "secret");
}

#[gpui_kit::test]
fn a_plain_value_under_a_name_that_is_secret_elsewhere_is_asked_about(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    shop.put_secret(&staging(), "LOG", "demo-log-not-real");
    let mut app = shop.open(Menu::Environment, cx);
    app.write_value(LOG, "debug");
    app.click("save");
    assert!(app.says("Save a credential in a workspace file?"));
    assert!(app.says("Secret in staging"), "{:?}", app.texts());
    assert_eq!(shop.on_disk(&dev())[LOG].1, "info");
    app.click("label-and-save");
    assert_eq!(shop.on_disk(&dev())[LOG].1, "secret");
}

#[gpui_kit::test]
fn a_variable_is_deleted_only_by_a_save(cx: &mut TestAppContext) {
    in_each_way(cx, |shop, app, by| {
        pick(app, "variable", LOG, by, ("menu-remove", 3));
        assert!(!app.says("LOG"));
        assert!(!app.has("modal-panel"));
        assert_eq!(shop.on_disk(&dev()).len(), 3);
        app.click("save");
        assert_eq!(
            shop.on_disk(&dev()),
            pairs(&[
                ("base_url", "http://localhost:3000"),
                ("api_token", "secret")
            ])
        );
    });
}

#[gpui_kit::test]
fn a_script_value_can_only_be_forgotten(cx: &mut TestAppContext) {
    in_each_way(cx, |shop, app, by| {
        assert!(app.says("order_id"));
        open_menu(app, "variable", ORDER_ID, by);
        for absent in ["menu-rename", "menu-turn-off", "menu-label", "menu-remove"] {
            assert!(!app.has(absent));
        }
        app.press("escape");
        pick(app, "variable", ORDER_ID, by, ("menu-forget", 0));
        assert!(!app.says("order_id"));
        let loaded = shop.workspace.documents.load(&dev());
        assert!(loaded.expect("the document is there").locals.is_empty());
        assert!(!shop.has_draft("main", &dev()));
    });
}

#[gpui_kit::test]
fn an_environment_is_renamed_in_its_file(cx: &mut TestAppContext) {
    in_each_way(cx, |shop, app, by| {
        let rename = ("menu-rename-environment", 0);
        pick(app, "environment", DEV, by, rename);
        assert!(app.says("Rename dev"));
        assert!(app.says("The file is still dev.yaml"));
        assert!(app.is_focused("environment-name"));
        app.write("staging");
        app.press("enter");
        assert!(app.says("This name is in use"));
        app.replace("Local");
        app.press("enter");
        assert!(!app.has("environment-name"));
        assert_eq!(app.label(("environment", DEV)), "Local");
        assert_eq!(shop.on_disk(&dev()).len(), 3);

        pick(app, "environment", DEV, by, rename);
        app.press("escape");
        assert!(!app.has("environment-name"));
        assert_eq!(app.label(("environment", DEV)), "Local");
    });
}

#[gpui_kit::test]
fn a_copy_of_an_environment_has_its_secrets(cx: &mut TestAppContext) {
    in_each_way(cx, |shop, app, by| {
        pick(app, "environment", DEV, by, ("menu-duplicate", 1));
        assert!(app.says("Duplicate dev"));
        app.press("enter");
        assert_eq!(app.label(("environment", STAGING)), "dev 2");
        let named = app.texts().into_iter().filter(|text| text == "dev 2");
        assert_eq!(named.count(), 2, "the sidebar and the header");
        pick(app, "environment", DEV, by, ("menu-duplicate", 1));
        app.press("enter");
        assert_eq!(app.label(("environment", STAGING + 1)), "dev 3");
        let copy = pirap_ui::dev::states::environment("dev 2");
        assert_eq!(shop.on_disk(&copy), shop.on_disk(&dev()));
        assert_eq!(
            shop.secret_on_disk(&copy, "api_token"),
            shop.secret_on_disk(&dev(), "api_token")
        );
    });
}

#[gpui_kit::test]
fn an_environment_is_deleted_after_the_answer(cx: &mut TestAppContext) {
    in_each_way(cx, |shop, app, by| {
        pick(app, "environment", DEV, by, ("menu-delete", 2));
        assert!(app.says("Delete dev?"));
        for (file, fate) in [
            (
                "dev.yaml",
                "Deleted. If it is committed, git can bring it back.",
            ),
            ("dev.secret", "Deleted too. It can't be brought back."),
            ("dev.local", "Deleted too. It can't be brought back."),
        ] {
            assert!(app.says(file) && app.says(fate));
        }
        assert!(app.is_focused("leave-delete"));
        app.press("enter");
        assert!(!app.has("modal-panel"));
        assert_eq!(shop.on_disk(&dev()).len(), 3);

        pick(app, "environment", DEV, by, ("menu-delete", 2));
        app.click("confirm-delete");
        assert!(!app.has("modal-panel"));
        assert!(app.says("Deleted dev"));
        let loaded = shop.workspace.documents.load(&dev());
        assert!(matches!(loaded, Err(StoreError::NotFound(_))));
        assert_eq!(app.label(("environment", DEV)), "staging");
        assert!(app.says("https://staging.test"));

        assert_eq!(shop.workspace.documents.kept_secrets(&dev()), None);
    });
}

#[gpui_kit::test]
fn secrets_stay_when_another_branch_has_the_environment(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    shop.workspace.git.put_on_another_branch(dev());
    let mut app = shop.open(Menu::Environment, cx);
    app.write_value(BASE_URL, "http://localhost:4000");
    pick(&mut app, "environment", DEV, By::Mouse, ("menu-delete", 2));
    assert!(app.says("Stays, because another branch may use it."));
    assert!(!app.says("dev.local"));
    assert!(app.says("Your 1 edit goes too."));
    app.click("confirm-delete");
    assert!(!shop.has_draft("main", &dev()));
    let kept = shop.workspace.documents.kept_secrets(&dev());
    assert_eq!(kept.map(|secrets| secrets.len()), Some(1));
}

#[gpui_kit::test]
fn a_menu_closes_and_gives_the_focus_back(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    let more = ("environment-menu", DEV);
    app.click(more);
    app.click(more);
    assert!(!app.has("menu"));
    app.click(more);
    app.press("tab");
    assert!(!app.has("menu"));
    assert!(app.is_focused(more));

    app.click(("environment", STAGING));
    app.press("shift-f10");
    assert!(app.has("menu-duplicate"));
    app.press("up");
    app.press("enter");
    assert!(app.says("Delete staging?"));
    app.click("leave-delete");
    assert!(app.is_focused(("environment", STAGING)));
    assert_eq!(shop.on_disk(&staging()).len(), 1);

    app.click(more);
    app.cx.update(|window, cx| {
        let outside = window.find("export").bounds().center();
        window.pointer_down(outside, MouseButton::Left, cx);
        window.pointer_up(outside, MouseButton::Left, cx);
    });
    app.settle();
    assert!(!app.has("menu"));
}

#[gpui_kit::test]
fn a_menu_closes_when_a_modal_opens_over_it(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    for (of, index) in [("variable", BASE_URL), ("environment", DEV)] {
        for by in EACH_WAY {
            open_menu(&mut app, of, index, by);
            let screen = app
                .shell
                .read_with(app.cx, |shell, _| shell.environment.clone());
            let set = |app: &mut Opened<'_>, model| {
                app.cx.update(|window, cx| {
                    screen.update(cx, |screen, cx| screen.set(model, window, cx));
                });
                app.settle();
            };
            let before = screen.read_with(app.cx, |screen, _| screen.model.clone());
            let asking = EnvironmentModel {
                guard: guarded().guard,
                ..before.clone()
            };
            set(&mut app, asking);
            assert!(app.has("modal-panel") && !app.has("menu"), "{of} {by:?}");
            assert!(app.is_focused("label-and-save"), "{of} {by:?}");
            set(&mut app, before);
            assert!(!app.has("modal-panel") && !app.has("menu"), "{of} {by:?}");
        }
    }
}

#[gpui_kit::test]
fn an_environment_that_cannot_be_read_can_only_be_looked_at(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    shop.workspace.documents.fail_next(StoreError::Parse {
        file: "environments/dev.yaml".to_owned(),
        line: Some(4),
    });
    shop.edit_outside(&dev(), dev_document());
    app.click(("environment-menu", DEV));
    assert!(app.says("Pirap can't read this file"));
    let sent = app.sent();
    for item in ["menu-rename-environment", "menu-duplicate", "menu-delete"] {
        app.click(item);
        assert!(app.has("menu"));
    }
    app.press("enter");
    assert!(app.has("menu"));
    assert_eq!(sent.take(), []);
    app.press("escape");
    app.cx
        .update(|window, cx| window.right_click(("environment", DEV), cx));
    app.settle();
    assert!(app.has("menu"));
    app.press("escape");
    assert!(!app.has("menu"));
}

#[gpui_kit::test]
fn a_newer_draft_leaves_only_what_cannot_harm_it(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    app.write_value(BASE_URL, "http://localhost:4000");
    let desk = app.desk.clone();
    desk.update(app.cx, |desk, cx| desk.finish(cx));
    app.close();
    let documents = &shop.workspace.documents;
    documents.refuse_drafts(Some(StoreError::NewerFormat {
        file: format!("drafts/main/{}", dev()),
        needed: FormatVersion::CURRENT,
    }));
    let mut app = shop.open_as_saved(Menu::Environment, cx);
    let sent = app.sent();
    app.click(("variable-menu", LOG));
    assert!(!app.has("menu"));
    app.cx
        .update(|window, cx| window.right_click(("variable-value", LOG), cx));
    app.settle();
    assert!(!app.has("menu"));

    app.click(("environment-menu", DEV));
    assert!(app.says("A newer Pirap keeps a draft of it"));
    app.click("menu-rename-environment");
    app.click("menu-delete");
    assert!(app.has("menu"));
    assert_eq!(sent.take(), []);
    app.press("enter");
    assert!(app.says("Duplicate dev"));
}

#[gpui_kit::test]
fn the_menu_button_of_a_row_stands_beside_its_count(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    for row in [DEV, STAGING] {
        let count = app.find(("environment-count", row)).bounds();
        let more = app.find(("environment-menu", row)).bounds();
        assert!(count.right() <= more.left(), "{count:?} {more:?}");
    }
}

#[gpui_kit::test]
fn the_name_field_says_what_it_names(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    app.click("new-environment");
    assert_eq!(app.label("environment-name"), "Name of the new environment");
    app.press("escape");
    for (item, label) in [
        ("menu-rename-environment", "Rename dev"),
        ("menu-duplicate", "Duplicate dev"),
    ] {
        app.click(("environment-menu", DEV));
        app.click(item);
        assert_eq!(app.label("environment-name"), label);
        app.press("escape");
    }
}

#[gpui_kit::test]
fn a_menu_closes_when_its_environment_is_deleted_elsewhere(cx: &mut TestAppContext) {
    for (of, index) in [("variable", BASE_URL), ("environment", DEV)] {
        for by in EACH_WAY {
            let shop = Shop::usual();
            let mut app = shop.open(Menu::Environment, cx);
            open_menu(&mut app, of, index, by);
            shop.delete_outside(&dev());
            app.wait_until("staging is shown", |app| {
                app.settle();
                app.says("https://staging.test")
            });
            assert!(!app.has("menu"), "{of} {by:?}");
            assert_eq!(shop.on_disk(&staging()).len(), 1, "{of} {by:?}");
            app.close();
        }
    }
}

fn open_menu_of_the_tree(app: &mut Opened<'_>, name: &str, by: By) {
    let row = app.row(name);
    match by {
        By::Mouse => app.click(("row-menu", row)),
        By::RightClick => {
            app.cx
                .update(|window, cx| window.right_click(("request", row), cx));
            app.settle();
        }
        By::Keys => {
            app.click_row(name);
            app.press("shift-f10");
        }
    }
    assert!(app.has("menu"), "{by:?}");
}

#[gpui_kit::test]
fn the_sidebar_stays_while_a_name_is_typed_in_the_tree(cx: &mut TestAppContext) {
    for by in EACH_WAY {
        let shop = requests::shop();
        let mut app = open_requests(&shop, cx);
        open_menu_of_the_tree(&mut app, "Orders", by);
        app.click("tree-rename");
        app.replace("Purchases");
        app.press("cmd-b");
        assert!(app.has("tree-name"), "{by:?}");
        assert!(app.is_focused("tree-name"), "{by:?}");
        app.press("escape");
        assert!(!app.has(("request", 0_usize)), "{by:?}");
        app.press("cmd-b");
        assert!(app.has(("request", 0_usize)), "{by:?}");
        assert!(!app.has("tree-name"), "{by:?}");
        app.close();
    }
}

#[gpui_kit::test]
fn the_menu_of_the_tree_closes_when_a_modal_opens_over_it(cx: &mut TestAppContext) {
    for by in EACH_WAY {
        let shop = requests::shop();
        let mut app = open_requests(&shop, cx);
        open_menu_of_the_tree(&mut app, "Orders", by);
        let screen = app
            .shell
            .read_with(app.cx, |shell, _| shell.request.clone());
        let set = |app: &mut Opened<'_>, model| {
            app.cx.update(|window, cx| {
                screen.update(cx, |screen, cx| screen.set(model, window, cx));
            });
            app.settle();
        };
        let before = screen.read_with(app.cx, |screen, _| screen.model.clone());
        let asking = RequestModel {
            question: Some(Question::Close {
                path: in_orders("list"),
                name: "List".into(),
            }),
            ..before.clone()
        };
        set(&mut app, asking);
        assert!(app.has("modal-panel") && !app.has("menu"), "{by:?}");
        set(&mut app, before);
        assert!(!app.has("modal-panel") && !app.has("menu"), "{by:?}");
        app.close();
    }
}

#[gpui_kit::test]
fn the_menu_of_the_tree_closes_when_the_menu_of_the_app_changes(cx: &mut TestAppContext) {
    for by in EACH_WAY {
        let shop = requests::shop();
        let mut app = open_requests(&shop, cx);
        open_menu_of_the_tree(&mut app, "Orders", by);
        app.press("cmd-6");
        assert_eq!(app.menu(), Menu::Environment, "{by:?}");
        app.press("cmd-1");
        assert_eq!(app.menu(), Menu::Request, "{by:?}");
        assert!(!app.has("menu"), "{by:?}");
        app.close();
    }
}

#[gpui_kit::test]
fn a_variable_just_added_is_whole_in_the_smallest_window(cx: &mut TestAppContext) {
    for count in (4..12_usize).chain([40]) {
        let names: Vec<String> = (0..count).map(|index| format!("name_{index}")).collect();
        let rows: Vec<(&str, &str)> = names.iter().map(|name| (name.as_str(), "1")).collect();
        let shop = Shop::with([(dev(), values(&rows))]);
        let mut app = shop.open(Menu::Environment, cx);
        app.cx.simulate_resize(size(px(900.), px(624.)));
        app.click("add-variable");
        app.write("zone");
        app.press("enter");
        assert!(app.shows_the_whole_variable(count), "{count}");
        app.close();
    }
}

#[gpui_kit::test]
fn a_value_opened_after_a_new_variable_stays_on_the_screen(cx: &mut TestAppContext) {
    let names: Vec<String> = (0..40).map(|index| format!("name_{index}")).collect();
    let rows: Vec<(&str, &str)> = names.iter().map(|name| (name.as_str(), "1")).collect();
    let shop = Shop::with([(dev(), values(&rows))]);
    let mut app = shop.open(Menu::Environment, cx);
    app.cx.simulate_resize(size(px(900.), px(624.)));
    app.click("add-variable");
    app.write("zone");
    app.press("tab");
    app.write("here");
    app.click(("variable-value", 0_usize));

    let shell = app.shell.clone();
    let rows = shell.read_with(app.cx, |shell, cx| {
        shell.environment.read(cx).model.rows.len()
    });
    assert_eq!(rows, 41);
    assert!(app.has("edit-value-0"), "{:?}", app.texts());
    app.replace("typed-after");
    app.press("enter");
    assert!(app.says("typed-after"), "{:?}", app.texts());
    app.close();
}
