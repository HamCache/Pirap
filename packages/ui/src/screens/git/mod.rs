mod commit;
pub(crate) mod desk;
mod diff;
mod files;
mod graph;
pub mod model;
#[cfg(any(feature = "dev", debug_assertions))]
pub mod states;

use std::collections::HashMap;

use gpui_kit::component::input::{InputEvent, TextareaState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Entity, Focusable as _, Subscription, UniformListScrollHandle,
    Window, div, px,
};
use pirap_components::{
    Button, EnterKey, KeyScroll, Notice, Press, Reach, Switch, SwitchChoice, tip, words,
};
use pirap_domain::{BranchName, FilesLayout, Timestamp, WorkspaceRoot};
use pirap_icons::Icon;
use pirap_text::{Language, Msg, digits, language};
use pirap_themes::tokens;

use crate::actions::CommitChanges;
use crate::screens::branches::model::BranchModel;
use crate::screens::git::model::{ChangesView, Diff, GitModel, GitPlace, GitWork};
use crate::shared::graph::{Drawn, ROW};
use crate::shared::{Command, Outbox, home_path};
pub(super) use commit::problem_band;
pub(crate) use commit::{line_of_the_message, place_line};
use files::FileList;

pub const GIT_CONTEXT: &str = "PirapGit";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GitTab {
    #[default]
    Changes,
    Graph,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Missing {
    Message,
    StagedFile,
}

pub struct GitScreen {
    pub model: GitModel,
    pub now: Timestamp,
    branches: BranchModel,
    outbox: Outbox,
    files: Entity<FileList>,
    tab: GitTab,
    picked: Option<BranchName>,
    drawn: Option<(bool, Drawn)>,
    message: Entity<TextareaState>,
    kept_messages: HashMap<GitPlace, String>,
    missing: Option<Missing>,
    widest_line: usize,
    diff_scroll: UniformListScrollHandle,
    diff_keys: KeyScroll,
    graph_scroll: UniformListScrollHandle,
    graph_keys: KeyScroll,
    branch_scroll: UniformListScrollHandle,
    branch_reach: Reach,
    hint_in: Option<&'static Language>,
    _typing: Subscription,
}

impl GitScreen {
    pub fn new(
        outbox: Outbox,
        layout: FilesLayout,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let message = cx.new(|cx| EnterKey::AddsALine.text("", window, cx));
        let typing = cx.subscribe_in(&message, window, Self::on_typing);
        Self {
            model: GitModel::default(),
            now: Timestamp::from_millis(0),
            branches: BranchModel::default(),
            files: cx.new(|cx| FileList::new(outbox.clone(), layout, cx)),
            outbox,
            tab: GitTab::default(),
            picked: None,
            drawn: None,
            message,
            kept_messages: HashMap::new(),
            missing: None,
            widest_line: 0,
            diff_scroll: UniformListScrollHandle::new(),
            diff_keys: KeyScroll::new(diff::LINE, cx),
            graph_scroll: UniformListScrollHandle::new(),
            graph_keys: KeyScroll::new(ROW, cx),
            branch_scroll: UniformListScrollHandle::new(),
            branch_reach: Reach::default(),
            hint_in: None,
            _typing: typing,
        }
    }

    fn on_typing(
        &mut self,
        message: &Entity<TextareaState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if EnterKey::AddsALine.finishes(event, message.read(cx)) {
            self.commit(false, window, cx);
        }
        if matches!(event, InputEvent::Change) && self.missing.take().is_some() {
            cx.notify();
        }
    }

    pub fn files(&self) -> &Entity<FileList> {
        &self.files
    }

    pub fn set(&mut self, model: GitModel, window: &mut Window, cx: &mut Context<Self>) {
        if self.model == model {
            return;
        }
        if self.model.place != model.place {
            self.change_the_place(model.place.as_ref(), window, cx);
        }
        if self.model.files != model.files {
            self.missing = None;
            let changes_the_graph = self.model.files.is_empty() != model.files.is_empty();
            if changes_the_graph {
                self.drawn = None;
            }
        }
        let is_another_file = {
            let choice = |model: &GitModel| model.opened.as_ref().map(|file| file.choice.clone());
            choice(&self.model) != choice(&model)
        };
        if is_another_file {
            self.diff_scroll = UniformListScrollHandle::new();
        }
        if self.model.opened != model.opened {
            self.widest_line = match model.opened.as_ref().map(|file| &file.diff) {
                Some(Diff::Lines(lines)) => diff::widest(&lines.rows, window),
                _ => 0,
            };
        }
        self.model = model;
        let (place, files) = (self.model.place.clone(), self.model.files.clone());
        let drafts = self.model.drafts;
        self.files
            .update(cx, |list, cx| list.set(place, files, drafts, cx));
        cx.notify();
    }

    fn change_the_place(
        &mut self,
        place: Option<&GitPlace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let typed = self.message.read(cx).value().to_string();
        if let Some(left) = self.model.place.clone() {
            if typed.is_empty() {
                self.kept_messages.remove(&left);
            } else {
                self.kept_messages.insert(left, typed);
            }
        }
        let kept = place.and_then(|place| self.kept_messages.get(place).cloned());
        self.write(&kept.unwrap_or_default(), window, cx);
        self.missing = None;
        self.picked = None;
    }

    fn write(&self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.message.update(cx, |message, cx| {
            message.set_value(text.to_owned(), window, cx);
        });
    }

    pub fn typed_messages(&self, cx: &App) -> Vec<GitPlace> {
        let here = self.model.place.as_ref();
        let typed = self.message.read(cx).value();
        let typed = here.map(|here| (here, typed.as_ref()));
        let kept = self.kept_messages.iter();
        let kept = kept.filter(|(place, _)| Some(*place) != here);
        let kept = kept.map(|(place, text)| (place, text.as_str()));
        (typed.into_iter().chain(kept))
            .filter(|(_, text)| !text.trim().is_empty())
            .map(|(place, _)| place.clone())
            .collect()
    }

    pub fn committed(&mut self, place: &GitPlace, window: &mut Window, cx: &mut Context<Self>) {
        self.kept_messages.remove(place);
        if self.model.place.as_ref() == Some(place) {
            self.write("", window, cx);
        }
    }

    pub fn set_branches(&mut self, branches: BranchModel, now: Timestamp, cx: &mut Context<Self>) {
        if self.branches.current != branches.current {
            self.picked = None;
        }
        self.branches = branches;
        self.now = now;
        self.drawn = None;
        cx.notify();
    }

    pub fn set_layout(&mut self, layout: FilesLayout, cx: &mut Context<Self>) {
        self.files
            .update(cx, |files, cx| files.set_layout(layout, cx));
        cx.notify();
    }

    pub fn tab(&self) -> GitTab {
        self.tab
    }

    pub fn show_tab(&mut self, tab: GitTab, cx: &mut Context<Self>) {
        self.tab = tab;
        cx.notify();
    }

    fn shows_the_commit_bar(&self) -> bool {
        self.tab == GitTab::Changes
            && self.model.view == ChangesView::Ready
            && (!self.model.files.is_empty() || self.is_committing())
    }

    fn frame(cx: &mut Context<Self>) -> gpui_kit::Div {
        div()
            .key_context(GIT_CONTEXT)
            .on_action(cx.listener(|screen, _: &CommitChanges, window, cx| {
                if !screen.message.focus_handle(cx).is_focused(window) {
                    screen.commit(false, window, cx);
                }
            }))
            .flex()
            .flex_col()
            .size_full()
    }

    fn layout_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = tokens(cx);
        let (icon, label, next) = match self.files.read(cx).layout() {
            FilesLayout::List => (Icon::Tree, Msg::GitAsTree, FilesLayout::Tree),
            FilesLayout::Tree => (Icon::List, Msg::GitAsList, FilesLayout::List),
        };
        let label = label.text(cx);
        Press::new("files-layout", label.clone())
            .radius(7.)
            .flex_none()
            .size(px(28.))
            .hover(|style| style.bg(tokens.tint))
            .tooltip(tip(label))
            .on_click(cx.listener(move |screen, _, _, cx| {
                screen.set_layout(next, cx);
                screen.outbox.send(Command::ChangeFilesLayout(next), cx);
            }))
            .child(icon.sized(16.).text_color(tokens.muted))
    }

    pub fn sidebar(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let choice = |value: GitTab, name: Msg| SwitchChoice {
            value,
            name: name.text(cx),
        };
        let choices = vec![
            choice(GitTab::Changes, Msg::GitChanges),
            choice(GitTab::Graph, Msg::GitGraph),
        ];
        let screen = cx.entity();
        let switch = Switch::new(
            "git-tabs",
            Msg::GitViews.text(cx),
            choices,
            self.tab,
            move |tab, _, cx| screen.update(cx, |screen, cx| screen.show_tab(*tab, cx)),
        );
        let body = match self.tab {
            GitTab::Changes => div()
                .flex_1()
                .min_h_0()
                .pt(px(8.))
                .children((self.model.view == ChangesView::Ready).then(|| self.files.clone()))
                .into_any_element(),
            GitTab::Graph => self.branch_list(window, cx),
        };
        Self::frame(cx)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(4.))
                    .child(switch)
                    .child(self.layout_button(cx)),
            )
            .child(body)
            .into_any_element()
    }

    fn graph_button(cx: &mut Context<Self>) -> Button {
        Button::new("show-graph", Msg::GitShowGraph.text(cx)).on_click(cx.listener(
            |screen, _, _, cx| {
                screen.show_tab(GitTab::Graph, cx);
            },
        ))
    }

    fn read_again(&self, cx: &mut Context<Self>) -> Button {
        Button::new("read-changes-again", Msg::HistoryAgain.text(cx)).on_click(cx.listener(
            |screen, _, _, cx| {
                screen.outbox.send(Command::ReadChangesAgain, cx);
            },
        ))
    }

    pub fn main(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let spoken = language(cx);
        if self.hint_in != Some(spoken) {
            self.hint_in = Some(spoken);
            let hint = Msg::GitMessageExample.text(cx);
            self.message.update(cx, |message, cx| {
                message.set_placeholder(hint, window, cx);
            });
        }
        if self.tab == GitTab::Graph {
            let graph = self.graph(window, cx);
            return Self::frame(cx).child(graph).into_any_element();
        }
        let body = match self.model.view {
            ChangesView::Loading if self.model.is_late => {
                Notice::new(Msg::GitLate.text(cx), Msg::GitLateFirstAbout)
                    .action(self.read_again(cx))
                    .into_any_element()
            }
            ChangesView::Loading => div().flex_1().into_any_element(),
            ChangesView::NoRepository => self.without_a_repository(cx),
            ChangesView::Unreadable => {
                Notice::new(Msg::BranchUnreadable.text(cx), Msg::BranchFollows)
                    .action(self.read_again(cx))
                    .into_any_element()
            }
            ChangesView::Ready if self.model.files.is_empty() => self.clean(cx),
            ChangesView::Ready => {
                let opened = self.files.read(cx).opened().cloned();
                match opened {
                    Some(choice) => self.file(&choice, window, cx),
                    None => hint(&Msg::GitPick, cx).into_any_element(),
                }
            }
        };
        let bands = match self.model.view {
            ChangesView::Ready => self.bands(cx),
            ChangesView::Loading | ChangesView::NoRepository | ChangesView::Unreadable => {
                Vec::new()
            }
        };
        let bar = self.shows_the_commit_bar().then(|| self.commit_bar(cx));
        Self::frame(cx)
            .child(body)
            .children(bands)
            .children(bar)
            .into_any_element()
    }

    fn without_a_repository(&self, cx: &App) -> AnyElement {
        let model = &self.branches;
        let trouble = model.init_trouble.as_ref();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(no_repository(
                model.root.as_ref(),
                model.work,
                &self.outbox,
                cx,
            ))
            .children(trouble.map(|problem| problem_band("init-problem", problem, cx)))
            .into_any_element()
    }

    fn clean(&self, cx: &mut Context<Self>) -> AnyElement {
        let last = match &self.model.last_commit {
            Some(commit) => Msg::GitLastCommit {
                commit: commit.id.short().to_owned(),
                summary: commit.summary.to_string(),
            },
            None => Msg::GitNoCommits,
        };
        let not_pushed = (self.model.not_pushed > 0).then(|| Msg::GitNotPushed {
            count: digits(self.model.not_pushed as u64),
        });
        Notice::new(Msg::GitClean.text(cx), last)
            .also(not_pushed)
            .action(Self::graph_button(cx))
            .into_any_element()
    }

    pub fn focus_the_message(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.message
            .update(cx, |message, cx| message.focus(window, cx));
    }

    pub fn write_message(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.write(text, window, cx);
        cx.notify();
    }
}

pub(in crate::screens) fn no_repository(
    root: Option<&WorkspaceRoot>,
    work: Option<GitWork>,
    outbox: &Outbox,
    cx: &App,
) -> AnyElement {
    let notice = Notice::new(Msg::GitNoRepository.text(cx), Msg::GitNoRepositoryAbout);
    let Some(root) = root.cloned() else {
        return notice.into_any_element();
    };
    let folder = home_path(root.as_path()).to_string();
    let outbox = outbox.clone();
    let is_slow = work == Some(GitWork::Starting { is_slow: true });
    let label = if is_slow {
        Msg::GitStarting
    } else {
        Msg::GitInit
    };
    let init = Button::new("git-init", label.text(cx))
        .primary()
        .disabled(work.is_some())
        .working(is_slow)
        .on_click(move |_, _, cx| outbox.send(Command::InitGit(root.clone()), cx));
    notice
        .also(Some(Msg::GitInitAbout { folder }))
        .action(init)
        .into_any_element()
}

fn hint(text: &Msg, cx: &App) -> impl IntoElement + use<> {
    div()
        .flex()
        .flex_1()
        .items_center()
        .justify_center()
        .p(px(30.))
        .text_color(tokens(cx).muted)
        .child(words(text.text(cx)))
}
