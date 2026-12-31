mod common;

use std::time::Duration;

use common::shop::Shop;
use common::{Fakes, Opened, open};
use gpui_kit::TestAppContext;
use pirap_application::ports::StoreError;
use pirap_domain::Settings;
use pirap_ui::model::Menu;
use pirap_ui::parts::Toast;
use pirap_ui::text::Msg;

const FULL: &str = "The disk is full. Nothing was saved.";
const TAKEN: Msg = Msg::ToastNameTaken;
const DRAFT: &str = "drafts/main/environments/dev.yaml";

fn tell(app: &mut Opened<'_>, toast: Toast) {
    let shell = app.shell.clone();
    let toasts = shell.read_with(app.cx, |shell, _| shell.toasts.clone());
    app.cx
        .update(|_, cx| toasts.update(cx, |toasts, cx| toasts.show(toast, cx)));
    app.settle();
}

fn full() -> Toast {
    Toast::Problem(Msg::ToastDiskFull)
}

fn moved_to(branch: &str) -> Toast {
    Toast::Done(Msg::ToastBranchSwitched {
        branch: branch.into(),
    })
}

fn wait(app: &mut Opened<'_>, seconds: u64) {
    app.cx
        .executor()
        .advance_clock(Duration::from_secs(seconds));
    app.settle();
}

fn told(app: &mut Opened<'_>) -> Option<String> {
    app.has("toast").then(|| app.label("toast"))
}

fn text(message: &Msg, app: &mut Opened<'_>) -> Option<String> {
    Some(app.cx.update(|_, cx| message.text(cx).to_string()))
}

#[gpui_kit::test]
fn a_failure_is_not_hidden_by_what_comes_next(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    tell(&mut app, moved_to("one"));
    tell(&mut app, full());
    assert_eq!(told(&mut app).as_deref(), Some(FULL));
    tell(&mut app, moved_to("two"));
    tell(&mut app, moved_to("three"));
    tell(&mut app, Toast::Problem(TAKEN));
    tell(&mut app, Toast::Problem(TAKEN));
    tell(&mut app, full());
    assert_eq!(told(&mut app).as_deref(), Some(FULL));

    wait(&mut app, 4);
    assert_eq!(told(&mut app).as_deref(), Some(FULL));
    wait(&mut app, 2);
    let taken = text(&TAKEN, &mut app);
    assert_eq!(told(&mut app), taken);
    wait(&mut app, 60);
    assert_eq!(told(&mut app), taken);
    app.click("dismiss-toast");
    assert_eq!(told(&mut app), None);
}

#[gpui_kit::test]
fn a_message_that_is_no_longer_true_is_not_told_later(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    tell(&mut app, full());
    tell(&mut app, Toast::Problem(TAKEN));
    let shell = app.shell.clone();
    let toasts = shell.read_with(app.cx, |shell, _| shell.toasts.clone());
    app.cx.update(|_, cx| {
        toasts.update(cx, |toasts, cx| {
            toasts.withdraw(|message| *message == TAKEN, cx);
        });
    });
    app.settle();
    assert_eq!(told(&mut app).as_deref(), Some(FULL));
    app.click("dismiss-toast");
    assert_eq!(told(&mut app), None);
}

#[gpui_kit::test]
fn a_success_follows_a_failure_that_was_seen(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    let two = moved_to("two");
    let said = text(two.message(), &mut app);
    tell(&mut app, full());
    tell(&mut app, moved_to("one"));
    tell(&mut app, two.clone());
    app.click("dismiss-toast");
    assert_eq!(told(&mut app), said);
    wait(&mut app, 6);
    assert_eq!(told(&mut app), None);

    tell(&mut app, full());
    wait(&mut app, 60);
    assert_eq!(told(&mut app).as_deref(), Some(FULL));
    tell(&mut app, two);
    assert_eq!(told(&mut app), said);
}

#[gpui_kit::test]
fn a_draft_that_cannot_be_read_is_named(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    app.write_value(0, "http://localhost:4000");
    app.close();
    let broken = StoreError::Parse {
        file: DRAFT.into(),
        line: Some(3),
    };
    let documents = &shop.workspace.documents;
    documents.refuse_drafts(Some(broken));
    let mut app = shop.open_as_saved(Menu::Environment, cx);
    let said = told(&mut app).expect("the draft is told of");
    assert!(said.contains("pirap/drafts/main/environments/dev.yaml"));
    assert!(said.contains("The file is kept"));

    shop.switch_git_to("feature");
    app.settle();
    let still = told(&mut app).expect("the failure is still there");
    assert!(still.contains(DRAFT), "{still}");
}
