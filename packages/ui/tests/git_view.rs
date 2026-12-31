mod common;

use std::sync::Arc;

use common::{Fakes, Opened, open};
use gpui_kit::base::test_support::texts;
use gpui_kit::{Bounds, Pixels, TestAppContext, px, size};
use pirap_domain::{BranchKey, CommitInfo, LanguageCode, Settings};
use pirap_ui::dev::states::{STATES, branch_name, root};
use pirap_ui::screens::GitTab;
use pirap_ui::screens::branches::model::{BranchModel, BranchRow, GitView};
use pirap_ui::screens::branches::states::git;
use pirap_ui::screens::git::model::{
    ChangeKind, ChangedFile, ChangedFiles, ChangesView, Diff, DiffRow, FileChoice, FilePath,
    GitModel, GitPlace, Lines, OpenedFile, Side,
};

const FILE: &str = "pirap/a.yaml";
const ROWS: usize = 60;
const FIRST: &str = "The first commit of the list";
const LAST: &str = "The last commit of the list";

fn in_thai() -> Settings {
    Settings {
        language: LanguageCode::parse("th").expect("Thai is a language"),
        ..Settings::default()
    }
}

fn changes(renamed_from: Option<&str>, rows: Vec<DiffRow>) -> GitModel {
    let path = FilePath::new(FILE);
    let file = ChangedFile {
        path: path.clone(),
        kind: ChangeKind::Renamed,
        renamed_from: renamed_from.map(|from| FilePath::new(from.to_owned())),
    };
    GitModel {
        place: Some(GitPlace {
            root: root("/work/shop"),
            branch: BranchKey::Named(branch_name("main")),
        }),
        view: ChangesView::Ready,
        files: ChangedFiles::new(Vec::new(), vec![file]),
        opened: Some(OpenedFile {
            choice: FileChoice {
                side: Side::Unstaged,
                path,
            },
            diff: Diff::Lines(Lines::new(rows)),
        }),
        ..GitModel::default()
    }
}

fn added(new: u32, text: String) -> DiffRow {
    DiffRow::Added {
        new,
        text: text.into(),
    }
}

fn show_changes(app: &mut Opened<'_>, model: GitModel) {
    let git = app.shell.read_with(app.cx, |shell, _| shell.git.clone());
    app.cx.update(|window, cx| {
        git.update(cx, |git, cx| {
            let opened = model.opened.clone().expect("a file is opened");
            git.set(model, window, cx);
            let files = git.files().clone();
            files.update(cx, |files, cx| files.open(opened.choice, cx));
            git.show_tab(GitTab::Changes, cx);
        });
    });
    app.settle();
}

fn show_branches(app: &mut Opened<'_>, model: BranchModel) {
    let panel = (app.shell).read_with(app.cx, |shell, _| shell.branches.clone());
    let git = app.shell.read_with(app.cx, |shell, _| shell.git.clone());
    let now = panel.read_with(app.cx, |panel, _| panel.now);
    panel.update(app.cx, |panel, cx| panel.set(model.clone(), cx));
    git.update(app.cx, |git, cx| git.set_branches(model, now, cx));
    app.settle();
}

fn place_of(app: &mut Opened<'_>, wanted: &str) -> Option<Bounds<Pixels>> {
    app.cx.update(|window, _| {
        let texts = texts(window);
        let mut found = texts.iter().filter(|text| text.text() == wanted);
        found.next_back().map(|text| text.bounds())
    })
}

fn with_many_branches() -> BranchModel {
    let mut model = git();
    if let GitView::Ready { branches, .. } = &mut model.view {
        let tip = branches[0].tip.clone();
        branches.extend((0..ROWS).map(|index| BranchRow {
            name: branch_name(&format!("work-{index:02}")),
            tip: tip.clone(),
            tip_at: None,
            drafts: 0,
        }));
    }
    model
}

