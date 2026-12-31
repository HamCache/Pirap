use std::ops::Range;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, FontWeight, Role, Window, div, px, uniform_list};
use pirap_components::{Button, Named as _, Notice, Press, SideRow, heading, words};
use pirap_domain::{BranchKey, BranchName, CommitId};
use pirap_text::{Msg, digits};
use pirap_themes::tokens;

use super::{GitScreen, GitTab};
use crate::screens::branch_name;
use crate::screens::branches::commits_line;
use crate::screens::branches::model::{BranchRow, GitView, head_of, tip_of};
use crate::shared::Command;
use crate::shared::graph::{Drawn, Graph, GraphPlace, ROW, unfinished_dot};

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

    pub(super) fn branch_list(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let GitView::Ready { branches, .. } = &self.branches.view else {
            return div().into_any_element();
        };
        let mut names: Vec<BranchName> = branches.iter().map(|row| row.name.clone()).collect();
        names.sort_by_key(|name| BranchKey::Named(name.clone()) != self.branches.current);
        self.branch_reach
            .follow(names.len(), &self.branch_scroll, window, cx);
        let reach = self.branch_reach.clone();
        let screen = cx.entity();
        let list = uniform_list(
            "graph-branches",
            names.len(),
            move |range: Range<usize>, _, cx| {
                reach.rows(range, cx, |index, cx| {
                    let row = screen.update(cx, |screen, cx| {
                        let name = names[index].clone();
                        let is_shown = screen.shown_branch().as_ref() == Some(&name);
                        let pick = cx.listener(move |screen: &mut Self, _, _, cx| {
                            screen.picked = Some(name.clone());
                            cx.notify();
                        });
                        let name = names[index].to_string();
                        SideRow::new(("graph-branch", index), name, is_shown, pick)
                    });
                    Some(div().h(px(BRANCH_ROW)).child(row).into_any_element())
                })
            },
        )
        .track_scroll(&self.branch_scroll)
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

    pub(super) fn graph(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let view = std::mem::take(&mut self.branches.view);
        let graph = self.graph_of(&view, window, cx);
        self.branches.view = view;
        graph
    }

    fn graph_of(&mut self, view: &GitView, window: &Window, cx: &mut Context<Self>) -> AnyElement {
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
        let has_stub = has_work && is_current;
        let known = self.drawn.take();
        let (_, drawn) = known
            .filter(|(with_stub, drawn)| *with_stub == has_stub && drawn.start == start)
            .unwrap_or_else(|| {
                let graph = Graph {
                    place: GraphPlace::Screen,
                    commits,
                    rows,
                    head: head_of(&self.branches.current, branches),
                    now: self.now,
                };
                let drawn = if has_stub {
                    Drawn::above_the_head(start.clone(), graph)
                } else {
                    Drawn::new(start.clone(), graph)
                };
                (has_stub, drawn)
            });
        let (rows, lit) = (drawn.rows.clone(), drawn.lit);
        self.drawn = Some((has_stub, drawn));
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
        let frame = div()
            .id("git-screen-graph")
            .role(Role::List)
            .named(Msg::BranchGraph.text(cx))
            .flex_1()
            .min_h_0();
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
            .child(self.graph_keys.around(
                frame,
                &self.graph_scroll,
                list.into_any_element(),
                window,
                cx,
            ))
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

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;
    use pirap_domain::{FilesLayout, Theme};

    use super::*;
    use crate::dev::states::branch_name;
    use crate::screens::branches::states::git;
    use crate::screens::git::model::{ChangeKind, ChangedFile, ChangedFiles, FilePath};
    use crate::shared::Outbox;
    use crate::window::prepare;
    use pirap_themes::{Scheme, wear};

    #[gpui_kit::test]
    fn the_line_to_the_work_is_drawn_only_on_the_current_branch(cx: &mut TestAppContext) {
        cx.update(|cx| {
            prepare(cx);
            wear(Scheme::Light, Theme::Light, cx);
        });
        let cx = cx.add_empty_window();
        cx.update(|window, cx| {
            let outbox = Outbox::new(cx);
            let screen = cx.new(|cx| GitScreen::new(outbox, FilesLayout::List, window, cx));
            screen.update(cx, |screen, cx| {
                screen.branches = git();
                if let GitView::Ready { branches, .. } = &mut screen.branches.view {
                    let tip = branches[0].tip.clone();
                    branches.iter_mut().for_each(|row| row.tip = tip.clone());
                }
                let changed = ChangedFile {
                    path: FilePath::new("pirap/a.yaml"),
                    kind: ChangeKind::Modified,
                    renamed_from: None,
                };
                screen.model.files = ChangedFiles::new(Vec::new(), vec![changed]);
                let mut has_a_line = |picked: Option<&str>| {
                    screen.picked = picked.map(branch_name);
                    let _ = screen.graph(window, cx);
                    let drawn = screen.drawn.as_ref();
                    drawn.is_some_and(|(_, drawn)| drawn.rows.leads_to_the_work())
                };
                assert!(has_a_line(None));
                assert!(!has_a_line(Some("main")));
                assert!(has_a_line(Some("feat/checkout")));
            });
        });
    }
}
