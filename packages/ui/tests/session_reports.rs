mod common;

use std::path::{Path, PathBuf};
use std::time::Duration;

use common::shop::{SHOP, Shop, dev, dev_document, env_file, head, pairs, staging, values};
use common::{Opened, open};
use gpui_kit::TestAppContext;
use pirap_application::ports::{
    AppStoreError, DocumentStore as _, ExposedFile, NotPrivate, SettingsProblem, StoreError,
    WatchEvent,
};
use pirap_domain::{
    DocPath, Document, FormatVersion, ImportKind, ImportSource, SecretValue, Settings,
};
use pirap_ui::shared::{Command, Menu};

const TYPED: &str = "sk_test_abcdefghij0123456789";
const BASE_URL: usize = 0;
const LOG: usize = 1;
const API_TOKEN: usize = 2;

fn with_sources(paths: &[&str]) -> Document {
    let mut document = dev_document();
    let Document::Environment(environment) = &mut document else {
        unreachable!("the document of dev is an environment");
    };
    environment
        .sources
        .extend(paths.iter().map(|path| ImportSource {
            kind: ImportKind::Dotenv,
            path: (*path).to_owned(),
            group: None,
            extra: Default::default(),
        }));
    document
}

fn newer_draft_of(document: &DocPath) -> StoreError {
    StoreError::NewerFormat {
        file: format!("drafts/main/{document}"),
        needed: FormatVersion::CURRENT,
    }
}

fn close(app: Opened<'_>) {
    let desk = app.desk.clone();
    desk.update(app.cx, |desk, cx| desk.finish(cx));
    app.close();
}

fn has_label(app: &mut Opened<'_>, wanted: &str) -> bool {
    app.labels().iter().any(|label| label == wanted)
}

#[gpui_kit::test]
fn a_source_from_the_repository_is_read_only_after_the_user_confirms_it(cx: &mut TestAppContext) {
    let first = "../shared/\u{202e}vne.keys";
    let shop = Shop::with([
        (dev(), with_sources(&[first, "other/.env"])),
        (staging(), with_sources(&["../staging.env"])),
    ]);
    let mut app = shop.open(Menu::Environment, cx);
    let reads = |path: &str| shop.fakes.files.reads_of(&Path::new(SHOP).join(path));
    assert!(app.says(
        "dev.yaml points to ../shared/\\u{202e}vne.keys Pirap opens this file only after you confirm it on this Mac."
    ));
    assert_eq!((reads(first), reads("other/.env")), (0, 0));
    assert!(has_label(&mut app, "staging, needs a look"));

    app.click("confirm-source");
    assert_eq!((reads(first), reads("other/.env")), (1, 0));
    assert!(app.says(
        "dev.yaml points to other/.env Pirap opens this file only after you confirm it on this Mac."
    ));
    app.click("confirm-source");
    assert_eq!(reads("other/.env"), 1);
    assert!(!app.has("confirm-source"));
    assert!(!app.has("toast"));
    assert!(!has_label(&mut app, "dev, needs a look"));

    app.send(Command::ConfirmSource {
        document: dev(),
        key: "gone".to_owned(),
    });
    assert!(app.says("dev.yaml no longer points to this file"));
    assert_eq!(reads("../staging.env"), 0);
}

#[gpui_kit::test]
fn a_draft_of_a_newer_pirap_makes_its_environment_read_only(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    shop.put_local(&dev(), "order_id", "1042");
    let mut app = shop.open(Menu::Environment, cx);
    app.write_value(BASE_URL, "http://localhost:4000");
    close(app);
    let documents = &shop.workspace.documents;
    documents.refuse_drafts(Some(newer_draft_of(&dev())));

    let mut app = shop.open_as_saved(Menu::Environment, cx);
    assert!(app.says(
        "The draft of dev is from a newer Pirap These values come from the file. Update Pirap to edit them. The draft is untouched."
    ));
    assert!(app.says("http://localhost:3000"));
    assert!(has_label(&mut app, "dev, needs a look"));
    assert!(!app.has("toast"));
    let sent = app.sent();
    for button in ["import", "add-variable", "save"] {
        app.click(button);
    }
    app.click(("variable-name", LOG));
    app.click(("variable-value", LOG));
    app.click(("save-local", 3_usize));
    assert_eq!(sent.take(), []);
    assert!(!app.has(format!("edit-value-{LOG}")));
    assert!(!app.has("new-variable-name"));
    app.click("export");
    assert!(app.has("modal-panel"));
    app.click("leave-export");

    app.click(("environment", 1_usize));
    app.click("add-variable");
    assert!(app.has("new-variable-name"));
    app.press("escape");
    app.write_value(BASE_URL, "https://staging-2.test");
    assert!(app.says("Draft, 1 edit"));
    documents.refuse_drafts(None);
    assert!(shop.has_draft("main", &dev()));
}

