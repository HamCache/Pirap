use std::collections::HashSet;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::base::{ElementExt as _, TestSupportExt as _};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, BoxShadow, ClipboardItem, Context, Div, Entity, FontWeight, Hsla,
    PathBuilder, Pixels, Point, Rgba, Role, SharedString, Subscription, UniformListScrollHandle,
    Window, black, canvas, div, fill, point, px, relative, size, uniform_list,
};
use pirap_domain::graph::GraphRow;
use pirap_domain::{BranchKey, BranchName, CommitId, CommitInfo, RefLabel, Timestamp};

use crate::icons::Icon;
use crate::model::{BranchModel, BranchRow, Command, GitView, Outbox, git_command};
use crate::parts::{Button, Field, Notice, PopupSide, Press, code, popup, rich, words};
use crate::text::{Language, Moment, Msg, digits, language};
use crate::theme::{Tokens, tokens};

const WIDTH: f32 = 820.;
const HEIGHT: f32 = 452.;
const LIST_WIDTH: f32 = 236.;
const ROW: f32 = 36.;
const FIRST_LANE: f32 = 16.;
const LANE_GAP: f32 = 17.;
const LANES_SHOWN: usize = 8;
const FAINT: f32 = 0.22;

pub struct BranchPanel {
    pub model: BranchModel,
    pub now: Timestamp,
    outbox: Outbox,
    is_open: bool,
    picked: Option<BranchName>,
    search: Entity<InputState>,
    trigger: gpui_kit::FocusHandle,
    place: Bounds<Pixels>,
    scroll: UniformListScrollHandle,
    drawn: Option<Drawn>,
    has_copied: bool,
    placeholder_in: Option<&'static Language>,
    _typing: Subscription,
}

