use gpui_kit::{Context, SharedString, Window};
use pirap_domain::{FilesLayout, Timestamp};

use super::states::{self, NOW, commit, named};
use crate::model::{
    BranchModel, ChangeKind, ChangedFile, ChangedFiles, ChangesView, CommitTrouble, Diff, DiffRow,
    FileChoice, FilePath, GitModel, GitPlace, GitView, GitWork, LastCommit, Lines, LooksSecret,
    Menu, OpenedFile, SecretPlace, Side, Unfinished,
};
use crate::parts::Toast;
use crate::screens::GitTab;
use crate::shell::Shell;
use crate::text::Msg;

const DEV: &str = "pirap/environments/dev.yaml";
const STAGING: &str = "pirap/environments/staging.yaml";
const SUBJECT: &str = "feat(env): add staging";
const WHOLE_MESSAGE: &str = "feat(env): add staging\n\nPoint dev at port 8080 and add a currency.";
const HOOK_OUTPUT: &str = "yamllint pirap\npirap/environments/staging.yaml:4: trailing spaces";

fn file(path: &'static str, kind: ChangeKind) -> ChangedFile {
    ChangedFile {
        path: FilePath::new(path),
        kind,
        renamed_from: None,
    }
}

pub fn files() -> ChangedFiles {
    ChangedFiles::new(
        vec![
            file(".gitignore", ChangeKind::Modified),
            file(DEV, ChangeKind::Modified),
            file(STAGING, ChangeKind::Added),
        ],
        vec![
            file("pirap/collections/old-cart.yaml", ChangeKind::Deleted),
            file(
                "pirap/collections/orders/create-order.yaml",
                ChangeKind::Modified,
            ),
        ],
    )
}

fn diff() -> Diff {
    let lines = [
        (" ", "name: dev"),
        (" ", "variables:"),
        (" ", "  - name: base_url"),
        ("-", "    value: http://localhost:3000"),
        ("+", "    value: http://localhost:8080"),
        (" ", "  - name: timeout_ms"),
        (" ", "    value: \"3000\""),
        ("+", "  - name: currency"),
        ("+", "    value: THB"),
        (" ", "  - name: api_token"),
        (" ", "    secret: true"),
    ];
    let (mut old, mut new) = (0, 0);
    let rows = lines.map(|(sign, text)| {
        let text = SharedString::from(text);
        old += u32::from(sign != "+");
        new += u32::from(sign != "-");
        match sign {
            "+" => DiffRow::Added { new, text },
            "-" => DiffRow::Removed { old, text },
            _ => DiffRow::Same { old, new, text },
        }
    });
    Diff::Lines(Lines::new(rows.into()))
}

fn dev_file() -> FileChoice {
    FileChoice {
        side: Side::Staged,
        path: FilePath::new(DEV),
    }
}

fn changes(place: GitPlace) -> GitModel {
    GitModel {
        place: Some(place),
        view: ChangesView::Ready,
        files: files(),
        drafts: 1,
        opened: Some(OpenedFile {
            choice: dev_file(),
            diff: diff(),
        }),
        last_commit: Some(LastCommit {
            id: commit("a41c9e2"),
            summary: "Add Idempotency-Key to create order".into(),
        }),
        not_pushed: 1,
        ..GitModel::default()
    }
}

fn with_diff(diff: Diff, model: GitModel) -> GitModel {
    let choice = dev_file();
    GitModel {
        opened: Some(OpenedFile { choice, diff }),
        ..model
    }
}

fn model(name: &str, place: GitPlace) -> Option<GitModel> {
    let model = changes(place);
    let model = match name {
        "changes" | "tree" | "nomsg" | "graph" => model,
        "first" => GitModel {
            opened: None,
            ..model
        },
        "outside" => GitModel {
            left_out: 2,
            ..model
        },
        "secret" => GitModel {
            trouble: Some(CommitTrouble::LooksSecret {
                values: vec![LooksSecret {
                    place: SecretPlace::Name("currency_api_key".into()),
                    file: FilePath::new(STAGING),
                    can_be_opened: true,
                }],
                too_large: Vec::new(),
            }),
            ..model
        },
        "hook" => GitModel {
            trouble: Some(CommitTrouble::Hook {
                name: "pre-commit".into(),
                output: HOOK_OUTPUT.into(),
            }),
            ..model
        },
        "done" => GitModel {
            files: ChangedFiles::new(Vec::new(), model.files.of(Side::Unstaged).to_vec()),
            opened: None,
            ..model
        },
        "clean" => GitModel {
            files: ChangedFiles::default(),
            drafts: 0,
            opened: None,
            ..model
        },
        "merge" => GitModel {
            unfinished: Some(Unfinished::Merge),
            ..model
        },
        "nogit" => GitModel {
            view: ChangesView::NoRepository,
            files: ChangedFiles::default(),
            drafts: 0,
            opened: None,
            ..model
        },
        "binary" => with_diff(Diff::Binary, model),
        "large" => with_diff(Diff::TooLarge, model),
        "running" => GitModel {
            work: Some(GitWork::Committing { is_slow: true }),
            ..model
        },
        _ => return None,
    };
    Some(model)
}

pub(super) fn show(
    shell: &mut Shell,
    name: &str,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> bool {
    let Some(root) = shell.workspace.root.clone() else {
        return false;
    };
    let place = GitPlace {
        root,
        branch: named("feat/checkout"),
    };
    let Some(model) = model(name, place) else {
        return false;
    };
    let branches = if name == "nogit" {
        BranchModel {
            view: GitView::NoRepository,
            ..BranchModel::default()
        }
    } else {
        BranchModel {
            not_committed: model.files.count(),
            ..states::git()
        }
    };
    shell
        .branches
        .update(cx, |panel, cx| panel.set(branches.clone(), cx));
    shell.show(Menu::Git, cx);
    shell.git.update(cx, |git, cx| {
        git.set_branches(branches, Timestamp::from_millis(NOW), cx);
        let opened = model.opened.as_ref().map(|opened| opened.choice.clone());
        git.set(model, window, cx);
        if let Some(choice) = opened {
            git.files().update(cx, |files, cx| files.open(choice, cx));
        }
        match name {
            "tree" => git.set_layout(FilesLayout::Tree, cx),
            "graph" => git.show_tab(GitTab::Graph, cx),
            "secret" => git.write_message(SUBJECT, window, cx),
            "hook" | "running" => git.write_message(WHOLE_MESSAGE, window, cx),
            "nomsg" => git.commit(false, window, cx),
            _ => {}
        }
    });
    if name == "done" {
        let message = Msg::GitCommitted {
            count: "3".to_owned(),
            commit: "8c1f2d0".to_owned(),
        };
        shell.toasts.update(cx, |toasts, cx| {
            toasts.show(Toast::Committed(message), cx);
        });
    }
    true
}