#[gpui_kit::test]
fn edits_beside_a_newer_draft_can_only_be_saved(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    let documents = &shop.workspace.documents;
    let mut refusal = newer_draft_of(&dev());
    if let StoreError::NewerFormat { file, .. } = &mut refusal {
        *file = file.replace(".yaml", ".secret");
    }
    documents.refuse_drafts(Some(refusal));
    app.write_value(BASE_URL, "http://localhost:4000");
    assert!(app.says(
        "A newer Pirap keeps a draft of dev Your edits here are not kept as a draft. Save them before you close Pirap."
    ));
    assert!(!app.has("toast"));
    app.write_value(LOG, "debug");
    assert!(app.says("Draft, 2 edits"));
    app.click("save");
    assert_eq!(shop.on_disk(&dev())[0].1, "http://localhost:4000");
    assert_eq!(shop.on_disk(&dev())[1].1, "debug");
    assert!(!app.says("Draft, 2 edits"));
}

#[gpui_kit::test]
fn a_workspace_that_is_not_in_the_recent_list_says_so(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let words = "Opened, but Pirap could not add this workspace to the recent list";
    let mut app = open(&shop.fakes, Settings::default(), cx);
    shop.fakes.app.refuse_writes(true);
    app.send(Command::OpenWorkspace(shop.root.clone()));
    app.click(("menu", Menu::Environment as usize));
    assert!(app.says(words));
    assert!(app.says("http://localhost:3000"));
    app.click("dismiss-toast");
    assert!(!app.has("toast"));
    app.close();

    shop.fakes.app.refuse_writes(false);
    let mut app = shop.open(Menu::Environment, cx);
    assert!(!app.says(words));
    assert!(!app.has("toast"));
}

#[gpui_kit::test]
fn an_import_waits_while_the_answers_are_from_a_newer_pirap(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    shop.fakes.files.put(env_file(), "PORT=4000");
    let mut app = shop.open(Menu::Environment, cx);
    app.click("import");
    shop.fakes
        .app
        .refuse_answers(Some(AppStoreError::BrokenSettings {
            path: PathBuf::from("sources.yaml"),
            problem: SettingsProblem::NewerFormat {
                needed: FormatVersion::CURRENT,
            },
        }));
    app.click("import-chosen");
    assert!(app.says(
        "A newer Pirap saved the answers you gave on this Mac. Update Pirap, then try again."
    ));
    assert!(app.says("PORT"));
    assert!(app.has("import-chosen"));
    assert!(!shop.has_draft("main", &dev()));

    shop.fakes.app.refuse_answers(None);
    app.click("import-chosen");
    assert!(!app.has("import-chosen"));
    assert!(shop.has_draft("main", &dev()));
}

#[gpui_kit::test]
fn a_refused_first_import_can_be_tried_again(cx: &mut TestAppContext) {
    let shop = Shop::with([]).finds(ImportKind::Dotenv, env_file());
    shop.fakes.files.put(env_file(), "PORT=4000");
    let mut app = shop.open(Menu::Environment, cx);
    app.click("import-found");
    shop.fakes.app.refuse_answers(Some(AppStoreError::DiskFull));
    app.click("import-chosen");
    assert!(app.has("toast"));
    assert!(app.says("PORT"));
    shop.fakes.app.refuse_answers(None);
    app.click("import-chosen");
    app.click("save");
    assert_eq!(shop.on_disk(&dev()), pairs(&[("PORT", "4000")]));
}

#[gpui_kit::test]
fn the_warning_names_the_secret_that_a_value_copies(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    app.click(("environment", 1_usize));
    app.write_value(BASE_URL, "demo-token-not-real");
    app.click("save");
    assert!(app.says(
        "This value is a copy of a secret. If you save it as it is, it goes to staging.yaml and everyone who can see the repository can open that file."
    ));
    assert!(app.says("Same as api_token in dev"));
    assert_eq!(shop.on_disk(&staging())[0].1, "https://staging.test");
    app.click("leave-guard");

    app.write_value(BASE_URL, TYPED);
    app.click("save");
    assert!(app.has("modal-panel"));
    assert!(!app.says("Same as api_token in dev"));
    assert!(app.says(
        "This value looks like a credential. If you save it as it is, it goes to staging.yaml and everyone who can see the repository can open that file."
    ));
}