impl BranchPanel {
    pub fn new(outbox: Outbox, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx));
        let typing = cx.subscribe(&search, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        Self {
            model: BranchModel::default(),
            now: Timestamp::from_millis(0),
            outbox,
            is_open: false,
            picked: None,
            search,
            trigger: cx.focus_handle(),
            place: Bounds::default(),
            scroll: UniformListScrollHandle::new(),
            drawn: None,
            has_copied: false,
            placeholder_in: None,
            _typing: typing,
        }
    }

    #[cfg(feature = "perf")]
    pub fn list(&self) -> UniformListScrollHandle {
        self.scroll.clone()
    }

    pub fn set(&mut self, model: BranchModel, cx: &mut Context<Self>) {
        if self.model.current != model.current {
            self.picked = None;
            self.has_copied = false;
        }
        self.model = model;
        self.drawn = None;
        cx.notify();
    }

    pub fn pick(&mut self, name: BranchName, cx: &mut Context<Self>) {
        self.picked = Some(name);
        self.has_copied = false;
        cx.notify();
    }

    pub fn is_open(&self) -> bool {
        self.is_open
    }

    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.is_open = true;
        self.has_copied = false;
        self.outbox.send(Command::LoadBranches, cx);
        self.search.update(cx, |search, cx| {
            search.set_value("", window, cx);
            search.focus(window, cx);
        });
        cx.notify();
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_open {
            self.is_open = false;
            self.trigger.focus(window, cx);
            cx.notify();
        }
    }

    fn shown(&self) -> Option<BranchName> {
        self.picked.clone().or_else(|| match &self.model.current {
            BranchKey::Named(name) => Some(name.clone()),
            BranchKey::Detached(_) | BranchKey::NoGit => None,
        })
    }

    fn is_current(&self, name: &BranchName) -> bool {
        self.model.current == BranchKey::Named(name.clone())
    }

    fn title(&self, cx: &App) -> SharedString {
        match &self.model.current {
            BranchKey::Named(name) => name.to_string().into(),
            BranchKey::Detached(commit) => Msg::BranchDetached {
                commit: commit.short().to_owned(),
            }
            .text(cx),
            BranchKey::NoGit => Msg::TopNoGit.text(cx),
        }
    }

    fn branch_list(&self, branches: &[BranchRow], cx: &mut Context<Self>) -> AnyElement {
        let tokens = tokens(cx);
        let wanted = self.search.read(cx).value().to_lowercase();
        let mut rows: Vec<BranchRow> = branches
            .iter()
            .filter(|row| row.name.to_string().to_lowercase().contains(&wanted))
            .cloned()
            .collect();
        rows.sort_by_key(|row| !self.is_current(&row.name));
        if rows.is_empty() {
            return words(Msg::BranchNone.text(cx))
                .px(px(8.))
                .text_color(tokens.muted)
                .into_any_element();
        }
        let panel = cx.entity();
        let list = uniform_list("branches", rows.len(), move |range: Range<usize>, _, cx| {
            panel.update(cx, |panel, cx| {
                range
                    .map(|index| panel.branch_row(index, &rows[index], cx))
                    .collect::<Vec<_>>()
            })
        })
        .size_full();
        div()
            .id("branch-list")
            .role(Role::List)
            .aria_label(Msg::BranchList.text(cx))
            .flex_1()
            .min_h_0()
            .child(list)
            .into_any_element()
    }

    fn branch_row(&self, index: usize, row: &BranchRow, cx: &mut Context<Self>) -> AnyElement {
        let tokens = tokens(cx);
        let now = Moment::new(self.now, cx);
        let is_current = self.is_current(&row.name);
        let is_shown = self.shown().as_ref() == Some(&row.name);
        let drafts = match row.drafts {
            0 => Msg::BranchNoDrafts,
            drafts => Msg::BranchDrafts {
                count: digits(drafts as u64),
            },
        }
        .text(cx)
        .to_string();
        let about = match (is_current, row.tip_at) {
            (true, _) => Msg::BranchCurrentDrafts { drafts }.text(cx),
            (false, Some(at)) => Msg::BranchOtherDrafts {
                when: Moment::new(at, cx).age(&now).text(cx).to_string(),
                drafts,
            }
            .text(cx),
            (false, None) => drafts.into(),
        };
        let name = SharedString::from(row.name.to_string());
        let picked = row.name.clone();
        let item =
            Press::new(("branch", index), format!("{name}, {about}"))
                .aria_selected(is_shown)
                .ring_inside()
                .w_full()
                .justify_start()
                .items_start()
                .gap(px(6.))
                .px(px(8.))
                .py(px(7.))
                .when(is_shown, |item| item.bg(tokens.tint))
                .hover(|style| style.bg(tokens.tint))
                .on_click(cx.listener(move |panel, _, _, cx| {
                    panel.pick(picked.clone(), cx);
                }))
                .child(
                    div().w(px(18.)).flex_none().pt(px(2.)).children(
                        is_current.then(|| Icon::Check.sized(15.).text_color(tokens.accent)),
                    ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_left()
                        .child(
                            words(name)
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .when(is_shown, |name| name.text_color(tokens.accent)),
                        )
                        .child(
                            words(about)
                                .truncate()
                                .text_size(px(12.))
                                .text_color(tokens.muted),
                        ),
                );
        div().pb(px(3.)).child(item).into_any_element()
    }

    fn footer(&self, cx: &mut Context<Self>) -> Div {
        let tokens = tokens(cx);
        let other = self
            .shown()
            .filter(|shown| !self.is_current(shown))
            .map(|name| git_command("switch", name.as_ref()));
        let message = match (&other, self.has_copied, self.model.must_commit_ignore_line) {
            (None, ..) => match self.model.current {
                BranchKey::Named(_) => Msg::BranchShown,
                BranchKey::Detached(_) | BranchKey::NoGit => Msg::BranchReadOnly,
            },
            (Some(_), _, true) => Msg::BranchCommitIgnore,
            (Some(_), true, false) => Msg::BranchCommandCopied,
            (Some(_), false, false) => Msg::BranchReadOnly,
        };
        let hint = div()
            .id("branch-hint")
            .test_support()
            .role(Role::Status)
            .flex_1()
            .min_w_0()
            .text_color(tokens.muted)
            .child(rich(&message, cx));
        let editor = Button::new("open-editor", Msg::BranchOpenEditor.text(cx))
            .icon(Icon::Code)
            .on_click(cx.listener(|panel, _, _, cx| {
                panel.outbox.send(Command::OpenEditor, cx);
            }));
        let line = div().flex().items_center().gap(px(8.));
        let footer = div()
            .flex()
            .flex_col()
            .flex_none()
            .justify_center()
            .gap(px(8.))
            .min_h(px(48.))
            .pl(px(16.))
            .pr(px(12.))
            .border_t_1()
            .border_color(tokens.line);
        match other {
            Some(command) => footer
                .pt(px(10.))
                .pb(px(12.))
                .child(hint.flex_none())
                .child(line.child(self.command(command, cx)).child(editor)),
            None => footer.py(px(8.)).child(line.child(hint).child(editor)),
        }
    }

    fn command(&self, command: String, cx: &mut Context<Self>) -> Press {
        let tokens = tokens(cx);
        let label = Msg::BranchCopyCommand {
            command: command.clone(),
        };
        let (icon, ink) = if self.has_copied {
            (Icon::Check, tokens.accent)
        } else {
            (Icon::Copy, tokens.muted)
        };
        Press::new("copy-switch", label.text(cx))
            .flex_1()
            .min_w_0()
            .min_h(px(32.))
            .px(px(10.))
            .gap(px(8.))
            .border_1()
            .border_color(tokens.line)
            .bg(tokens.sunk)
            .hover(|style| style.border_color(tokens.accent))
            .child(
                code(command.clone())
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.)),
            )
            .child(icon.sized(16.).flex_none().text_color(ink))
            .on_click(cx.listener(move |panel, _, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(command.clone()));
                panel.has_copied = true;
                cx.notify();
            }))
    }

    fn draw(
        &self,
        start: Option<CommitId>,
        commits: &[Arc<CommitInfo>],
        graph: &[Arc<GraphRow>],
        branches: &[BranchRow],
    ) -> Drawn {
        let lit = Lit::from(start.as_ref(), commits, graph);
        let head = match &self.model.current {
            BranchKey::Named(name) => branches
                .iter()
                .find(|row| row.name == *name)
                .map(|row| row.tip.clone()),
            BranchKey::Detached(commit) => Some(commit.clone()),
            BranchKey::NoGit => None,
        };
        let lanes = graph
            .iter()
            .map(|row| row.width())
            .max()
            .unwrap_or(1)
            .clamp(4, LANES_SHOWN);
        let rows = Rows {
            commits: commits.into(),
            graph: graph.into(),
            lit,
            head,
            lanes,
            now: self.now,
        };
        Drawn {
            start,
            lit: rows.lit.commits.iter().filter(|lit| **lit).count(),
            rows: Rc::new(rows),
        }
    }

    fn history(
        &mut self,
        commits: &[Arc<CommitInfo>],
        graph: &[Arc<GraphRow>],
        branches: &[BranchRow],
        has_more: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let start = self.shown().map_or_else(
            || match &self.model.current {
                BranchKey::Detached(commit) => Some(commit.clone()),
                BranchKey::Named(_) | BranchKey::NoGit => None,
            },
            |name| {
                branches
                    .iter()
                    .find(|row| row.name == name)
                    .map(|row| row.tip.clone())
            },
        );
        let (rows, count) = match &self.drawn {
            Some(drawn) if drawn.start == start => (drawn.rows.clone(), drawn.lit),
            Some(_) | None => {
                let drawn = self.draw(start, commits, graph, branches);
                let kept = (drawn.rows.clone(), drawn.lit);
                self.drawn = Some(drawn);
                kept
            }
        };
        let count = digits(count as u64);
        let is_current = self.shown().is_none_or(|name| self.is_current(&name));
        let summary = match (has_more, is_current) {
            (false, false) => Msg::BranchCommits { count },
            (false, true) => Msg::BranchCommitsCurrent { count },
            (true, false) => Msg::BranchCommitsMore { count },
            (true, true) => Msg::BranchCommitsMoreCurrent { count },
        };
        let title = self
            .shown()
            .map_or_else(|| self.title(cx), |name| name.to_string().into());
        let tokens = tokens(cx);
        let outbox = self.outbox.clone();
        let total = commits.len();
        let list = uniform_list("commits", total, move |range: Range<usize>, _, cx| {
            if has_more && range.end == total {
                outbox.send(Command::LoadMoreCommits, cx);
            }
            range.map(|index| rows.row(index, cx)).collect()
        })
        .track_scroll(&self.scroll)
        .size_full();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_baseline()
                    .gap(px(10.))
                    .px(px(16.))
                    .pt(px(12.))
                    .pb(px(8.))
                    .child(words(title).font_weight(FontWeight::BOLD).truncate())
                    .child(words(summary.text(cx)).flex_none().text_color(tokens.muted)),
            )
            .child(
                div()
                    .id("git-graph")
                    .role(Role::List)
                    .aria_label(Msg::BranchGraph.text(cx))
                    .flex_1()
                    .min_h_0()
                    .border_t_1()
                    .border_color(tokens.line)
                    .child(list),
            )
            .into_any_element()
    }

    fn panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let view = std::mem::take(&mut self.model.view);
        let panel = self.panel_of(&view, window, cx);
        self.model.view = view;
        panel
    }

    fn panel_of(
        &mut self,
        view: &GitView,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tokens = tokens(cx);
        let branches = match view {
            GitView::Ready { branches, .. } => branches.as_slice(),
            GitView::Loading | GitView::NoRepository | GitView::Unreadable(_) => &[],
        };
        let main = match &view {
            GitView::Loading => {
                Notice::new(Msg::CommonLoading.text(cx), Msg::BranchReadOnly).into_any_element()
            }
            GitView::NoRepository => Notice::new(
                Msg::BranchNoRepository.text(cx),
                Msg::BranchNoRepositoryAbout,
            )
            .into_any_element(),
            GitView::Unreadable(_) => {
                Notice::new(Msg::BranchUnreadable.text(cx), Msg::BranchReadOnly)
                    .action(
                        Button::new("read-git-again", Msg::HistoryAgain.text(cx)).on_click(
                            cx.listener(|panel, _, _, cx| {
                                panel.outbox.send(Command::LoadBranches, cx);
                            }),
                        ),
                    )
                    .into_any_element()
            }
            GitView::Ready { commits, .. } if commits.is_empty() => {
                Notice::new(Msg::BranchNoCommits.text(cx), Msg::BranchReadOnly).into_any_element()
            }
            GitView::Ready {
                commits,
                graph,
                has_more,
                ..
            } => self.history(commits, graph, branches, *has_more, cx),
        };
        div()
            .id("branch-panel")
            .test_support()
            .role(Role::Dialog)
            .aria_label(Msg::BranchPanel.text(cx))
            .flex()
            .w(px(WIDTH).min(window.viewport_size().width - px(16.)))
            .h(px(HEIGHT))
            .overflow_hidden()
            .rounded(px(14.))
            .border_1()
            .border_color(tokens.line)
            .bg(tokens.popover)
            .text_color(tokens.ink)
            .shadow(vec![
                BoxShadow::new(px(0.), px(22.), black().opacity(0.35)).blur_radius(px(56.)),
            ])
            .on_key_down(
                cx.listener(|panel, event: &gpui_kit::KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape" {
                        panel.close(window, cx);
                        cx.stop_propagation();
                    }
                }),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .w(px(LIST_WIDTH))
                    .gap(px(8.))
                    .p(px(10.))
                    .border_r_1()
                    .border_color(tokens.line)
                    .bg(tokens.sunk)
                    .child(Field::new(
                        "search-branches",
                        Msg::BranchSearch.text(cx),
                        &self.search,
                    ))
                    .children(
                        matches!(view, GitView::Ready { .. })
                            .then(|| self.branch_list(branches, cx)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(main)
                    .child(self.footer(cx)),
            )
            .into_any_element()
    }
}

