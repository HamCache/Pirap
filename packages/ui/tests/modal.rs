mod common;

use common::{Fakes, Opened, open};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{MouseButton, point, px};
use pirap_domain::Settings;
use pirap_ui::dev::states::{STATES, environment};
use pirap_ui::screens::environment::model::Kept;
use pirap_ui::shared::{Command, Menu};

const MODALS: [(&str, &str); 18] = [
    ("env-leak", "label-and-save"),
    ("env-export-secret", "choose-destination"),
    ("env-export-all", "leave-export"),
    ("env-delete", "leave-delete"),
    ("set-confirm", "leave-question"),
    ("env-unwritten", "stay-here"),
    ("branch", "search-branches"),
    ("cookie-list", "cookie-add"),
    ("cookie-add", "cookie-name-field"),
    ("req-save-to", "request-name"),
    ("req-guard", "move-and-save"),
    ("req-newhost", "refuse-host"),
    ("req-vault", "refuse-vault"),
    ("req-package", "refuse-packages"),
    ("req-vizhost", "refuse-page-host"),
    ("req-set-name", "header-set-name"),
    ("req-set-delete", "keep-header-set"),
    ("hist-whole", "history-whole-close"),
];

const QUESTIONS: [(&str, &[&str]); 5] = [
    (
        "req-newhost",
        &[
            "Send api_token to collect.example.net?",
            "Environment dev",
            "https://collect.example.net:443",
        ],
    ),
    (
        "req-newhost-many",
        &[
            "Environment dev",
            "Auth of Collection Orders",
            "files/june/report.pdf",
        ],
    ),
    (
        "req-newhost-script",
        &[
            "Let the script of orders send private values to xn--bcher-kva.test?",
            "https://xn--bcher-kva.test:443 (bücher.test)",
            "can send the secrets, cookies and answers it read",
        ],
    ),
    (
        "req-newhost-cookies",
        &[
            "Send the saved cookies to shop.example.com?",
            "https://shop.example.com:443",
            "certificate not checked",
            "through http://xn--bcher-kva.example:3128 (bücher.example)",
        ],
    ),
    (
        "req-newhost-file",
        &[
            "Send latest.pdf to collect.example.net?",
            "leads to /Users/ann/Documents/invoice.pdf",
        ],
    ),
];

fn is_open(app: &mut Opened<'_>) -> bool {
    app.has("modal-panel") && app.shell.read_with(app.cx, |shell, cx| shell.has_modal(cx))
}

fn press_at(app: &mut Opened<'_>, x: f32, y: f32) {
    app.cx
        .simulate_click(point(px(x), px(y)), gpui_kit::Modifiers::default());
    app.settle();
}

#[gpui_kit::test]
fn the_question_before_a_send_says_what_is_carried_and_where(cx: &mut gpui_kit::TestAppContext) {
    for (state, texts) in QUESTIONS {
        let mut app = open(&Fakes::default(), Settings::default(), cx);
        app.show(state);
        for text in texts {
            assert!(app.says(text), "{state}: {text}");
        }
    }
}

#[gpui_kit::test]
fn the_table_has_every_modal_of_the_app(cx: &mut gpui_kit::TestAppContext) {
    let mut seen = std::collections::BTreeSet::new();
    for state in STATES {
        let mut app = open(&Fakes::default(), Settings::default(), cx);
        app.show(state);
        if app.has("modal-panel") {
            assert!(is_open(&mut app), "{state} does not block the app");
            let mut rows = MODALS.iter();
            let row = rows.find(|(_, safe)| app.has(*safe) && app.is_focused(*safe));
            seen.insert(row.unwrap_or_else(|| panic!("{state} is not in the table")));
        }
        app.close();
    }
    assert_eq!(seen.len(), MODALS.len());
}

#[gpui_kit::test]
fn nothing_outside_a_modal_can_be_reached(cx: &mut gpui_kit::TestAppContext) {
    for (state, safe) in MODALS {
        let mut app = open(&Fakes::default(), Settings::default(), cx);
        app.show(state);
        let menu = app.menu();
        let before = app.texts();
        let sent = app.sent();
        let targets = [
            ("rail", 42., 80.),
            ("rail settings", 42., 735.),
            ("workspace", 150., 26.),
            ("branch", 60., 785.),
            ("github", 140., 785.),
            ("version", 1250., 785.),
            ("language", 1180., 26.),
            ("theme", 1248., 26.),
            ("sidebar", 200., 200.),
            ("sidebar handle", 322., 500.),
            ("backdrop", 1200., 740.),
        ];
        let panel = app.find("modal-panel").bounds();
        let outside = targets
            .into_iter()
            .filter(|(_, x, y)| !panel.contains(&point(px(*x), px(*y))));
        for (name, x, y) in outside {
            press_at(&mut app, x, y);
            assert!(is_open(&mut app), "{state}: {name} closed the modal");
            assert_eq!(app.menu(), menu, "{state}: {name}");
            assert_eq!(app.texts(), before, "{state}: {name}");
            assert!(app.is_focused(safe), "{state}: {name} took the focus");
        }
        for key in [
            "escape", "cmd-1", "cmd-5", "cmd-8", "cmd-,", "cmd-o", "down",
        ] {
            app.press(key);
            assert!(is_open(&mut app), "{state}: {key} closed the modal");
            assert_eq!(app.menu(), menu, "{state}: {key}");
            assert_eq!(app.texts(), before, "{state}: {key}");
        }
        assert!(!app.cx.did_prompt_for_paths(), "{state}");
        assert_eq!(sent.take(), [], "{state}");
        app.close();
    }
}

