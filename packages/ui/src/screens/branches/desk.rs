use std::collections::HashMap;
use std::num::NonZeroUsize;
use std::sync::Arc;

use gpui_kit::{Context, Window};
use pirap_application::ports::CommitPage;
use pirap_application::session::{BranchPanel, SessionError};
use pirap_domain::graph::{GraphRow, Lanes};
use pirap_domain::{BranchKey, CommitId, CommitInfo, Timestamp};

use crate::desk::Desk;
use crate::screens::branches::model::{BranchModel, BranchRow, GitView};

const PAGE: NonZeroUsize = NonZeroUsize::new(200).expect("200 is not zero");

#[derive(Default)]
pub(crate) struct BranchDesk {
    panel: Option<BranchPanel>,
    trouble: Option<SessionError>,
    lanes: Lanes,
    commits: Vec<Arc<CommitInfo>>,
    graph: Vec<Arc<GraphRow>>,
    has_more: bool,
    is_loading: bool,
    asked: u64,
}

impl BranchDesk {
    pub fn names(&self) -> Vec<BranchKey> {
        self.panel.as_ref().map_or_else(Vec::new, |panel| {
            panel
                .branches
                .iter()
                .map(|branch| BranchKey::Named(branch.name.clone()))
                .collect()
        })
    }

    fn add(&mut self, page: CommitPage) {
        let rows = self.lanes.place(&page.commits);
        self.graph.extend(rows.into_iter().map(Arc::new));
        self.commits.extend(page.commits.into_iter().map(Arc::new));
        self.has_more = page.has_more;
    }

    fn view(&self, current: &BranchKey) -> GitView {
        if let Some(error) = &self.trouble {
            return GitView::Unreadable(error.to_string().into());
        }
        if *current == BranchKey::NoGit {
            return GitView::NoRepository;
        }
        let Some(panel) = &self.panel else {
            return GitView::Loading;
        };
        let mut tips: HashMap<&CommitId, Option<Timestamp>> = (panel.branches.iter())
            .map(|branch| (&branch.tip, None))
            .collect();
        for commit in &self.commits {
            if let Some(at) = tips.get_mut(&commit.id) {
                *at = Some(commit.committed_at);
            }
        }
        let branches = panel.branches.iter().map(|branch| {
            let key = BranchKey::Named(branch.name.clone());
            BranchRow {
                name: branch.name.clone(),
                tip: branch.tip.clone(),
                tip_at: tips.get(&branch.tip).copied().flatten(),
                drafts: panel.drafts_by_branch.get(&key).copied().unwrap_or(0),
            }
        });
        GitView::Ready {
            branches: branches.collect(),
            commits: self.commits.clone(),
            graph: self.graph.clone(),
            has_more: self.has_more,
        }
    }
}

impl Desk {
    pub(crate) fn load_branches(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = &mut self.open else {
            return;
        };
        open.branches.asked += 1;
        open.branches.is_loading = true;
        let asked = open.branches.asked;
        let wanted = open.branches.commits.len().max(PAGE.get());
        let wanted = NonZeroUsize::new(wanted).unwrap_or(PAGE);
        self.in_background(
            window,
            cx,
            move |session| {
                let panel = session.branch_panel()?;
                Ok((panel, session.commits(0, wanted)?))
            },
            move |desk, loaded, window, cx| {
                let Some(open) = &mut desk.open else {
                    return;
                };
                if open.branches.asked != asked {
                    return;
                }
                let mut branches = BranchDesk {
                    asked,
                    ..BranchDesk::default()
                };
                match loaded {
                    Ok((panel, page)) => {
                        branches.panel = Some(panel);
                        branches.add(page);
                    }
                    Err(error) => branches.trouble = Some(error),
                }
                open.branches = branches;
                desk.show_branches(cx);
                desk.show_history_model(window, cx);
            },
        );
    }

    pub(crate) fn load_more_commits(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = &mut self.open else {
            return;
        };
        if open.branches.is_loading || !open.branches.has_more {
            return;
        }
        open.branches.is_loading = true;
        let (asked, skip) = (open.branches.asked, open.branches.commits.len());
        self.in_background(
            window,
            cx,
            move |session| session.commits(skip, PAGE),
            move |desk, page, _, cx| {
                let Some(open) = &mut desk.open else {
                    return;
                };
                if open.branches.asked != asked {
                    return;
                }
                open.branches.is_loading = false;
                match page {
                    Ok(page) => open.branches.add(page),
                    Err(error) => open.branches.trouble = Some(error),
                }
                desk.show_branches(cx);
            },
        );
    }

    pub(crate) fn show_branches(&mut self, cx: &mut Context<Self>) {
        let Some(open) = &self.open else {
            return;
        };
        let current = open.branch.clone();
        let panel = open.branches.panel.as_ref();
        let has_no_git = current == BranchKey::NoGit;
        let init_trouble = has_no_git.then(|| open.git.first_problem());
        let model = BranchModel {
            view: open.branches.view(&current),
            must_commit_ignore_line: panel.is_some_and(|panel| panel.must_commit_ignore_line),
            current,
            not_committed: open.git.not_committed(),
            root: Some(open.session.root().clone()),
            work: open.git.work(),
            init_trouble: init_trouble.flatten(),
            switch_trouble: open.git.switch_trouble.clone(),
        };
        let now: Timestamp = self.backend.clock.now();
        let git = self.shell.read(cx).git.clone();
        git.update(cx, |git, cx| git.set_branches(model.clone(), now, cx));
        let screen = self.shell.read(cx).branches.clone();
        screen.update(cx, |screen, cx| {
            screen.now = now;
            screen.set(model, cx);
        });
    }
}