impl Render for BranchPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = tokens(cx);
        let title = self.title(cx);
        let spoken = language(cx);
        if self.placeholder_in != Some(spoken) {
            self.placeholder_in = Some(spoken);
            let placeholder = Msg::BranchSearch.text(cx);
            self.search.update(cx, |search, cx| {
                search.set_placeholder(placeholder, window, cx);
            });
        }
        let label = SharedString::from(format!("{}: {title}", Msg::TopBranch.text(cx)));
        let trigger = Press::new("branch", label)
            .aria_expanded(self.is_open)
            .focus(&self.trigger)
            .radius(9.)
            .min_h(px(30.))
            .px(px(11.))
            .py(px(3.))
            .gap(px(7.))
            .border_1()
            .border_color(if self.is_open {
                tokens.accent
            } else {
                tokens.line
            })
            .bg(tokens.pill)
            .hover(|style| style.border_color(tokens.accent))
            .on_click(cx.listener(|panel, _, window, cx| {
                if panel.is_open {
                    panel.close(window, cx);
                } else {
                    panel.open(window, cx);
                }
            }))
            .child(Icon::Branch.sized(16.).text_color(tokens.ink))
            .child(words(title).max_w(px(220.)).truncate())
            .child(Icon::Chevron.sized(16.).text_color(tokens.ink));
        let panel = self.is_open.then(|| {
            let content = self.panel(window, cx);
            let this = cx.entity();
            popup(self.place, PopupSide::Left, content, move |window, cx| {
                this.update(cx, |panel, cx| panel.close(window, cx));
            })
        });
        let this = cx.entity();
        div()
            .child(trigger)
            .children(panel)
            .on_prepaint(move |bounds, _, cx| {
                this.update(cx, |panel, _| panel.place = bounds);
            })
    }
}