#[gpui_kit::test]
fn a_script_value_of_a_secret_moves_to_the_secret_file(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    shop.put_local(&dev(), "api_token", "demo-script-token");
    let mut app = shop.open(Menu::Environment, cx);
    assert!(app.says("script"));
    assert!(!app.says("demo-script-token"));
    assert!(!app.has(("save-local", LOG)));
    app.click(("save-local", API_TOKEN));
    let kept = shop.secret_on_disk(&dev(), "api_token");
    assert_eq!(
        kept.map(|kept| kept.expose().to_owned()).as_deref(),
        Some("demo-script-token")
    );
    assert_eq!(shop.on_disk(&dev())[API_TOKEN].1, "secret");
    assert!(!app.has(("save-local", API_TOKEN)));
    assert!(!app.says("script"));
}

fn lose_the_place_of_a_text(shop: &Shop) {
    let documents = &shop.workspace.documents;
    let branch = head("main").branch;
    let loaded = documents.load_draft(&branch, &dev());
    let mut loaded = loaded
        .expect("the draft can be read")
        .expect("the text was typed in a draft");
    loaded.draft.document = values(&[("base_url", "http://localhost:3000"), ("LOG", "info")]);
    if let (Document::Environment(draft), Document::Environment(file)) =
        (&mut loaded.draft.document, dev_document())
    {
        draft.variables = file.variables;
    }
    documents
        .save_draft(&loaded.draft, &loaded.secrets)
        .expect("the draft can be written");
}

#[gpui_kit::test]
fn a_text_without_a_field_stays_until_it_is_discarded(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::Environment, cx);
    app.write_value(LOG, TYPED);
    close(app);
    lose_the_place_of_a_text(&shop);

    let mut app = shop.open_as_saved(Menu::Environment, cx);
    assert!(app.says("1 text has lost its field"));
    assert!(app.says("info"));
    assert!(!app.says(TYPED));
    assert!(!app.says("Draft, 1 edit"));
    assert!(has_label(&mut app, "dev, needs a look"));
    app.click(("copy-stray", 0_usize));
    let copied = shop.fakes.clipboard.copied();
    assert_eq!(copied, [SecretValue::new(TYPED)]);
    assert_eq!(app.clipboard(), None);
    let screen = app
        .shell
        .read_with(app.cx, |shell, _| shell.environment.clone());
    assert!(screen.read_with(app.cx, |screen, _| screen.has_copied_stray(0)));
    assert!(!app.says(TYPED));
    app.click(("reveal-stray", 0_usize));
    assert!(app.says(TYPED));
    app.click(("menu", Menu::History as usize));
    app.click(("menu", Menu::Environment as usize));
    assert!(!app.says(TYPED));

    assert!(app.says("Discard text"));
    app.write_value(BASE_URL, "http://localhost:4000");
    assert!(app.says("Discarding also drops your 1 edit."));
    assert!(app.says("Discard whole draft"));
    app.click("save");
    assert_eq!(shop.on_disk(&dev())[0].1, "http://localhost:4000");
    assert!(app.says("Discard text"));
    assert!(shop.has_draft("main", &dev()));

    app.click("discard-strays");
    assert!(!app.has("strays"));
    assert!(!shop.has_draft("main", &dev()));
    assert_eq!(shop.on_disk(&dev())[0].1, "http://localhost:4000");
    assert!(!has_label(&mut app, "dev, needs a look"));
}

fn broken_secrets(is_newer: bool) -> StoreError {
    let file = "environments/staging.secret".to_owned();
    if is_newer {
        let needed = FormatVersion::CURRENT;
        return StoreError::NewerFormat { file, needed };
    }
    StoreError::Parse {
        file,
        line: Some(3),
    }
}

const REPAIR: &str = "Pirap can't read pirap/environments/staging.secret so it can't tell which values are secret. Nothing was saved. Repair the file, or remove it if you don't need its values, then try again.";
const UPDATE: &str = "A newer Pirap saved pirap/environments/staging.secret so this version can't tell which values are secret. Nothing was saved. Update Pirap, or remove the file if you don't need its values, then try again.";

