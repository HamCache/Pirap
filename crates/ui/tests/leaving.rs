mod common;

use common::shop::{Shop, dev};
use common::{Fakes, Opened, open};
use gpui_kit::TestAppContext;
use pirap_domain::{SecretValue, Settings};
use pirap_ui::dev::states::{self, variable};
use pirap_ui::model::{Command, EnvironmentModel, Menu};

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