struct Lit {
    commits: Vec<bool>,
    above: Vec<HashSet<usize>>,
    below: Vec<HashSet<usize>>,
}

impl Lit {
    fn from(
        start: Option<&CommitId>,
        commits: &[Arc<CommitInfo>],
        graph: &[Arc<GraphRow>],
    ) -> Self {
        let mut wanted: HashSet<&CommitId> = start.into_iter().collect();
        let mut lanes = HashSet::new();
        let mut lit = Self {
            commits: Vec::with_capacity(commits.len()),
            above: Vec::with_capacity(commits.len()),
            below: Vec::with_capacity(commits.len()),
        };
        for (commit, row) in commits.iter().zip(graph) {
            let is_lit = wanted.contains(&commit.id);
            lit.above.push(lanes.clone());
            lanes.remove(&row.lane);
            if is_lit {
                wanted.extend(&commit.parents);
                lanes.extend(&row.to_parents);
            }
            lit.commits.push(is_lit);
            lit.below.push(lanes.clone());
        }
        lit
    }
}

struct Drawn {
    start: Option<CommitId>,
    lit: usize,
    rows: Rc<Rows>,
}

struct Rows {
    commits: Rc<[Arc<CommitInfo>]>,
    graph: Rc<[Arc<GraphRow>]>,
    lit: Lit,
    head: Option<CommitId>,
    lanes: usize,
    now: Timestamp,
}