#[gpui_kit::test]
fn a_save_that_a_broken_secret_file_stops_names_that_file(cx: &mut TestAppContext) {
    let locked = Path::new(SHOP).join("pirap/environments/staging.secret");
    let whole_path = REPAIR.replace("pirap/environments", "/work/shop/pirap/environments");
    for (error, message) in [
        (broken_secrets(false), REPAIR),
        (broken_secrets(true), UPDATE),
        (StoreError::Permission(locked), &whole_path),
    ] {
        let shop = Shop::usual();
        let documents = &shop.workspace.documents;
        documents.break_private_values(&staging(), Some(error));
        let mut app = shop.open(Menu::Environment, cx);
        app.write_value(LOG, "debug");
        app.click("save");
        assert!(app.says(message), "{:?}", app.texts());
        assert!(shop.has_draft("main", &dev()));
        documents.break_private_values(&staging(), None);
        app.click("save");
        assert!(
            shop.on_disk(&dev())
                .contains(&("LOG".into(), "debug".into()))
        );
        close(app);
    }
}

#[gpui_kit::test]
fn an_export_that_a_broken_secret_file_stops_names_that_file(cx: &mut TestAppContext) {
    for (is_newer, message) in [(false, REPAIR), (true, UPDATE)] {
        let shop = Shop::usual();
        let documents = &shop.workspace.documents;
        let mut app = shop.open(Menu::Environment, cx);
        app.click("export");
        app.click("choose-destination");
        documents.break_private_values(&staging(), Some(broken_secrets(is_newer)));
        shop.reads_again(&staging());
        app.settle();
        assert!(!app.has("modal-panel"));
        assert!(app.says(message), "{:?}", app.texts());

        app.click("dismiss-toast");
        let file = PathBuf::from("/out/dev.env");
        app.cx.simulate_new_path_selection(|_| Some(file.clone()));
        app.settle();
        assert!(app.says(message), "{:?}", app.texts());
        assert!(shop.fakes.files.text(&file).is_none());

        app.click("dismiss-toast");
        app.click("export");
        assert!(!app.has("modal-panel"));
        assert!(app.says(message), "{:?}", app.texts());

        app.click("dismiss-toast");
        shop.edit_outside(&dev(), values(&[("base_url", "http://localhost:5000")]));
        app.settle();
        assert!(app.says("http://localhost:5000"));
        assert!(!app.has("toast"), "it is said once");

        documents.break_private_values(&staging(), None);
        shop.reads_again(&staging());
        app.settle();
        app.click("export");
        assert!(app.has("modal-panel"));
        close(app);
    }
}

#[gpui_kit::test]
fn a_draft_of_another_window_is_named_with_the_file_that_keeps_it(cx: &mut TestAppContext) {
    let mut named = dev_document();
    if let Document::Environment(environment) = &mut named {
        environment.name = "Local".to_owned();
    }
    let shop = Shop::with([(dev(), named)]);
    let mut app = shop.open(Menu::Environment, cx);
    let file = "pirap/drafts/main/environments/dev.yaml.kept-1";
    shop.workspace.documents.find_another_draft(file);
    app.write_value(BASE_URL, "http://localhost:4000");
    app.cx.executor().advance_clock(Duration::from_secs(5));
    app.settle();
    assert!(app.has("toast"));
    let told = format!("Another window also has a draft of Local. It is kept in {file}");
    assert!(app.says(&told), "{:?}", app.texts());
}

fn exposed(file: &str, reason: NotPrivate) -> ExposedFile {
    ExposedFile {
        file: format!("pirap/environments/{file}"),
        reason,
    }
}

fn expose(shop: &Shop, files: Vec<ExposedFile>) {
    shop.workspace.documents.expose(Ok(files));
    let watcher = &shop.workspace.watcher;
    watcher.send(&WatchEvent::IgnoreRulesChanged);
}

const OPEN: &str = "Git could take 1 file with private values: dev.secret";
const TRACKED: &str = "Git could take 2 files with private values, such as dev.secret";
const REMOVE: &str = "git rm --cached pirap/environments/dev.secret";

#[gpui_kit::test]
fn private_files_that_git_could_take_stay_on_the_environment_page(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let open = exposed("dev.secret", NotPrivate::NotIgnored);
    shop.workspace.documents.expose(Ok(vec![open.clone()]));
    let mut app = shop.open(Menu::Environment, cx);
    assert_eq!(app.label("git-could-take-it"), OPEN);
    assert!(!app.has("copy-command"));
    assert!(!app.has("toast"));

    let tracked = exposed("dev.secret", NotPrivate::TrackedByGit);
    let staging = exposed("staging.secret", NotPrivate::NotIgnored);
    expose(&shop, vec![tracked, staging]);
    app.settle();
    assert_eq!(app.label("git-could-take-it"), TRACKED);
    app.click("copy-command");
    assert_eq!(app.clipboard().as_deref(), Some(REMOVE));
    assert!(!app.has("toast"));

    app.write_value(BASE_URL, "http://localhost:4000");
    app.click("save");
    app.click(("environment", 1_usize));
    assert_eq!(app.label("git-could-take-it"), TRACKED);
    app.click("leave-exposed");
    assert!(!app.has("git-could-take-it"));
    app.click(("environment", 0_usize));
    assert!(!app.has("git-could-take-it"));

    expose(&shop, vec![open]);
    app.settle();
    assert_eq!(app.label("git-could-take-it"), OPEN);
    expose(&shop, Vec::new());
    app.settle();
    assert!(!app.has("git-could-take-it"));
}

