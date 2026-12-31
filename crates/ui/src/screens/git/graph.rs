use std::ops::Range;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, FontWeight, Role, div, px, uniform_list};
use pirap_domain::{BranchKey, BranchName, CommitId};

use super::{GitScreen, GitTab};
use crate::model::{BranchRow, Command, GitView, head_of, tip_of};
use crate::parts::{Button, Named as _, Notice, Press, SideRow, heading, words};
use crate::screens::branch_name;
use crate::screens::branches::commits_line;
use crate::screens::graph::{Drawn, Graph, GraphPlace, ROW, unfinished_dot};
use crate::text::{Msg, digits};
use crate::theme::tokens;

const BRANCH_ROW: f32 = 30.;

impl GitScreen {
    fn shown_branch(&self) -> Option<BranchName> {
        self.picked
            .clone()
            .or_else(|| match &self.branches.current {
                BranchKey::Named(name) => Some(name.clone()),
                BranchKey::Detached(_) | BranchKey::NoGit => None,
            })
    }

    fn shows_the_current_branch(&self) -> bool {
        let shown = self.shown_branch().map(BranchKey::Named);
        shown.is_none_or(|shown| shown == self.branches.current)
    }

    fn start_of_the_graph(&self, branches: &[BranchRow]) -> Option<CommitId> {
        match self.shown_branch() {
            Some(name) => tip_of(&name, branches),
            None => head_of(&self.branches.current, branches),
        }
    }

    pub(super) fn branch_list(&self, cx: &mut Context<Self>) -> AnyElement {
        let GitView::Ready { branches, .. } = &self.branches.view else {
            return div().into_any_element();
        };
        let mut names: Vec<BranchName> = branches.iter().map(|row| row.name.clone()).collect();
        names.sort_by_key(|name| BranchKey::Named(name.clone()) != self.branches.current);
        let screen = cx.entity();
        let list = uniform_list(
            "graph-branches",
            names.len(),
            move |range: Range<usize>, _, cx| {
                screen.update(cx, |screen, cx| {
                    let shown = screen.shown_branch();
                    range
                        .map(|index| {
                            let name = names[index].clone();
                            let is_shown = shown.as_ref() == Some(&name);
                            let pick = cx.listener(move |screen: &mut Self, _, _, cx| {
                                screen.picked = Some(name.clone());
                                cx.notify();
                            });
                            let name = names[index].to_string();
                            let row = SideRow::new(("graph-branch", index), name, is_shown, pick);
                            div().h(px(BRANCH_ROW)).child(row)
                        })
                        .collect::<Vec<_>>()
                })
            },
        )
        .flex_1()
        .min_h_0();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(heading(Msg::BranchList.text(cx), false, cx))
            .child(list)
            .into_any_element()
    }

    pub(super) fn graph(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let view = std::mem::take(&mut self.branches.view);
        let graph = self.graph_of(&view, cx);
        self.branches.view = view;
        graph
    }

    fn graph_of(&mut self, view: &GitView, cx: &mut Context<Self>) -> AnyElement {
        let (branches, commits, rows, has_more) = match view {
            GitView::Loading => return div().flex_1().into_any_element(),
            GitView::NoRepository => return self.without_a_repository(cx),
            GitView::Unreadable(_) => {
                return Notice::new(Msg::BranchUnreadable.text(cx), Msg::BranchFollows)
                    .action(
                        Button::new("read-graph-again", Msg::HistoryAgain.text(cx)).on_click(
                            cx.listener(|screen, _, _, cx| {
                                screen.outbox.send(Command::LoadBranches, cx);
                            }),
                        ),
                    )
                    .into_any_element();
            }
            GitView::Ready {
                branches,
                commits,
                graph,
                has_more,
            } => (branches, commits, graph, *has_more),
        };
        let tokens = tokens(cx);
        let start = self.start_of_the_graph(branches);
        let is_current = self.shows_the_current_branch();
        let not_committed = self.model.files.count();
        let has_work = not_committed > 0;
        let known = self.drawn.take();
        let (_, drawn) = known
            .filter(|(with_work, drawn)| *with_work == has_work && drawn.start == start)
            .unwrap_or_else(|| {
                let graph = Graph {
                    place: GraphPlace::Screen,
                    commits,
                    rows,
                    head: head_of(&self.branches.current, branches),
                    now: self.now,
                };
                let drawn = if has_work {
                    Drawn::above_the_head(start.clone(), graph)
                } else {
                    Drawn::new(start.clone(), graph)
                };
                (has_work, drawn)
            });
        let (rows, lit) = (drawn.rows.clone(), drawn.lit);
        self.drawn = Some((has_work, drawn));
        let title = match self.shown_branch() {
            Some(name) => name.to_string().into(),
            None => branch_name(&self.branches.current, cx),
        };
        let summary = commits_line(lit, has_more, is_current);
        let screen = cx.entity();
        let (above, total) = (usize::from(has_work), commits.len());
        let list = uniform_list(
            "graph-commits",
            total + above,
            move |range: Range<usize>, _, cx| {
                if has_more && range.end == total + above {
                    let outbox = screen.read(cx).outbox.clone();
                    outbox.send(Command::LoadMoreCommits, cx);
                }
                range
                    .map(|index| match index.checked_sub(above) {
                        Some(index) => rows.row(index, cx),
                        None => screen.update(cx, |_, cx| {
                            Self::not_committed(not_committed, rows.left(), is_current, cx)
                        }),
                    })
                    .collect()
            },
        )
        .track_scroll(&self.graph_scroll)
        .size_full()
        .py(px(6.));
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(10.))
                    .px(px(16.))
                    .py(px(12.))
                    .border_b_1()
                    .border_color(tokens.line)
                    .child(
                        words(title)
                            .min_w_0()
                            .truncate()
                            .text_size(px(15.))
                            .font_weight(FontWeight::BOLD),
                    )
                    .child(words(summary.text(cx)).flex_none().text_color(tokens.muted)),
            )
            .child(
                div()
                    .id("git-screen-graph")
                    .test_support()
                    .role(Role::List)
                    .named(Msg::BranchGraph.text(cx))
                    .flex_1()
                    .min_h_0()
                    .child(list),
            )
            .into_any_element()
    }

    fn not_committed(
        count: usize,
        left: f32,
        is_current: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tokens = tokens(cx);
        let text = Msg::GitNotCommitted {
            count: digits(count as u64),
        };
        let text = text.text(cx);
        div()
            .relative()
            .flex()
            .w_full()
            .h(px(ROW))
            .pl(px(left))
            .pr(px(16.))
            .hover(|style| style.bg(tokens.sunk))
            .children(is_current.then(|| unfinished_dot(tokens)))
            .child(
                Press::new("not-committed", text.clone())
                    .radius(7.)
                    .ring_inside()
                    .flex_1()
                    .min_w_0()
                    .h(px(ROW))
                    .justify_start()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tokens.accent)
                    .on_click(cx.listener(|screen, _, _, cx| {
                        screen.show_tab(GitTab::Changes, cx);
                    }))
                    .child(words(text).truncate()),
            )
            .into_any_element()
    }
}