fn lane_color(lane: usize, tokens: &Tokens) -> Rgba {
    [tokens.accent, tokens.amber, tokens.green, tokens.violet][lane % 4]
}

impl Rows {
    fn row(&self, index: usize, cx: &App) -> AnyElement {
        let tokens = tokens(cx);
        let (commit, row) = (&self.commits[index], &self.graph[index]);
        let is_lit = self.lit.commits[index];
        let is_head = self.head.as_ref() == Some(&commit.id);
        let age = Moment::new(commit.committed_at, cx)
            .age(&Moment::new(self.now, cx))
            .text(cx);
        let names: Vec<SharedString> = commit
            .refs
            .iter()
            .filter_map(|label| match label {
                RefLabel::Head => None,
                RefLabel::Branch(name) | RefLabel::Remote(name) => Some(name.to_string().into()),
                RefLabel::Tag(name) => Some(name.clone().into()),
            })
            .collect();
        let label = format!(
            "{} {} {} {age}",
            names.join(", "),
            commit.summary,
            commit.id.short()
        );
        let color = lane_color(row.lane, tokens);
        let left = FIRST_LANE + LANE_GAP * self.lanes as f32;
        div()
            .id(("commit", index))
            .role(Role::ListItem)
            .aria_label(SharedString::from(label.trim().to_owned()))
            .relative()
            .flex()
            .items_center()
            .gap(px(8.))
            .w_full()
            .h(px(ROW))
            .pl(px(left))
            .pr(px(16.))
            .hover(|style| style.bg(tokens.sunk))
            .when(!is_lit, |line| line.text_color(tokens.muted))
            .child(self.drawing(index, is_head, tokens))
            .children(names.into_iter().take(3).map(|name| {
                words(name)
                    .flex_none()
                    .max_w(px(150.))
                    .truncate()
                    .px(px(8.))
                    .py(px(1.))
                    .rounded_full()
                    .border(px(1.5))
                    .border_color(color)
                    .text_color(color)
                    .text_size(px(11.5))
                    .font_weight(FontWeight::SEMIBOLD)
            }))
            .child(words(commit.summary.clone()).flex_1().min_w_0().truncate())
            .child(
                code(commit.id.short().to_owned())
                    .flex_none()
                    .text_size(px(12.))
                    .text_color(tokens.muted),
            )
            .child(
                words(age)
                    .flex_none()
                    .min_w(px(78.))
                    .text_right()
                    .text_size(px(12.))
                    .line_height(relative(1.5))
                    .text_color(tokens.muted),
            )
            .into_any_element()
    }

