mod common;

use common::shop::{SHOP, Shop, dev, head, staging, values};
use common::{Opened, root};
use gpui_kit::TestAppContext;
use pirap_application::ports::{DocumentStore as _, StoreError};
use pirap_domain::{BranchKey, DocPath, Document, VariableValue};
use pirap_ui::shared::variables::EditsVariables as _;
use pirap_ui::shared::{Command, Menu};

const TYPED: &str = "typed-by-user";
const BASE_URL: usize = 0;
const LOG: usize = 1;

fn in_draft_of(shop: &Shop, branch: &str, document: &DocPath, name: &str) -> Option<String> {
    let documents = &shop.workspace.documents;
    let loaded = documents
        .load_draft(&head(branch).branch, document)
        .expect("the drafts can be read")?;
    let Document::Environment(environment) = loaded.draft.document else {
        unreachable!("only environments are in this workspace");
    };
    let mut rows = environment.variables.into_iter();
    let row = rows.find(|row| row.name.as_str() == name)?;
    match row.value {
        VariableValue::Plain(text) => Some(text),
        VariableValue::Secret => {
            let slot = pirap_domain::SecretSlot::variable(&row.name);
            let secret = loaded.secrets.get(&slot)?;
            Some(secret.expose().to_owned())
        }
    }
}

fn in_draft(shop: &Shop, name: &str) -> Option<String> {
    in_draft_of(shop, "main", &dev(), name)
}

fn type_a_value(app: &mut Opened<'_>, row: usize) {
    app.click(("variable-value", row));
    app.replace(TYPED);
}

fn start_a_row_without_a_name(app: &mut Opened<'_>) {
    app.click("add-variable");
    app.press("tab");
    app.write(TYPED);
}

fn finish_the_row(app: &mut Opened<'_>, name: &str) {
    app.click("new-variable-name");
    app.write(name);
    app.press("enter");
    assert!(!app.has("new-variable-name"));
}

#[gpui_kit::test]
fn a_value_is_kept_when_another_cell_is_opened(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    type_a_value(&mut app, BASE_URL);
    app.click(("variable-value", LOG));
    assert!(app.has(format!("edit-value-{LOG}")));
    assert_eq!(in_draft(&shop, "base_url").as_deref(), Some(TYPED));
}

