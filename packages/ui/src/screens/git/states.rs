use gpui_kit::{Context, SharedString, Window};
use pirap_components::Toast;
use pirap_domain::{FilesLayout, Timestamp};
use pirap_text::Msg;

use crate::dev::states::{NOW, commit, named};
use crate::screens::branches::model::{BranchModel, GitView};
use crate::screens::git::model::{
    ChangeKind, ChangedFile, ChangedFiles, ChangesView, CommitTrouble, Diff, DiffRow, FileChoice,
    FilePath, GitModel, GitPlace, GitProblem, GitWork, LastCommit, Lines, LooksSecret, OpenedFile,
    SecretPlace, Side, Unfinished,
};
use crate::screens::leaving::model::{Leaving, Loss};
use crate::screens::{GitTab, branches};
use crate::shared::Menu;
use crate::shell::Shell;

const DEV: &str = "pirap/environments/dev.yaml";
const STAGING: &str = "pirap/environments/staging.yaml";
const OLD_CART: &str = "pirap/collections/old-cart.yaml";
const CREATE_ORDER: &str = "pirap/collections/orders/create-order.yaml";
const MESSAGE_WITH_A_SECRET: &str = "feat(env): use token zk91-made-up";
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
            file(OLD_CART, ChangeKind::Deleted),
            file(CREATE_ORDER, ChangeKind::Modified),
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

fn by_name(name: &'static str, file: &'static str) -> LooksSecret {
    LooksSecret {
        place: SecretPlace::Name(name.into()),
        file: FilePath::new(file),
        can_be_opened: true,
    }
}

fn by_line(line: usize, file: &'static str) -> LooksSecret {
    LooksSecret {
        place: SecretPlace::Line(line),
        ..by_name("", file)
    }
}

fn looks_secret(values: Vec<LooksSecret>, too_large: Vec<FilePath>, model: GitModel) -> GitModel {
    GitModel {
        trouble: Some(CommitTrouble::LooksSecret {
            values,
            lines_of_the_message: Vec::new(),
            too_large,
        }),
        ..model
    }
}

fn with_problems(problems: Vec<GitProblem>, model: GitModel) -> GitModel {
    GitModel {
        trouble: Some(CommitTrouble::Problems(problems)),
        ..model
    }
}

fn model(name: &str, place: GitPlace) -> Option<GitModel> {
    let model = changes(place);
    let model = match name {
        "changes" | "tree" | "nomsg" | "graph" | "quit-message" => model,
        "first" => GitModel {
            opened: None,
            ..model
        },
        "outside" => GitModel {
            left_out: 2,
            ..model
        },
        "secret" => looks_secret(
            vec![by_name("currency_api_key", STAGING)],
            Vec::new(),
            model,
        ),
        "hook" => GitModel {
            trouble: Some(CommitTrouble::Hook {
                name: "pre-commit".into(),
                output: HOOK_OUTPUT.into(),
            }),
            ..model
        },
        "done" | "head-moved" => GitModel {
            files: ChangedFiles::new(Vec::new(), model.files.of(Side::Unstaged).to_vec()),
            opened: None,
            trouble: (name == "head-moved").then(|| CommitTrouble::HeadMoved {
                commit: "8c1f2d0".into(),
                index: None,
            }),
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
        "nogit" | "nogit-failed" | "nogit-running" => GitModel {
            work: (name == "nogit-running").then_some(GitWork::Starting { is_slow: true }),
            view: ChangesView::NoRepository,
            files: ChangedFiles::default(),
            drafts: 0,
            opened: None,
            ..model
        },
        "binary" => with_diff(Diff::Binary, model),
        "large" => with_diff(Diff::TooLarge, model),
        "secrets" => looks_secret(
            vec![
                by_name("currency_api_key", STAGING),
                by_line(4, STAGING),
                by_line(12, CREATE_ORDER),
            ],
            vec![FilePath::new(OLD_CART)],
            model,
        ),
        "secret-message" => GitModel {
            trouble: Some(CommitTrouble::LooksSecret {
                values: Vec::new(),
                lines_of_the_message: vec![1],
                too_large: Vec::new(),
            }),
            ..model
        },
        "no-convert" => with_diff(Diff::CannotConvertLineEnds, model),
        "unchecked" => looks_secret(Vec::new(), vec![FilePath::new(CREATE_ORDER)], model),
        "private" => with_problems(
            vec![GitProblem::new(
                Msg::GitPrivateStaged {
                    file: "dev.secret".to_owned(),
                    count: "1".to_owned(),
                },
                Msg::GitPrivateTrackedAbout {
                    command: "git rm --cached pirap/environments/dev.secret".to_owned(),
                },
            )],
            model,
        ),
        "by-hook" => with_problems(
            vec![
                GitProblem {
                    output: "pirap/environments/staging.yaml: currency_api_key".into(),
                    ..GitProblem::new(Msg::GitHookAddedSecrets, Msg::GitHookAddedAbout)
                },
                GitProblem::new(Msg::GitIndexBehind, Msg::GitIndexBehindAbout),
            ],
            model,
        ),
        "late" => GitModel {
            is_late: true,
            ..model
        },
        "late-first" => GitModel {
            view: ChangesView::Loading,
            files: ChangedFiles::default(),
            drafts: 0,
            opened: None,
            is_late: true,
            ..model
        },
        "running" | "quitting" => GitModel {
            work: Some(GitWork::Committing { is_slow: true }),
            ..model
        },
        _ => return None,
    };
    Some(model)
}

pub(crate) fn show(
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
    let branches = if name.starts_with("nogit") {
        BranchModel {
            init_trouble: (name == "nogit-failed").then(|| GitProblem {
                output: "fatal: cannot mkdir .git: Permission denied".into(),
                ..GitProblem::new(Msg::GitInitFailed, Msg::GitInitFailedAbout)
            }),
            view: GitView::NoRepository,
            work: model.work,
            root: shell.workspace.root.clone(),
            ..BranchModel::default()
        }
    } else {
        BranchModel {
            not_committed: model.files.count(),
            ..branches::states::git()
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
            "secret" | "secrets" | "unchecked" | "private" | "quit-message" => {
                git.write_message(SUBJECT, window, cx);
            }
            "hook" | "running" | "quitting" => git.write_message(WHOLE_MESSAGE, window, cx),
            "secret-message" => git.write_message(MESSAGE_WITH_A_SECRET, window, cx),
            "nomsg" => git.commit(false, window, cx),
            _ => {}
        }
    });
    let loses = match name {
        "quitting" => Some(Loss::RunningCommit),
        "quit-message" => Some(Loss::CommitMessage {
            workspace: "axum-shop".into(),
            branch: named("feat/checkout"),
            messages: 1,
        }),
        _ => None,
    };
    if let Some(loses) = loses {
        let workspace = None;
        shell.ask_to_leave(Some(Leaving { workspace, loses }), window, cx);
    }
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
