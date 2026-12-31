pub(crate) mod desk;
pub mod model;
#[cfg(any(feature = "dev", debug_assertions))]
pub mod states;

use std::ops::Range;
use std::sync::Arc;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Div, Entity, FontWeight, Role, ScrollStrategy, SharedString,
    Subscription, UniformListScrollHandle, Window, div, px, uniform_list,
};
use pirap_components::{
    Button, Field, IconButton, KeyScroll, ModalFocus, ModalFrame, ModalKind, Named as _, Notice,
    Press, Reach, rich, tip, words,
};
use pirap_domain::graph::GraphRow;
use pirap_domain::{BranchKey, BranchName, CommitInfo, Timestamp};
use pirap_icons::Icon;
use pirap_text::{Language, Moment, Msg, digits, language};
use pirap_themes::tokens;

use crate::screens::branches::model::{BranchModel, BranchRow, GitView, head_of, tip_of};
use crate::screens::git::model::GitWork;
use crate::screens::git::{no_repository, problem_band};
use crate::shared::graph::{Drawn, Graph, GraphPlace, ROW};
use crate::shared::{Command, Outbox};
use crate::shell::footer_button;

const WIDTH: f32 = 820.;
const HEIGHT: f32 = 452.;
const LIST_WIDTH: f32 = 236.;
const BUTTON_WIDTH: f32 = 280.;
const INNER_RADIUS: f32 = 13.;