fn with_a_long_graph() -> BranchModel {
    let mut model = git();
    if let GitView::Ready { commits, graph, .. } = &mut model.view {
        let (first, row) = (commits[0].clone(), graph[0].clone());
        let named = |summary: &str| {
            let mut commit = CommitInfo::clone(&first);
            commit.summary = summary.to_owned();
            Arc::new(commit)
        };
        commits.insert(0, named(FIRST));
        commits.extend(vec![first.clone(); ROWS]);
        commits.push(named(LAST));
        graph.extend(vec![row; ROWS + 2]);
    }
    model
}

fn focused_label(app: &mut Opened<'_>) -> Option<String> {
    use gpui_kit::test::TestQueryExt as _;
    app.cx.update(|window, _| {
        let elements = window.elements().into_iter();
        let mut focused = elements.filter(|element| element.focused() == Some(true));
        focused.find_map(|element| element.label().map(str::to_owned))
    })
}

fn tab_to(app: &mut Opened<'_>, id: &'static str) {
    for _ in 0..80 {
        app.press("tab");
        if app.is_focused(id) {
            return;
        }
    }
    panic!("Tab does not reach {id}");
}

#[gpui_kit::test]
fn tab_reaches_the_lists_that_are_walked_with_arrows(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("git-first");
    tab_to(&mut app, "changed-files");
    let ring = |app: &mut Opened<'_>| app.has("changed-files-ring");
    assert!(ring(&mut app));
    app.press("down");
    assert!(!ring(&mut app));

    app.show("hist-list");
    tab_to(&mut app, "history-table");
    app.press("end");
    assert!(app.says("Dec 30, 2026 13:12:09"));
    tab_to(&mut app, "sidebar-width");
}

#[gpui_kit::test]
fn the_branch_panel_opens_at_its_first_branch(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("branch");
    show_branches(&mut app, with_many_branches());
    let shows = |app: &mut Opened<'_>, name: &str| {
        let labels = app.labels();
        labels.iter().any(|label| label.starts_with(name))
    };
    assert!(shows(&mut app, "work-00") && !shows(&mut app, "work-40"));
    for _ in 0..50 {
        app.press("tab");
    }
    assert!(!shows(&mut app, "work-00") && shows(&mut app, "work-40"));
    app.click("close-branches");
    app.click("branch");
    show_branches(&mut app, with_many_branches());
    assert!(shows(&mut app, "work-00") && !shows(&mut app, "work-40"));
}

#[gpui_kit::test]
fn every_branch_can_be_reached_with_tab(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("git-graph");
    show_branches(&mut app, with_many_branches());
    let walk = |app: &mut Opened<'_>| {
        let mut seen = Vec::new();
        for _ in 0..ROWS + 30 {
            app.press("tab");
            seen.extend(focused_label(app));
        }
        let is_seen = |name: &String| seen.iter().any(|label| label.starts_with(name));
        let names = (0..ROWS).map(|index| format!("work-{index:02}"));
        names.filter(|name| !is_seen(name)).collect::<Vec<_>>()
    };
    assert_eq!(walk(&mut app), Vec::<String>::new());

    app.show("branch");
    show_branches(&mut app, with_many_branches());
    assert_eq!(walk(&mut app), Vec::<String>::new());
}

#[gpui_kit::test]
fn the_end_of_the_widest_line_can_be_reached(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("git-changes");
    let thai = "ที่นี่".repeat(40);
    let plain = "x".repeat(300);
    let tabs = format!("{}{}", "\t".repeat(30), "y".repeat(200));
    let wide = "漢".repeat(250);
    let cases = [
        (plain.clone(), thai.clone()),
        (tabs, thai.clone()),
        (wide, "x".repeat(240)),
        (thai + &"ก".repeat(80), plain),
    ];
    for (line, other) in cases {
        let shown = line.replace('\t', "    ");
        let rows = vec![added(1, other), added(2, line)];
        show_changes(&mut app, changes(None, rows));
        app.click("diff");
        for _ in 0..80 {
            app.press("right");
        }
        let end = place_of(&mut app, &shown)
            .expect("the line is drawn")
            .right();
        let edge = app.find("diff").bounds().right();
        assert!(end <= edge + px(1.), "{shown}: {end:?} {edge:?}");
        app.press("home");
    }
}

