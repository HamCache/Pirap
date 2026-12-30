mod common;

use std::collections::BTreeSet;

use common::states::{STATES, git, is_chooser, thai};
use common::{Fakes, open};
use pirap_application::ports::AppStore as _;
use pirap_domain::{LanguageCode, Settings};
use pirap_ui::model::GitView;
use pirap_ui::text::{LANGUAGES, Language};

const OWN_NAMES: [&str; 1] = ["ไทย"];

const SAME_IN_BOTH: [&str; 21] = [
    "Branch",
    "Cargo",
    "English",
    "Environment",
    "Export",
    "Export dev",
    "Export staging",
    "Flows",
    "History",
    "Import",
    "Licence",
    "Load test",
    "MB",
    "MCP",
    "MCP: Claude Code",
    "NFTs",
    "Request",
    "Workspace",
    "git",
    "git switch main",
    "script",
];

fn is_data(text: &str) -> bool {
    let looks_like_a_value = text
        .chars()
        .any(|letter| letter.is_ascii_digit() || "/_.-=•*⌘".contains(letter));
    let is_a_name = ["dev", "main", "production", "sandbox", "staging", "PORT"].contains(&text);
    let is_a_commit = match git().view {
        GitView::Ready { commits, .. } => commits.iter().any(|commit| commit.summary == text),
        GitView::Loading | GitView::NoRepository | GitView::Unreadable(_) => false,
    };
    looks_like_a_value || is_a_name || is_a_commit
}

fn speaking(code: &str) -> Settings {
    Settings {
        language: LanguageCode::parse(code).expect("the code is valid"),
        ..Settings::default()
    }
}

fn everything(app: &mut common::Opened<'_>) -> BTreeSet<String> {
    app.texts()
        .into_iter()
        .chain(app.labels())
        .chain(app.placeholders())
        .collect()
}

fn menu_bar(app: &mut common::Opened<'_>) -> Vec<String> {
    app.cx.update(|_, cx| {
        cx.get_menus()
            .unwrap_or_default()
            .iter()
            .flat_map(|menu| {
                let items = menu.items.iter().filter_map(|item| match item {
                    gpui_kit::OwnedMenuItem::Action { name, .. } => Some(name.to_string()),
                    _ => None,
                });
                [menu.name.to_string()].into_iter().chain(items)
            })
            .collect()
    })
}

#[gpui_kit::test]
fn a_first_start_is_english_and_a_choice_is_kept(cx: &mut gpui_kit::TestAppContext) {
    let fakes = Fakes::default();
    let first = fakes
        .app
        .load_settings()
        .expect("the memory store always loads");
    let mut app = open(&fakes, first, cx);
    assert!(app.says("Choose folder"));
    assert_eq!(app.label("language"), "Language: EN");
    app.pick("language", 1);
    assert!(app.says("เลือกโฟลเดอร์"));
    assert!(!app.says("Choose folder"));
    app.close();

    let kept = fakes
        .app
        .load_settings()
        .expect("the memory store always loads");
    assert_eq!(kept.language.as_str(), "th");
    let mut again = open(&fakes, kept, cx);
    assert!(again.says("เลือกโฟลเดอร์"));
    assert_eq!(again.label("language"), "ภาษา: TH");
}

#[gpui_kit::test]
fn switching_changes_every_text_of_every_screen_at_once(cx: &mut gpui_kit::TestAppContext) {
    for state in STATES {
        let mut app = open(&Fakes::default(), speaking("en"), cx);
        app.show(state);
        let english = everything(&mut app);
        let english_bar = menu_bar(&mut app);
        let leaked: Vec<_> = english
            .iter()
            .filter(|text| thai(text) && !OWN_NAMES.contains(&text.as_str()))
            .collect();
        assert!(leaked.is_empty(), "{state} in English shows {leaked:?}");

        app.cx.update(|_, cx| {
            let thai = Language::of(&LanguageCode::parse("th").expect("the code is valid"));
            pirap_ui::text::speak(thai, cx);
        });
        app.settle();
        let switched = everything(&mut app);
        let untranslated: Vec<_> = english
            .intersection(&switched)
            .filter(|text| !is_data(text) && !SAME_IN_BOTH.contains(&text.as_str()))
            .collect();
        assert!(untranslated.is_empty(), "{state}: {untranslated:?}");
        assert!(!english_bar.is_empty());
        app.close();

        let mut fresh = open(&Fakes::default(), speaking("th"), cx);
        fresh.show(state);
        assert_eq!(switched, everything(&mut fresh), "{state}");
        assert!(switched.iter().any(|text| thai(text)), "{state}");
        if is_chooser(state) {
            if *state != "ws-first" {
                assert!(
                    switched.iter().any(|text| text.contains("axum-shop")) || *state == "ws-error"
                );
            }
        } else {
            assert!(switched.contains("axum-shop"), "{state}");
            assert!(
                switched.contains("feat/checkout") || *state == "branch-none",
                "{state}"
            );
        }
        fresh.close();
    }
}

#[gpui_kit::test]
fn the_menu_bar_follows_the_language(cx: &mut gpui_kit::TestAppContext) {
    let mut app = open(&Fakes::default(), speaking("en"), cx);
    let english = menu_bar(&mut app);
    for item in ["About Pirap", "Settings…", "Quit Pirap", "Paste", "Undo"] {
        assert!(english.contains(&item.to_owned()), "{english:?}");
    }
    app.pick("language", 1);
    let switched = menu_bar(&mut app);
    assert_eq!(switched.len(), english.len());
    assert!(!switched.contains(&"Paste".to_owned()));
    assert!(switched.contains(&"วาง".to_owned()), "{switched:?}");
}

#[gpui_kit::test]
fn an_unknown_language_falls_back_to_english(cx: &mut gpui_kit::TestAppContext) {
    let mut app = open(&Fakes::default(), speaking("fr"), cx);
    assert!(app.says("Choose folder"));
}

#[test]
fn every_language_introduces_itself() {
    let codes: Vec<_> = LANGUAGES.iter().map(|language| language.code).collect();
    assert_eq!(codes, ["en", "th"]);
    for language in &LANGUAGES {
        assert!(!language.name.is_empty() && !language.short.is_empty());
        assert_eq!(Language::of(&language.to_code()), language);
    }
}