pub struct BranchPanel {
    pub model: BranchModel,
    pub now: Timestamp,
    outbox: Outbox,
    focus: Option<ModalFocus>,
    picked: Option<BranchName>,
    search: Entity<InputState>,
    trigger: gpui_kit::FocusHandle,
    scroll: UniformListScrollHandle,
    graph_keys: KeyScroll,
    branch_scroll: UniformListScrollHandle,
    reach: Reach,
    drawn: Option<Drawn>,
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
            focus: None,
            picked: None,
            search,
            trigger: cx.focus_handle(),
            scroll: UniformListScrollHandle::new(),
            graph_keys: KeyScroll::new(ROW, cx),
            branch_scroll: UniformListScrollHandle::new(),
            reach: Reach::default(),
            drawn: None,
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
        }
        self.model = model;
        self.drawn = None;
        cx.notify();
    }

    pub fn pick(&mut self, name: BranchName, cx: &mut Context<Self>) {
        if self.shown().as_ref() != Some(&name) {
            self.leave_the_trouble(cx);
        }
        self.picked = Some(name);
        cx.notify();
    }

    pub fn is_open(&self) -> bool {
        self.focus.is_some()
    }

    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.trigger.focus(window, cx);
        self.focus = Some(ModalFocus::open(window, cx));
        self.branch_scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.outbox.send(Command::LoadBranches, cx);
        self.search.update(cx, |search, cx| {
            search.set_value("", window, cx);
            search.focus(window, cx);
        });
        cx.notify();
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(focus) = self.focus.take() {
            self.leave_the_trouble(cx);
            focus.close(window, cx);
            cx.notify();
        }
    }

    pub fn leave(&mut self, cx: &mut Context<Self>) {
        if self.focus.take().is_some() {
            self.leave_the_trouble(cx);
            cx.notify();
        }
    }

    pub fn focus_the_search(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.search
            .update(cx, |search, cx| search.focus(window, cx));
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

    fn branch_list(
        &self,
        branches: &[BranchRow],
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tokens = tokens(cx);
        let wanted = self.search.read(cx).value().to_lowercase();
        let mut rows: Vec<BranchRow> = branches
            .iter()
            .filter(|row| row.name.to_string().to_lowercase().contains(&wanted))
            .cloned()
            .collect();
        rows.sort_by_key(|row| !self.is_current(&row.name));
        if rows.is_empty() && wanted.is_empty() {
            return div().into_any_element();
        }
        if rows.is_empty() {
            return words(Msg::BranchNone.text(cx))
                .px(px(8.))
                .text_color(tokens.muted)
                .into_any_element();
        }
        self.reach
            .follow(rows.len(), &self.branch_scroll, window, cx);
        let (panel, reach) = (cx.entity(), self.reach.clone());
        let list = uniform_list("branches", rows.len(), move |range: Range<usize>, _, cx| {
            reach.rows(range, cx, |index, cx| {
                let row = |panel: &mut Self, cx: &mut Context<Self>| {
                    panel.branch_row(index, &rows[index], cx)
                };
                Some(panel.update(cx, row))
            })
        })
        .track_scroll(&self.branch_scroll)
        .size_full();
        div()
            .id("branch-list")
            .role(Role::List)
            .named(Msg::BranchList.text(cx))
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
        let other = self.shown().filter(|shown| !self.is_current(shown));
        let has_a_long_hint = other.is_some() && self.model.must_commit_ignore_line;
        let message = match (&other, &self.model.current) {
            (Some(_), _) if has_a_long_hint => Msg::BranchCommitIgnore,
            (Some(_), _) => Msg::BranchSwitchesAll,
            (None, BranchKey::Named(_)) => Msg::BranchShown,
            (None, BranchKey::Detached(_) | BranchKey::NoGit) => Msg::BranchFollows,
        };
        let hint = div()
            .id("branch-hint")
            .test_support()
            .role(Role::Status)
            .min_w_0()
            .text_color(tokens.muted)
            .child(rich(&message, cx));
        let editor = Button::new("open-editor", Msg::BranchOpenEditor.text(cx))
            .icon(Icon::Code)
            .on_click(cx.listener(|panel, _, _, cx| {
                panel.outbox.send(Command::OpenEditor, cx);
            }));
        let switch = other.and_then(|branch| self.switch_button(branch, cx));
        let is_slow = switch.is_some() && self.is_switching_slowly();
        let stop = is_slow.then(|| {
            Button::new("stop-switch", Msg::GitStop.text(cx)).on_click(cx.listener(
                |panel, _, _, cx| {
                    panel.outbox.send(Command::StopGit, cx);
                },
            ))
        });
        let line = div().flex().items_center().gap(px(8.));
        let footer = div()
            .flex()
            .flex_col()
            .flex_none()
            .justify_center()
            .gap(px(8.))
            .min_h(px(48.))
            .py(px(8.))
            .pl(px(16.))
            .pr(px(12.))
            .border_t_1()
            .border_color(tokens.line);
        if has_a_long_hint {
            let buttons = line
                .child(div().flex_1())
                .child(editor)
                .children(stop)
                .children(switch);
            footer.child(hint).child(buttons)
        } else {
            let line = line.child(hint.flex_1()).child(editor);
            footer.child(line.children(stop).children(switch))
        }
    }

    fn is_switching_slowly(&self) -> bool {
        self.model.work == Some(GitWork::Switching { is_slow: true })
    }

    fn switch_button(&self, branch: BranchName, cx: &mut Context<Self>) -> Option<Button> {
        let root = self.model.root.clone()?;
        let is_slow = self.is_switching_slowly();
        let label = if is_slow {
            Msg::BranchSwitching
        } else {
            Msg::BranchSwitch
        };
        let switch = Button::new("switch-branch", label.text(cx))
            .primary()
            .working(is_slow)
            .on_click(cx.listener(move |panel, _, _, cx| {
                let (root, branch) = (root.clone(), branch.clone());
                panel
                    .outbox
                    .send(Command::SwitchBranch { root, branch }, cx);
            }));
        Some(switch)
    }

    fn trouble(&self, cx: &App) -> Option<AnyElement> {
        let band = if let Some(problem) = &self.model.init_trouble {
            problem_band("init-problem", problem, cx)
        } else {
            let trouble = self.model.switch_trouble.as_ref()?;
            let is_shown = self.shown().as_ref() == Some(&trouble.branch);
            is_shown.then(|| problem_band("switch-problem", &trouble.problem, cx))?
        };
        let trouble = div()
            .id("branch-trouble")
            .min_h_0()
            .overflow_y_scroll()
            .child(band);
        Some(trouble.into_any_element())
    }

    fn leave_the_trouble(&self, cx: &mut Context<Self>) {
        if self.model.switch_trouble.is_some() {
            self.outbox.send(Command::LeaveSwitchTrouble, cx);
        }
    }

    fn not_committed(&self, cx: &mut Context<Self>) -> Option<Div> {
        let tokens = tokens(cx);
        let count = Some(self.model.not_committed).filter(|count| *count > 0)?;
        let text = Msg::GitNotCommitted {
            count: digits(count as u64),
        };
        let open = Press::new("open-git", Msg::GitOpen.text(cx))
            .radius(4.)
            .flex_none()
            .text_color(tokens.accent)
            .font_weight(FontWeight::SEMIBOLD)
            .child(words(Msg::GitOpen.text(cx)))
            .on_click(cx.listener(|panel, _, window, cx| {
                panel.close(window, cx);
                panel.outbox.send(Command::OpenChanges, cx);
            }));
        let line = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .px(px(16.))
            .py(px(8.))
            .border_t_1()
            .border_color(tokens.line)
            .bg(tokens.sunk)
            .child(words(text.text(cx)).flex_1().min_w_0().truncate())
            .child(open);
        Some(line)
    }

    fn header(&self, summary: Option<Msg>, cx: &mut Context<Self>) -> Div {
        let title = self
            .shown()
            .map_or_else(|| self.title(cx), |name| name.to_string().into());
        let close = IconButton::new("close-branches", Icon::Close, Msg::BranchClose.text(cx))
            .on_click(cx.listener(|panel, _, window, cx| panel.close(window, cx)));
        let muted = tokens(cx).muted;
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .pl(px(16.))
            .pr(px(10.))
            .py(px(6.))
            .child(
                words(title)
                    .min_w_0()
                    .font_weight(FontWeight::BOLD)
                    .truncate(),
            )
            .children(summary.map(|summary| words(summary.text(cx)).flex_none().text_color(muted)))
            .child(div().flex_1())
            .child(close)
    }

    fn history(
        &mut self,
        commits: &[Arc<CommitInfo>],
        graph: &[Arc<GraphRow>],
        branches: &[BranchRow],
        has_more: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let start = self.shown().map_or_else(
            || match &self.model.current {
                BranchKey::Detached(commit) => Some(commit.clone()),
                BranchKey::Named(_) | BranchKey::NoGit => None,
            },
            |name| tip_of(&name, branches),
        );
        let (rows, count) = match &self.drawn {
            Some(drawn) if drawn.start == start => (drawn.rows.clone(), drawn.lit),
            Some(_) | None => {
                let graph = Graph {
                    place: GraphPlace::Panel,
                    commits,
                    rows: graph,
                    head: head_of(&self.model.current, branches),
                    now: self.now,
                };
                let drawn = Drawn::new(start, graph);
                let kept = (drawn.rows.clone(), drawn.lit);
                self.drawn = Some(drawn);
                kept
            }
        };
        let is_current = self.shown().is_none_or(|name| self.is_current(&name));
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
        let frame = div()
            .id("git-graph")
            .role(Role::List)
            .named(Msg::BranchGraph.text(cx))
            .flex_1()
            .min_h_0()
            .border_t_1()
            .border_color(tokens.line);
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(self.header(Some(commits_line(count, has_more, is_current)), cx))
            .children(self.not_committed(cx))
            .child(
                self.graph_keys
                    .around(frame, &self.scroll, list.into_any_element(), window, cx),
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
        let has_commits = matches!(view, GitView::Ready { commits, .. } if !commits.is_empty());
        let main = match &view {
            GitView::Loading => {
                Notice::new(Msg::CommonLoading.text(cx), Msg::BranchFollows).into_any_element()
            }
            GitView::NoRepository => {
                no_repository(self.model.root.as_ref(), self.model.work, &self.outbox, cx)
            }
            GitView::Unreadable(_) => {
                Notice::new(Msg::BranchUnreadable.text(cx), Msg::BranchFollows)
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
                let notice = Notice::new(Msg::BranchNoCommits.text(cx), Msg::BranchFollows);
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(notice)
                    .into_any_element()
            }
            GitView::Ready {
                commits,
                graph,
                has_more,
                ..
            } => self.history(commits, graph, branches, *has_more, window, cx),
        };
        div()
            .id("branch-panel")
            .test_support()
            .flex()
            .size_full()
            .overflow_hidden()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .w(px(LIST_WIDTH))
                    .gap(px(8.))
                    .p(px(10.))
                    .rounded_l(px(INNER_RADIUS))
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
                            .then(|| self.branch_list(branches, window, cx)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .children((!has_commits).then(|| self.header(None, cx)))
                    .child(main)
                    .children(self.trouble(cx))
                    .child(self.footer(cx)),
            )
            .into_any_element()
    }
}

pub(super) fn commits_line(count: usize, has_more: bool, is_current: bool) -> Msg {
    let count = digits(count as u64);
    match (has_more, is_current) {
        (false, false) => Msg::BranchCommits { count },
        (false, true) => Msg::BranchCommitsCurrent { count },
        (true, false) => Msg::BranchCommitsMore { count },
        (true, true) => Msg::BranchCommitsMoreCurrent { count },
    }
}

impl Render for BranchPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let spoken = language(cx);
        if self.placeholder_in != Some(spoken) {
            self.placeholder_in = Some(spoken);
            let placeholder = Msg::BranchSearch.text(cx);
            self.search.update(cx, |search, cx| {
                search.set_placeholder(placeholder, window, cx);
            });
        }
        let title = self.title(cx);
        let label = SharedString::from(format!("{}: {title}", Msg::TopBranch.text(cx)));
        let name = Msg::BranchPanel.text(cx);
        let trigger = footer_button("branch", label, cx)
            .aria_expanded(self.is_open())
            .focus(&self.trigger)
            .max_w(px(BUTTON_WIDTH))
            .tooltip(tip(name.clone()))
            .on_click(cx.listener(|panel, _, window, cx| panel.open(window, cx)))
            .child(Icon::Branch.sized(15.).text_color(tokens(cx).ink))
            .child(words(title).min_w_0().truncate());
        let frame = self
            .focus
            .as_ref()
            .map(|focus| ModalFrame::new("branches-window", name, ModalKind::Form, focus));
        let window = frame.map(|frame| {
            frame
                .w(px(WIDTH))
                .h(px(HEIGHT))
                .child(self.panel(window, cx))
        });
        div().min_w_0().child(trigger).children(window)
    }
}
