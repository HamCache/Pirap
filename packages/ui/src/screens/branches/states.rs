use std::sync::Arc;

use gpui_kit::{Context, Window};
use pirap_domain::graph::Lanes;
use pirap_domain::{BranchKey, CommitInfo, RefLabel, Timestamp};
use pirap_text::Msg;

use crate::dev::states::{DAY, HOUR, NOW, branch_name, commit, named, root};
use crate::screens::branches::model::{BranchModel, BranchRow, GitView};
use crate::screens::git::model::{GitProblem, GitWork, SwitchTrouble};
use crate::shell::Shell;

pub fn git() -> BranchModel {
    let commits: Vec<CommitInfo> = [
        (
            "a41c9e2",
            "James",
            "Add Idempotency-Key to create order",
            2 * HOUR,
            &["c93f0b1"][..],
            Some("feat/checkout"),
        ),
        (
            "7be10d4",
            "Nok",
            "Update openapi to 3.2",
            5 * HOUR,
            &["e08b7c3"],
            Some("main"),
        ),
        (
            "c93f0b1",
            "James",
            "Fix sample order body",
            DAY,
            &["91aa6f0"],
            None,
        ),
        (
            "5d2e8aa",
            "Ploy",
            "Fix negative refund amount",
            DAY,
            &["2f47d19"],
            Some("fix/refund"),
        ),
        (
            "e08b7c3",
            "James",
            "Merge feat/login",
            2 * DAY,
            &["2f47d19", "b6630ce"],
            None,
        ),
        (
            "91aa6f0",
            "Nok",
            "Start checkout work",
            2 * DAY,
            &["2f47d19"],
            None,
        ),
        (
            "2f47d19",
            "James",
            "Add order.paid webhook",
            3 * DAY,
            &["0c1d5be"],
            None,
        ),
        (
            "b6630ce",
            "Ploy",
            "Add login with OAuth2",
            3 * DAY,
            &["0c1d5be"],
            None,
        ),
        (
            "0c1d5be",
            "James",
            "Start Orders collection",
            5 * DAY,
            &[],
            None,
        ),
    ]
    .into_iter()
    .map(|(id, author, summary, age, parents, branch)| CommitInfo {
        id: commit(id),
        parents: parents.iter().map(|parent| commit(parent)).collect(),
        author: author.to_owned(),
        committed_at: Timestamp::from_millis(NOW - age),
        summary: summary.to_owned(),
        refs: branch
            .map(|branch| RefLabel::Branch(branch_name(branch)))
            .into_iter()
            .collect(),
    })
    .collect();
    let graph = Lanes::default().place(&commits);
    let branch = |name: &str, tip: &str, age: i64, drafts: usize| BranchRow {
        name: branch_name(name),
        tip: commit(tip),
        tip_at: Some(Timestamp::from_millis(NOW - age)),
        drafts,
    };
    BranchModel {
        current: named("feat/checkout"),
        view: GitView::Ready {
            branches: vec![
                branch("feat/checkout", "a41c9e2", 2 * HOUR, 2),
                branch("main", "7be10d4", 5 * HOUR, 0),
                branch("fix/refund", "5d2e8aa", DAY, 1),
            ],
            commits: commits.into_iter().map(Arc::new).collect(),
            graph: graph.into_iter().map(Arc::new).collect(),
            has_more: false,
        },
        not_committed: 5,
        root: Some(root("/work/axum-shop")),
        ..BranchModel::default()
    }
}

const REFUSED_SWITCH: &str =
    "error: Your local changes to the following files would be overwritten by checkout:
\tpirap/environments/dev.yaml
Please commit your changes or stash them before you switch branches.
Aborting";

fn refused_switch() -> BranchModel {
    let branch = branch_name("main");
    let problem = GitProblem {
        output: "pirap/environments/dev.yaml".into(),
        words_of_git: REFUSED_SWITCH.into(),
        ..GitProblem::new(
            Msg::BranchSwitchWouldOverwrite,
            Msg::BranchSwitchWouldOverwriteAbout {
                count: "1".to_owned(),
            },
        )
    };
    BranchModel {
        switch_trouble: Some(SwitchTrouble { branch, problem }),
        ..git()
    }
}

fn no_git(shell: &Shell) -> BranchModel {
    BranchModel {
        view: GitView::NoRepository,
        root: shell.workspace.root.clone(),
        ..BranchModel::default()
    }
}

pub fn with_a_long_name() -> BranchModel {
    let long = branch_name(&format!("feat/{}", "checkout-".repeat(22))[..200]);
    let mut model = git();
    model.current = BranchKey::Named(long.clone());
    if let GitView::Ready { branches, .. } = &mut model.view {
        branches[0].name = long;
    }
    model
}

pub(crate) fn show_closed(shell: &mut Shell, name: &str, cx: &mut Context<Shell>) -> bool {
    let model = match name {
        "none" => no_git(shell),
        "long" => with_a_long_name(),
        _ => return false,
    };
    shell
        .branches
        .update(cx, |branches, cx| branches.set(model, cx));
    true
}

pub(crate) fn show(
    shell: &mut Shell,
    name: &str,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> bool {
    let no_git = no_git(shell);
    shell.branches.update(cx, |branches, cx| {
        if name == "none" {
            branches.set(no_git, cx);
        }
        if name == "long" {
            branches.set(with_a_long_name(), cx);
        }
        if name == "refused" {
            branches.set(refused_switch(), cx);
        }
        branches.open(window, cx);
        if name == "switching" {
            let work = Some(GitWork::Switching { is_slow: true });
            branches.set(BranchModel { work, ..git() }, cx);
        }
        if ["other", "refused", "switching"].contains(&name) {
            branches.pick(branch_name("main"), cx);
        }
    });
    true
}
