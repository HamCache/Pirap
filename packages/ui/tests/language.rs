mod common;

use std::collections::BTreeSet;

use common::{Fakes, open, thai};
use gpui_kit::{IndentAdjustment, LineFragment, font, px};
use pirap_domain::{LanguageCode, Settings};
use pirap_text::{LANGUAGES, Language, Msg};
use pirap_ui::dev::states::{STATES, is_chooser};
use pirap_ui::screens::branches::model::GitView;
use pirap_ui::screens::branches::states::git;

const OWN_NAMES: [&str; 1] = ["ไทย"];

const SAME_IN_BOTH: [&str; 148] = [
    "npm,",
    "jsr,",
    "API Key",
    "AWS Signature",
    "Access Key",
    "Access Token URL",
    "Access Token",
    "Access token",
    "Akamai EdgeGrid",
    "Algorithm",
    "Auth ID",
    "Auth Key",
    "Auth URL",
    "Auth",
    "Authorization Code + PKCE",
    "Authorization",
    "Basic Auth header",
    "Basic Auth",
    "Bearer Token",
    "Before you start",
    "Body",
    "Branch",
    "CPU",
    "Callback URL",
    "Cargo",
    "Changes",
    "Cipher suites",
    "Client Certificates",
    "Client Credentials",
    "Client ID",
    "Client Secret",
    "Client Token",
    "Collection",
    "Collection Orders",
    "Collections",
    "Commit",
    "Console",
    "Consumer Key",
    "Consumer Secret",
    "Cookies",
    "DNS",
    "Dev Tools",
    "Digest Auth",
    "Discovery URL",
    "Docker Compose",
    "Docs",
    "Domain",
    "English",
    "Environment",
    "Environment dev",
    "Example",
    "Export dev",
    "Export staging",
    "Export",
    "Flows",
    "Git",
    "Grant type",
    "Grant type: Authorization Code + PKCE",
    "Grant type: Client Credentials",
    "Grant type: Implicit",
    "Grant type: Password Credentials",
    "Graph",
    "GraphQL",
    "HTTP",
    "Hawk",
    "Header",
    "Headers",
    "History",
    "Host",
    "HttpOnly",
    "Implicit",
    "Import",
    "JSON",
    "JWT Bearer",
    "Key",
    "Licence",
    "Load test",
    "MB",
    "MCP",
    "MCP: Claude Code",
    "Method",
    "Method: GET",
    "Method: POST",
    "NFTs",
    "NTLM",
    "Network",
    "No Auth",
    "OpenID Connect",
    "Orders API",
    "PEM",
    "PFX",
    "Params",
    "Passphrase",
    "Performance",
    "Password Credentials",
    "Password",
    "Path",
    "Payload",
    "Payments",
    "Post-response",
    "Prefix",
    "Presets",
    "Proxy",
    "Query params",
    "Query",
    "Redirect",
    "Refunds",
    "Refunds: Settings",
    "Region",
    "Request",
    "Rules",
    "Scope",
    "Script",
    "Secret Key",
    "Secret",
    "Secrets",
    "Secure",
    "Service",
    "Service: api",
    "Settings",
    "Signature method",
    "Staged Changes",
    "State",
    "TLS",
    "Tests",
    "Text",
    "Token Secret",
    "Token",
    "URL",
    "Username",
    "Value",
    "Variables",
    "Workspace",
    "binary",
    "git graph",
    "git",
    "ms",
    "none",
    "orders:read orders:write",
    "raw",
    "script",
    "x-www-form-urlencoded",
    "⌥↑",
    "⌥↓",
    "Visualize",
    "SKU Qty",
    "{{#each items}}",
    "  {{#each items}}",
];

const IN_THE_COOKIES: [&str; 5] = ["csrf", "localhost", "refresh", "session", "theme"];

const IN_A_SENT_REQUEST: [&str; 6] = [
    "Accept",
    "Connection",
    "Cookie",
    "gzip, br, zstd",
    "Orders",
    "TypeError: token is not defined",
];

const IN_GIT: [&str; 18] = [
    "",
    "    secret: true",
    "    value: THB",
    "+",
    "A",
    "Aborting",
    "D",
    "James",
    "M",
    "Nok",
    "Ploy",
    "error: Your local changes to the following files would be overwritten by checkout:",
    "feat(env): add staging",
    "name: dev",
    "orders",
    "variables:",
    "yamllint pirap",
    "−",
];

fn is_data(text: &str) -> bool {
    let looks_like_a_value = text
        .chars()
        .any(|letter| letter.is_ascii_digit() || "/_.-=•*⌘".contains(letter));
    let is_a_name = [
        "PORT",
        "api",
        "cart",
        "closed",
        "dev",
        "false",
        "location",
        "main",
        "notify",
        "password",
        "production",
        "sandbox",
        "staging",
        "token",
        "true",
    ]
    .contains(&text);
    let is_a_commit = match git().view {
        GitView::Ready { commits, .. } => commits.iter().any(|commit| commit.summary == text),
        GitView::Loading | GitView::NoRepository | GitView::Unreadable(_) => false,
    };
    let of_a_request = {
        let text = text.trim_start_matches('\u{2003}');
        let shown = text.split_once(", ").map_or(text, |(shown, _)| shown);
        let (method, name) = shown.split_once(' ').unwrap_or((shown, ""));
        let is_a_method = METHODS.contains(&method);
        let is_a_request = |name: &str| REQUESTS.contains(&name) || OF_THE_EXAMPLE.contains(&name);
        is_a_request(text) || is_a_method && (name.is_empty() || is_a_request(name))
    };
    let is_in_the_path = text.starts_with(':');
    is_in_the_path
        || looks_like_a_value
        || is_a_name
        || is_a_commit
        || of_a_request
        || IN_A_REQUEST.contains(&text)
        || IN_THE_COOKIES.contains(&text)
        || IN_GIT.contains(&text)
        || IN_A_SENT_REQUEST.contains(&text)
}