#[gpui_kit::test]
fn a_new_row_without_a_name_stays_open(cx: &mut TestAppContext) {
    type Click = fn(&mut Opened<'_>);
    let elsewhere: [Click; 5] = [
        |app| app.click(("variable-value", LOG)),
        |app| app.click(("variable-name", LOG)),
        |app| app.click(("environment", 1_usize)),
        |app| app.click("add-variable"),
        |app| app.click("save"),
    ];
    for (index, click) in elsewhere.into_iter().enumerate() {
        let shop = Shop::usual();
        let mut app = shop.open(Menu::Environment, cx);
        start_a_row_without_a_name(&mut app);
        click(&mut app);
        assert!(app.has("new-variable-name"), "click {index}");
        assert!(app.is_focused("new-variable-name"), "click {index}");
        assert!(!app.has(format!("edit-value-{LOG}")), "click {index}");
        assert!(!app.has(format!("edit-name-{LOG}")), "click {index}");
        finish_the_row(&mut app, "stripe");
        assert_eq!(in_draft(&shop, "stripe").as_deref(), Some(TYPED));
        app.close();
    }
}

#[gpui_kit::test]
fn a_row_that_waits_for_a_name_is_seen_only_where_it_was_typed(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    start_a_row_without_a_name(&mut app);
    app.send(Command::ShowEnvironment(staging()));
    assert!(app.says("https://staging.test"));
    assert!(!app.has("new-variable-name"));
    app.click(("environment", 0_usize));
    assert!(app.has("new-variable-name"));
    finish_the_row(&mut app, "stripe");
    assert_eq!(in_draft(&shop, "stripe").as_deref(), Some(TYPED));
    assert!(!shop.has_draft("main", &staging()));
}

#[gpui_kit::test]
fn a_value_is_kept_when_its_row_is_removed_outside(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    type_a_value(&mut app, LOG);
    shop.edit_outside(&dev(), values(&[("base_url", "http://localhost:3000")]));
    app.settle();
    assert_eq!(in_draft(&shop, "LOG").as_deref(), Some(TYPED));
    assert!(app.says(TYPED));
    let told = "LOG was removed outside Pirap. The value you typed is in your draft.";
    assert_eq!(app.label("toast"), told);
}

#[gpui_kit::test]
fn a_secret_whose_row_is_removed_outside_stays_a_secret(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    type_a_value(&mut app, 2);
    shop.edit_outside(&dev(), values(&[("base_url", "http://localhost:3000")]));
    app.settle();
    assert_eq!(in_draft(&shop, "api_token").as_deref(), Some(TYPED));
    assert!(!app.says(TYPED));
    app.click("save");
    let saved = shop.secret_on_disk(&dev(), "api_token");
    assert_eq!(saved.expect("it was saved").expose(), TYPED);
}

#[gpui_kit::test]
fn an_untouched_cell_closes_when_its_row_is_removed_outside(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    app.click(("variable-value", LOG));
    shop.edit_outside(&dev(), values(&[("base_url", "http://localhost:3000")]));
    app.settle();
    assert!(!shop.has_draft("main", &dev()));
    assert!(!app.has("toast"));
}

#[gpui_kit::test]
fn save_takes_the_text_that_is_still_being_typed(cx: &mut TestAppContext) {
    for has_draft in [false, true] {
        let shop = Shop::usual();
        let mut app = shop.open(Menu::Environment, cx);
        if has_draft {
            app.write_value(LOG, "debug");
        }
        app.click(("variable-value", BASE_URL));
        let can_save = |app: &mut Opened<'_>| app.find("save").disabled() != Some(true);
        assert_eq!(can_save(&mut app), has_draft);
        app.replace(TYPED);
        assert!(can_save(&mut app));
        app.click("save");
        assert_eq!(shop.on_disk(&dev())[0].1, TYPED);
        assert!(!app.has(format!("edit-value-{BASE_URL}")));
        assert!(!app.says("Draft, 1 edit"));
        app.close();
    }
}

#[gpui_kit::test]
fn a_value_belongs_to_the_branch_it_was_typed_on(cx: &mut TestAppContext) {
    for row in [BASE_URL, LOG] {
        let shop = Shop::usual();
        let mut app = shop.open(Menu::Environment, cx);
        type_a_value(&mut app, row);
        let documents = &shop.workspace.documents;
        documents.edit_outside(dev(), values(&[("base_url", "https://feature.test")]));
        shop.switch_git_to("feature");
        app.settle();
        let name = ["base_url", "LOG"][row];
        assert_eq!(in_draft(&shop, name).as_deref(), Some(TYPED));
        let feature = BranchKey::Named(pirap_ui::dev::states::branch_name("feature"));
        let there = documents.load_draft(&feature, &dev());
        assert!(there.expect("the drafts can be read").is_none());
        assert!(app.says("https://feature.test"));
        assert!(!app.says(TYPED));
        let told = "The branch changed while you were typing. Your text is in the draft of dev on \
                    main.";
        assert_eq!(app.label("toast"), told);
        app.close();
    }
}

#[gpui_kit::test]
fn a_row_that_waits_for_a_name_comes_back_with_its_branch(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    start_a_row_without_a_name(&mut app);
    shop.switch_git_to("feature");
    app.settle();
    assert!(!app.has("new-variable-name"));
    shop.switch_git_to("main");
    app.settle();
    finish_the_row(&mut app, "stripe");
    assert_eq!(in_draft(&shop, "stripe").as_deref(), Some(TYPED));
}

#[gpui_kit::test]
fn a_row_that_waits_for_a_name_comes_back_with_its_workspace(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let other = Shop::usual();
    let there = root("/work/other");
    shop.fakes
        .workspaces
        .add(there.clone(), other.workspace.clone());
    let mut app = shop.open(Menu::Environment, cx);
    start_a_row_without_a_name(&mut app);
    app.click(("environment-menu", 0_usize));
    app.click("menu-rename-environment");
    app.replace("Shop local");
    app.send(Command::OpenWorkspace(there));
    assert_eq!(app.label("workspace"), "Workspace: other");
    assert!(!app.has("new-variable-name"));
    assert!(!app.has("environment-name"));
    app.send(Command::OpenWorkspace(root(SHOP)));
    app.click("environment-name");
    app.press("enter");
    assert_eq!(app.label(("environment", 0_usize)), "Shop local");
    finish_the_row(&mut app, "stripe");
    assert_eq!(in_draft(&shop, "stripe").as_deref(), Some(TYPED));
    assert!(!other.has_draft("main", &dev()));
}

#[gpui_kit::test]
fn a_value_is_kept_when_the_app_quits(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    type_a_value(&mut app, BASE_URL);
    let desk = app.desk.clone();
    app.cx
        .update(|_, cx| desk.update(cx, |desk, cx| desk.finish(cx)));
    assert_eq!(in_draft(&shop, "base_url").as_deref(), Some(TYPED));
}

#[gpui_kit::test]
fn a_row_that_is_refused_opens_again(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    app.click("add-variable");
    app.write("stripe");
    app.press("tab");
    app.write(TYPED);
    let with_the_name = [("base_url", "http://localhost:3000"), ("stripe", "theirs")];
    shop.edit_outside(&dev(), values(&with_the_name));
    app.settle();
    app.press("enter");
    assert_eq!(app.label("toast"), "This name is in use");
    assert!(app.is_focused("new-variable-name"));
    app.replace("region");
    app.press("enter");
    assert!(!app.has("new-variable-name"));
    assert_eq!(in_draft(&shop, "region").as_deref(), Some(TYPED));
}

#[gpui_kit::test]
fn a_name_that_could_not_be_used_comes_back(cx: &mut TestAppContext) {
    for from_menu in [
        None,
        Some("menu-rename-environment"),
        Some("menu-duplicate"),
    ] {
        let shop = Shop::usual();
        let mut app = shop.open(Menu::Environment, cx);
        match from_menu {
            Some(item) => {
                app.click(("environment-menu", 0_usize));
                app.click(item);
            }
            None => app.click("new-environment"),
        }
        app.replace("local");
        shop.workspace.documents.fail_next(StoreError::DiskFull);
        app.press("enter");
        assert_eq!(
            app.label("toast"),
            "The disk is full. Nothing was saved.",
            "{from_menu:?}"
        );
        assert!(app.is_focused("environment-name"), "{from_menu:?}");
        assert_eq!(app.find("environment-name").value(), Some("local"));
        app.press("enter");
        assert!(!app.has("environment-name"));
        assert!(app.says("local"), "{from_menu:?}");
        app.close();
    }
}

#[gpui_kit::test]
fn an_edit_that_was_kept_is_forgotten_by_the_page(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    app.write_value(BASE_URL, TYPED);
    let shell = app.shell.clone();
    let screen = shell.read_with(app.cx, |shell, _| shell.environment.clone());
    app.cx.update(|window, cx| {
        screen.update(cx, |screen, cx| screen.edit_is_refused(window, cx));
    });
    app.settle();
    assert!(!app.has(format!("edit-value-{BASE_URL}")));
}

#[gpui_kit::test]
fn typing_draws_the_page_so_that_save_can_be_pressed(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    app.click(("variable-value", BASE_URL));
    let shell = app.shell.clone();
    let screen = shell.read_with(app.cx, |shell, _| shell.environment.clone());
    let drawn = std::rc::Rc::new(std::cell::Cell::new(0));
    let count = drawn.clone();
    app.cx.update(|_, cx| {
        cx.observe(&screen, move |_, _| count.set(count.get() + 1))
            .detach();
    });
    app.write("x");
    assert!(drawn.get() > 0);
}

#[gpui_kit::test]
fn tab_reaches_the_value_of_the_row_that_came_back(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    start_a_row_without_a_name(&mut app);
    app.send(Command::ShowEnvironment(staging()));
    start_a_row_without_a_name(&mut app);
    app.send(Command::ShowEnvironment(dev()));
    app.click("new-variable-name");
    app.write("stripe");
    app.press("tab");
    app.press("cmd-down");
    app.write("-more");
    app.press("enter");
    let value = in_draft(&shop, "stripe");
    assert_eq!(value.as_deref(), Some("typed-by-user-more"));
}

fn type_a_name(app: &mut Opened<'_>, row: usize, name: &str) {
    app.click(("variable-name", row));
    app.replace(name);
}

fn remove_all_but_the_first(shop: &Shop, app: &mut Opened<'_>) {
    shop.edit_outside(&dev(), values(&[("base_url", "http://localhost:3000")]));
    app.settle();
}

#[gpui_kit::test]
fn a_new_name_is_kept_when_its_row_is_removed_outside(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    type_a_name(&mut app, LOG, "LEVEL");
    remove_all_but_the_first(&shop, &mut app);
    assert_eq!(in_draft(&shop, "LEVEL").as_deref(), Some("info"));
    let told = "LOG was removed outside Pirap. It is back in your draft as LEVEL.";
    assert_eq!(app.label("toast"), told);
}

#[gpui_kit::test]
fn a_new_name_of_a_removed_secret_comes_back_without_the_value(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    type_a_name(&mut app, 2, "shop_token");
    remove_all_but_the_first(&shop, &mut app);
    assert!(app.says("shop_token"));
    assert!(app.says("Secret"));
    let told = "api_token was removed outside Pirap. shop_token is in your draft, but its secret value is not.";
    assert_eq!(app.label("toast"), told);
}

#[gpui_kit::test]
fn a_wrong_name_of_a_removed_row_stays_open(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    type_a_name(&mut app, LOG, "base_url");
    remove_all_but_the_first(&shop, &mut app);
    let name = app.find("new-variable-name");
    assert_eq!(name.value(), Some("base_url"));
    assert!(app.is_focused("new-variable-name"));
    app.write("_2");
    app.press("enter");
    assert_eq!(in_draft(&shop, "base_url_2").as_deref(), Some("info"));
}