#[gpui_kit::test]
fn private_files_are_told_on_another_menu_first(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let mut app = shop.open(Menu::History, cx);
    expose(&shop, vec![exposed("dev.secret", NotPrivate::NotIgnored)]);
    app.settle();
    assert_eq!(
        app.label("toast"),
        "Git does not ignore pirap/environments/dev.secret, which holds private values. \
         Add *.secret in .gitignore or remove the line that lets this file in."
    );
    app.click(("menu", Menu::Environment as usize));
    assert!(!app.has("toast"));
    assert_eq!(app.label("git-could-take-it"), OPEN);

    app.click(("menu", Menu::History as usize));
    let tracked = exposed("dev.secret", NotPrivate::TrackedByGit);
    let staging = exposed("staging.secret", NotPrivate::NotIgnored);
    expose(&shop, vec![tracked, staging]);
    app.settle();
    assert_eq!(
        app.label("toast"),
        "Git could take 2 files with private values. It tracks pirap/environments/dev.secret. \
         Run git rm --cached pirap/environments/dev.secret in the workspace folder. \
         Pirap does not take it out of git for you."
    );
    expose(&shop, Vec::new());
    app.settle();
    assert!(!app.has("toast"));
    app.click(("menu", Menu::Environment as usize));
    assert!(!app.has("git-could-take-it"));
}

#[gpui_kit::test]
fn a_save_that_git_stops_is_told_before_the_other_files(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    shop.workspace
        .documents
        .expose(Ok(vec![exposed("staging.secret", NotPrivate::NotIgnored)]));
    let mut app = shop.open(Menu::Environment, cx);
    let refusal = StoreError::NotPrivate {
        file: "pirap/environments/dev.secret".into(),
        reason: NotPrivate::TrackedByGit,
    };
    app.write_value(BASE_URL, "http://localhost:4000");
    shop.workspace.documents.fail_next(refusal);
    app.click("save");
    assert!(app.label("git-could-take-it").starts_with("Not saved"));
    assert!(!app.has("leave-exposed"));
    app.click("save");
    assert!(app.label("git-could-take-it").contains("staging.secret"));
    app.close();
}

#[gpui_kit::test]
fn a_source_that_cannot_be_read_is_told(cx: &mut TestAppContext) {
    let shop = Shop::with([(dev(), with_sources(&[".env", "other/.env"]))]);
    let other = Path::new(SHOP).join("other/.env");
    shop.fakes.files.put(env_file(), "LOG=info");
    shop.fakes.files.put(other.clone(), "LOG=info");
    let mut app = shop.open(Menu::Environment, cx);
    let told = |file: &str| {
        format!(
            "Can't read {file} Pirap can't tell you when this file changes. dev keeps its values."
        )
    };
    app.click("confirm-source");
    app.click("confirm-source");
    assert!(!app.has("review"));

    shop.change_env_file("not an assignment");
    app.settle();
    assert!(app.says(&told(".env")), "{:?}", app.texts());
    app.click("later");
    assert!(!app.has("review"));

    shop.fakes.files.put(other.clone(), "not an assignment");
    let watcher = &shop.workspace.watcher;
    watcher.send(&WatchEvent::SourceFileChanged(other));
    app.settle();
    assert!(app.says(&told("other/.env")));
    app.click("review");
    assert!(app.says("shop/other/.env"));
    app.click("leave-import");

    shop.change_env_file("LOG=debug");
    app.settle();
    assert!(app.says(".env changed 1 variable dev keeps its values until you pull the changes."));
}

#[gpui_kit::test]
fn a_source_that_is_not_on_this_mac_is_not_told(cx: &mut TestAppContext) {
    let shop = Shop::with([(dev(), with_sources(&[".env"]))]);
    let mut app = shop.open(Menu::Environment, cx);
    app.click("confirm-source");
    assert!(!app.has("confirm-source"));
    assert!(!app.has("review"));
}