const METHODS: [&str; 8] = ["GET", "POST", "PUT", "PATCH", "DEL", "DELETE", "OPT", "WS"];

const IN_A_REQUEST: [&str; 14] = [
    "Answers",
    "Authorization",
    "Meaning",
    "Only while testing",
    "Prevents duplicates",
    "ReferenceError: totl is not defined",
    "Send an email after ordering",
    "Status",
    "The order is created",
    "Try without saving",
    "TypeError: token is not defined",
    "dev, Environment",
    "order created",
    "total is the sum of the items",
];

const OF_THE_EXAMPLE: [&str; 14] = [
    "JSONPlaceholder",
    "Posts",
    "Users",
    "Todos",
    "List posts",
    "Get a post",
    "List comments",
    "Create a post",
    "Replace a post",
    "Change the title",
    "Delete a post",
    "List users",
    "Get a user",
    "List completed todos",
];

const REQUESTS: [&str; 13] = [
    "Auth",
    "Cancel order",
    "Create order",
    "List orders",
    "Order events",
    "Orders",
    "Realtime",
    "Receipt",
    "Refunds",
    "Shop chat",
    "Update order",
    "Webhooks",
    "X-Api-Key",
];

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
    let first = fakes.saved();
    let mut app = open(&fakes, first, cx);
    assert!(app.says("Choose folder"));
    assert_eq!(app.label("language"), "Language: EN");
    app.pick("language", 1);
    assert!(app.says("เลือกโฟลเดอร์"));
    assert!(!app.says("Choose folder"));
    app.close();

    let kept = fakes.saved();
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
            pirap_text::speak(thai, cx);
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
                switched.contains("feat/checkout")
                    || state.starts_with("git-nogit")
                    || ["branch-none", "footer-none", "footer-long"].contains(state),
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

#[gpui_kit::test]
fn thai_lines_break_between_words(cx: &mut gpui_kit::TestAppContext) {
    let app = open(&Fakes::default(), Settings::default(), cx);
    let language = Language::of(&LanguageCode::parse("th").expect("the code is valid"));
    let messages = [
        Msg::StrayAbout,
        Msg::StrayAboutMany,
        Msg::ToastNewerAnswers,
        Msg::EnvironmentSourceAsks {
            file: "dev.yaml".to_owned(),
            path: "../shared/.env".to_owned(),
        },
    ];
    app.cx.update(|window, _| {
        let system = window.text_system().clone();
        for message in messages {
            let text = message.in_language(language);
            for width in 120..400 {
                let mut wrapper = system.line_wrapper(font("Helvetica"), px(14.));
                let line = [LineFragment::text(&text)];
                let breaks: Vec<usize> = wrapper
                    .wrap_line(&line, px(width as f32), IndentAdjustment::NoIndent)
                    .map(|end| end.ix)
                    .collect();
                assert!(!breaks.is_empty());
                for end in breaks {
                    let (before, after) = text.split_at(end);
                    let is_thai = |letter: Option<char>| {
                        letter.is_some_and(|letter| thai(letter.encode_utf8(&mut [0; 4])))
                    };
                    let splits_a_word =
                        is_thai(before.chars().next_back()) && is_thai(after.chars().next());
                    assert!(!splits_a_word, "{width}: {before} | {after}");
                }
            }
        }
    });
}

#[test]
fn thai_words_stay_whole() {
    let thai = Language::of(&LanguageCode::parse("th").expect("the code is valid"));
    let marked = |message: Msg| message.in_language(thai).replace('\u{200b}', "|");
    assert_eq!(marked(Msg::MenuLabelAbout), "ย้าย|ค่า|ไป|ไฟล์|ลับ|เมื่อ|บันทึก");
    assert_eq!(marked(Msg::GuardLabelAndSave), "ติด|ป้าย|ลับและ|บันทึก");
    let name = "TOKEN".to_owned();
    assert_eq!(
        marked(Msg::HistoryVariableChanged { name }),
        "แก้ตัวแปร TOKEN"
    );
}

#[gpui_kit::test]
fn labels_hold_no_marks_for_line_breaks(cx: &mut gpui_kit::TestAppContext) {
    for state in STATES {
        let mut app = open(&Fakes::default(), speaking("th"), cx);
        app.show(state);
        let labels = app.labels();
        let marked: Vec<_> = labels
            .iter()
            .filter(|label| label.contains('\u{200b}'))
            .collect();
        assert!(marked.is_empty(), "{state}: {marked:?}");
        app.close();
    }
}
