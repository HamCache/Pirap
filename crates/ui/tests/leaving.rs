mod common;

use std::path::PathBuf;

use common::shop::{Shop, dev};
use common::{Fakes, Opened, open, root};
use gpui_kit::TestAppContext;
use pirap_domain::{SecretValue, Settings};
use pirap_ui::dev::states::{self, variable};
use pirap_ui::model::{Chooser, Command, EnvironmentModel, Menu, Shown};

const TOKEN: &str = "demo-token-not-real";
const API_TOKEN: usize = 2;

fn set(app: &mut Opened<'_>, model: EnvironmentModel) {
    let screen = environment(app);
    app.cx.update(|window, cx| {
        screen.update(cx, |screen, cx| screen.set(model, window, cx));
    });
    app.settle();
}

fn environment(app: &mut Opened<'_>) -> gpui_kit::Entity<pirap_ui::screens::EnvironmentScreen> {
    app.shell
        .read_with(app.cx, |shell, _| shell.environment.clone())
}

fn choose_a_folder(app: &mut Opened<'_>, folder: &str) {
    app.press("cmd-o");
    let folder = PathBuf::from(folder);
    app.cx
        .simulate_path_prompt_response(move |_| Some(vec![folder]));
    app.settle();
}

fn look_at_history_and_back(app: &mut Opened<'_>) {
    app.press("cmd-5");
    assert_eq!(app.menu(), Menu::History);
    app.press("cmd-6");
    assert_eq!(app.menu(), Menu::Environment);
}

fn open_a_folder_and_cancel(app: &mut Opened<'_>) {
    choose_a_folder(app, "/work/other");
    assert!(!app.has("rail"));
    app.click("leave-folder");
    assert!(app.has("rail"));
}

const WAYS_OUT: [fn(&mut Opened<'_>); 2] = [look_at_history_and_back, open_a_folder_and_cancel];

#[gpui_kit::test]
fn a_secret_that_was_asked_for_in_an_older_visit_stays_hidden(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    app.click(("reveal", API_TOKEN));
    assert!(app.says(TOKEN));
    app.click(("reveal", API_TOKEN));
    assert!(!app.says(TOKEN));

    let shell = app.shell.clone();
    let outbox = shell.read_with(app.cx, |shell, _| shell.outbox.clone());
    let ask = Command::RevealSecret {
        document: dev(),
        name: variable("api_token"),
    };
    app.cx.update(|_, cx| outbox.send(ask, cx));
    for menu in [Menu::Settings, Menu::Environment] {
        app.cx
            .update(|_, cx| shell.update(cx, |shell, cx| shell.show(menu, cx)));
    }
    app.settle();
    assert_eq!(app.menu(), Menu::Environment);
    assert!(!app.says(TOKEN));
}

#[gpui_kit::test]
fn another_environment_ends_the_visit(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("env-list");
    let screen = environment(&mut app);
    let ask = screen.read_with(app.cx, |screen, _| screen.visit());
    let mut other = states::dev();
    other.shown = Some(states::environment("staging"));
    set(&mut app, other);
    set(&mut app, states::dev());
    let answer = |visit, app: &mut Opened<'_>| {
        let (document, name) = (states::environment("dev"), variable("api_token"));
        app.cx.update(|_, cx| {
            screen.update(cx, |screen, cx| {
                screen.reveal(&document, &name, SecretValue::new(TOKEN), visit, cx);
            });
        });
        app.settle();
        app.says(TOKEN)
    };
    assert!(!answer(ask, &mut app));
    let now = screen.read_with(app.cx, |screen, _| screen.visit());
    assert!(answer(now, &mut app));
}

#[gpui_kit::test]
fn a_shown_secret_is_hidden_on_every_way_out(cx: &mut TestAppContext) {
    for leave in WAYS_OUT {
        let shop = Shop::usual();
        shop.fakes.add_workspace("/work/other");
        let mut app = shop.open(Menu::Environment, cx);
        app.click(("reveal", API_TOKEN));
        assert!(app.says(TOKEN));
        leave(&mut app);
        assert!(!app.says(TOKEN));
        app.close();
    }
}

#[gpui_kit::test]
fn the_chooser_and_another_workspace_hide_a_shown_text(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    let to_the_chooser: fn(&mut Opened<'_>) = |app| {
        let shell = app.shell.clone();
        app.cx.update(|_, cx| {
            shell.update(cx, |shell, cx| {
                shell.choose(Chooser::default(), cx);
                shell.leave_choosing(Chooser::default(), cx);
            });
        });
        app.settle();
    };
    let to_a_workspace: fn(&mut Opened<'_>) = |app| {
        let shell = app.shell.clone();
        app.cx
            .update(|_, cx| shell.update(cx, |shell, cx| shell.enter(root("/work/other"), cx)));
        app.settle();
    };
    for go in [to_the_chooser, to_a_workspace] {
        app.show("env-stray");
        let stray = SecretValue::new("demo-stray-not-real");
        let mut model = states::dev();
        model.strays = vec![stray];
        model.rows[3].value = Shown::Revealed(SecretValue::new(TOKEN));
        set(&mut app, model);
        app.click(("reveal-stray", 0_usize));
        assert!(app.says("demo-stray-not-real"));
        assert!(app.says(TOKEN));
        go(&mut app);
        assert!(app.has("strays"));
        assert!(!app.says("demo-stray-not-real"));
        assert!(!app.says(TOKEN));
    }
}