#[gpui_kit::test]
fn a_long_diff_is_scrolled_with_the_keys(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("git-changes");
    let rows = (0..200)
        .map(|row| added(row, format!("line {row}")))
        .collect();
    show_changes(&mut app, changes(None, rows));
    tab_to(&mut app, "diff");
    assert!(app.says("line 0") && !app.says("line 199"));
    app.press("down");
    app.press("down");
    assert!(!app.says("line 0") && app.says("line 5"));
    app.press("up");
    app.press("up");
    assert!(app.says("line 0"));
    app.press("pagedown");
    assert!(!app.says("line 5") && app.says("line 30"));
    app.press("pageup");
    assert!(app.says("line 0"));
    app.press("end");
    assert!(app.says("line 199"));
    app.press("cmd-up");
    assert!(app.says("line 199"));
    app.press("home");
    assert!(app.says("line 0"));
}

#[gpui_kit::test]
fn a_long_graph_is_scrolled_with_the_keys(cx: &mut TestAppContext) {
    for (state, graph) in [("git-graph", "git-screen-graph"), ("branch", "git-graph")] {
        let mut app = open(&Fakes::default(), Settings::default(), cx);
        app.show(state);
        show_branches(&mut app, with_a_long_graph());
        tab_to(&mut app, graph);
        assert!(app.says(FIRST) && !app.says(LAST), "{graph}");
        app.press("end");
        assert!(!app.says(FIRST) && app.says(LAST), "{graph}");
        app.press("home");
        assert!(app.says(FIRST), "{graph}");
        app.close();
    }
}

#[gpui_kit::test]
fn no_text_shows_the_code_of_a_mark_for_line_breaks(cx: &mut TestAppContext) {
    for state in STATES {
        let mut app = open(&Fakes::default(), in_thai(), cx);
        app.show(state);
        let texts = app.texts();
        let marked: Vec<_> = texts
            .iter()
            .filter(|text| text.contains("\\u{200b}"))
            .collect();
        assert!(marked.is_empty(), "{state}: {marked:?}");
        app.close();
    }
}

#[gpui_kit::test]
fn a_long_old_path_leaves_room_for_the_button(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("git-changes");
    let old = "pirap/collections/orders-of-the-shop/".repeat(5);
    let rows = (0..12).map(|row| added(row, "x".to_owned())).collect();
    show_changes(&mut app, changes(Some(&old), rows));
    let whole = place_of(&mut app, FILE).expect("the path is drawn");
    let window = app.cx.update(|window, _| window.window_handle());
    app.cx
        .simulate_window_resize(window, size(px(900.), px(600.)));
    app.settle();
    let button = app.find("open-changed-file").bounds();
    assert!(button.right() <= px(900.), "{button:?}");
    let path = place_of(&mut app, FILE).expect("the path is drawn");
    assert_eq!(path.size.width, whole.size.width);
}

#[gpui_kit::test]
fn a_repository_without_commits_is_not_searched(cx: &mut TestAppContext) {
    let mut app = open(&Fakes::default(), Settings::default(), cx);
    app.show("branch");
    let mut model = git();
    model.view = GitView::Ready {
        branches: Vec::new(),
        commits: Vec::new(),
        graph: Vec::new(),
        has_more: false,
    };
    show_branches(&mut app, model);
    assert!(app.says("No commits yet"), "{:?}", app.texts());
    assert!(!app.says("No branch with this name"));
    app.write("zzz");
    assert!(app.says("No branch with this name"));
}