    fn drawing(&self, index: usize, is_head: bool, tokens: &'static Tokens) -> impl IntoElement {
        let row = self.graph[index].clone();
        let (above, below) = (self.lit.above[index].clone(), self.lit.below[index].clone());
        let is_lit = self.lit.commits[index];
        let most = self.lanes;
        canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                let ink = |lane: usize, is_lit: bool| -> Hsla {
                    let color = Hsla::from(lane_color(lane, tokens));
                    if is_lit { color } else { color.opacity(FAINT) }
                };
                let x = |lane: usize| {
                    bounds.left() + px(FIRST_LANE + LANE_GAP * lane.min(most - 1) as f32)
                };
                let middle = bounds.top() + px(ROW / 2.);
                for &lane in &row.passing {
                    let color = ink(lane, above.contains(&lane));
                    line(x(lane), bounds.top(), bounds.bottom(), color, window);
                }
                if row.has_line_above {
                    let color = ink(row.lane, above.contains(&row.lane));
                    line(x(row.lane), bounds.top(), middle, color, window);
                }
                for &lane in &row.to_parents {
                    let color = ink(row.lane.max(lane), is_lit && below.contains(&lane));
                    let from = point(x(row.lane), middle);
                    let to = point(x(lane), bounds.bottom());
                    curve(from, to, color, window);
                }
                let center = point(x(row.lane), middle);
                let radius = if is_head { 7. } else { 5.5 };
                dot(center, radius + 1., tokens.popover.into(), window);
                let color = if is_lit {
                    lane_color(row.lane, tokens)
                } else {
                    tokens.muted
                };
                dot(center, radius - 1., color.into(), window);
            },
        )
        .absolute()
        .inset_0()
    }
}

fn line(x: Pixels, top: Pixels, bottom: Pixels, color: Hsla, window: &mut Window) {
    let bounds = Bounds::new(point(x - px(1.), top), size(px(2.), bottom - top));
    window.paint_quad(fill(bounds, color));
}

fn curve(from: Point<Pixels>, to: Point<Pixels>, color: Hsla, window: &mut Window) {
    if from.x == to.x {
        line(from.x, from.y, to.y, color, window);
        return;
    }
    let mut path = PathBuilder::stroke(px(2.));
    let half = (to.y - from.y) * 0.5;
    path.move_to(from);
    path.cubic_bezier_to(to, point(from.x, from.y + half), point(to.x, to.y - half));
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

fn dot(center: Point<Pixels>, radius: f32, color: Hsla, window: &mut Window) {
    let corner = point(center.x - px(radius), center.y - px(radius));
    let bounds = Bounds::new(corner, size(px(radius * 2.), px(radius * 2.)));
    window.paint_quad(fill(bounds, color).corner_radii(px(radius)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_can_be_pasted_as_it_is() {
        for (name, word) in [
            ("feat/checkout", "feat/checkout"),
            ("งาน/ใหม่", "'งาน/ใหม่'"),
            ("a b", "'a b'"),
            ("it's", r"'it'\''s'"),
            ("x;rm", "'x;rm'"),
        ] {
            assert_eq!(git_command("switch", name), format!("git switch {word}"));
        }
    }
}