#[gpui_kit::test]
fn focus_starts_on_the_safe_button_and_stays_inside(cx: &mut gpui_kit::TestAppContext) {
    for (state, safe) in MODALS {
        let mut app = open(&Fakes::default(), Settings::default(), cx);
        app.show(state);
        assert!(app.is_focused(safe), "{state}");
        for key in ["tab", "shift-tab"] {
            let mut came_back = 0;
            for _ in 0..48 {
                app.press(key);
                let is_inside = app.cx.update(|window, _| {
                    let panel = window.find("modal-panel").bounds();
                    let focused: Vec<_> = gpui_kit::test::TestQueryExt::elements(window)
                        .into_iter()
                        .filter(|element| element.focused() == Some(true))
                        .collect();
                    !focused.is_empty()
                        && focused
                            .iter()
                            .all(|element| panel.contains(&element.bounds().center()))
                });
                assert!(is_inside, "{state}: {key} left the modal");
                came_back += usize::from(app.is_focused(safe));
            }
            assert!(came_back >= 2, "{state}: {key} does not go round");
        }
        app.close();
    }
}

#[gpui_kit::test]
fn a_button_closes_the_modal_and_focus_goes_back(cx: &mut gpui_kit::TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("env-edit");
    app.click("save");
    assert!(app.is_focused("save"));
    let screen = app
        .shell
        .read_with(app.cx, |shell, _| shell.environment.clone());
    let set = |model, app: &mut Opened<'_>| {
        app.cx.update(|window, cx| {
            screen.update(cx, |screen, cx| screen.set(model, window, cx));
        });
        app.settle();
    };
    set(pirap_ui::screens::environment::states::guarded(), &mut app);
    assert!(is_open(&mut app));
    assert!(!app.is_focused("save"));
    let sent = app.sent();
    app.click("leave-guard");
    assert_eq!(sent.take(), [Command::LeaveGuard]);
    let mut without = pirap_ui::screens::environment::states::guarded();
    without.guard = None;
    set(without, &mut app);
    assert!(!is_open(&mut app));
    assert!(app.is_focused("save"));
    app.press("cmd-1");
    assert_eq!(app.menu(), Menu::Request);
}

#[gpui_kit::test]
fn a_settings_question_closes_from_its_own_button(cx: &mut gpui_kit::TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("set-history");
    app.click("clear-history");
    assert!(is_open(&mut app));
    app.press("enter");
    assert!(!is_open(&mut app));
    assert!(app.is_focused("clear-history"));
}

#[gpui_kit::test]
fn enter_on_a_warning_takes_the_safe_way(cx: &mut gpui_kit::TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("env-leak");
    let sent = app.sent();
    app.press("enter");
    assert_eq!(
        sent.take(),
        [Command::AnswerGuard {
            document: environment("dev"),
            kept: Kept::Decided {
                not_secret: Vec::new()
            },
        }]
    );
}

#[gpui_kit::test]
fn escape_still_closes_menus_and_cards(cx: &mut gpui_kit::TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("env-list");
    for dropdown in ["language", "workspace", "environment"] {
        app.click(dropdown);
        assert!(app.has("choices"));
        app.press("escape");
        assert!(!app.has("choices"), "{dropdown}");
        assert!(app.is_focused(dropdown), "{dropdown}");
        for key in ["tab", "shift-tab"] {
            app.press("enter");
            assert!(app.has("choices"));
            app.press(key);
            assert!(!app.has("choices"), "{dropdown}");
            assert!(app.is_focused(dropdown), "{dropdown}");
        }
        app.click(dropdown);
        press_at(&mut app, 900., 700.);
        assert!(!app.has("choices"), "{dropdown}");
    }
}

#[gpui_kit::test]
fn a_press_that_starts_outside_and_ends_inside_changes_nothing(cx: &mut gpui_kit::TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("env-leak");
    let sent = app.sent();
    app.cx.update(|window, cx| {
        use gpui_kit::test::TestEventExt as _;
        let target = window.find("save-as-it-is").bounds().center();
        window.pointer_down(point(px(1200.), px(780.)), MouseButton::Left, cx);
        window.pointer_up(target, MouseButton::Left, cx);
    });
    app.settle();
    assert_eq!(sent.take(), []);
    assert!(is_open(&mut app));
}
