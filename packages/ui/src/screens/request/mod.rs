mod answer;
mod card;
pub(crate) mod desk;
mod editor;
mod files;
mod fixing;
mod group;
mod guard;
mod header;
mod header_sets;
mod inputs;
mod line;
#[cfg(feature = "perf")]
mod measured;
pub(crate) mod method;
pub mod model;
mod new_host;
pub mod outcome;
mod package_question;
mod page_question;
mod questions;
mod sections;
mod sidebar;
#[cfg(any(feature = "dev", debug_assertions))]
pub mod states;
mod strip;
mod vault_question;

pub use answer::body::svg::{DrawSvg, DrawnSvg, LARGEST_SVG, draw_svg};
pub(in crate::screens) use answer::body::{Body as AnswerBody, HoldsBody};

use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, Entity, FocusHandle, ScrollHandle, ScrollStrategy, Subscription, Task,
    UniformListScrollHandle, Window, div,
};
use pirap_application::session::MovedItem;
use pirap_components::{Button, Notice, Reach, Split, SplitPanes, SplitShares, when_a_modal_opens};
use pirap_domain::{DocPath, VarName, WorkspaceRoot};
use pirap_icons::Icon;
use pirap_text::Msg;
use pirap_themes::tokens;

use crate::desk::pages::PageViews;
use crate::shared::Outbox;
use crate::shared::variables::{EditsVariables as _, OpenMenu, OpensMenus as _, VariableTable};
use answer::{AnswerPart, AnswerParts};
use card::PageCard;
use editor::Editor;
use group::GroupTab;
use group::vars_text::OpenTexts;
pub(crate) use group::vars_text::WhyRefused;
use inputs::Secrets;
use model::{Page, RequestCommand, RequestModel};
use questions::Asking;
use sections::Section;
use sidebar::{Naming, TreeUi};

pub const REQUEST_CONTEXT: &str = "PirapRequest";
const TICK: Duration = Duration::from_millis(100);
const STACKED_UNDER: f32 = 700.;

pub struct RequestScreen {
    pub model: RequestModel,
    outbox: Outbox,
    naming: Option<Naming>,
    asking: Option<Asking>,
    fixing: fixing::Fixing,
    tree: TreeUi,
    tab_focus: HashMap<DocPath, FocusHandle>,
    tab_scroll: ScrollHandle,
    side_reach: Reach,
    side_scroll: UniformListScrollHandle,
    editor: Option<Editor>,
    card: PageCard,
    section: HashMap<DocPath, Section>,
    group_tab: HashMap<DocPath, GroupTab>,
    answer_part: HashMap<DocPath, AnswerPart>,
    answer_parts: HashMap<DocPath, AnswerParts>,
    pages: Option<Rc<dyn PageViews>>,
    draw_svg: Option<DrawSvg>,
    panes: Entity<Split>,
    docs_panes: Entity<Split>,
    variables: VariableTable,
    texts: OpenTexts,
    menu: Option<OpenMenu<VarName>>,
    root: Option<WorkspaceRoot>,
    ticking: Option<Task<()>>,
    _modals: Subscription,
}

fn rename_the_keys<T>(kept: &mut HashMap<DocPath, T>, moved: &MovedItem) {
    let renamed = std::mem::take(kept).into_iter();
    *kept = renamed
        .map(|(path, one)| (moved.target_of(&path).unwrap_or(path), one))
        .collect();
}

impl RequestScreen {
    pub fn new(outbox: Outbox, cx: &mut Context<Self>) -> Self {
        Self {
            model: RequestModel::default(),
            outbox,
            naming: None,
            asking: None,
            fixing: fixing::Fixing::default(),
            tree: TreeUi::new(cx),
            tab_focus: HashMap::new(),
            tab_scroll: ScrollHandle::new(),
            side_reach: Reach::default(),
            side_scroll: UniformListScrollHandle::new(),
            editor: None,
            card: PageCard::new(cx),
            section: HashMap::new(),
            group_tab: HashMap::new(),
            answer_part: HashMap::new(),
            answer_parts: HashMap::new(),
            pages: None,
            draw_svg: None,
            panes: cx.new(|cx| {
                let usual = SplitShares {
                    side_by_side: 0.52,
                    stacked: 0.38,
                };
                Split::new(usual, cx)
            }),
            docs_panes: cx.new(|cx| {
                let for_writing = SplitShares {
                    side_by_side: 0.52,
                    stacked: 0.6,
                };
                Split::new(for_writing, cx)
            }),
            variables: VariableTable::default(),
            texts: OpenTexts::default(),
            menu: None,
            root: None,
            ticking: None,
            _modals: when_a_modal_opens(cx, |screen, cx| {
                screen.close_the_menus();
                cx.notify();
            }),
        }
    }

    pub(crate) fn draw_svg_with(&mut self, draw_svg: DrawSvg) {
        self.draw_svg = Some(draw_svg);
    }

    fn close_the_menus(&mut self) {
        self.menu = None;
        self.tree.close_the_menu();
    }

    pub fn has_modal(&self) -> bool {
        self.asking.is_some()
    }

    pub fn enter(&mut self, root: WorkspaceRoot, cx: &mut Context<Self>) {
        let before = self.root.replace(root.clone());
        self.enter_variables(before.as_ref(), &root);
        self.take_the_texts_along(before.as_ref(), &root, cx);
        self.leave_variables(cx);
        self.leave_the_page(cx);
        self.naming = None;
        self.tree.leave();
        self.side_scroll = UniformListScrollHandle::new();
        cx.notify();
    }

    fn leave_the_page(&mut self, cx: &mut Context<Self>) {
        self.model.page = None;
        self.editor = None;
        self.card = PageCard::new(cx);
        self.menu = None;
        self.tab_focus.clear();
        self.section.clear();
        self.group_tab.clear();
        self.answer_part.clear();
        self.answer_parts.clear();
    }

    pub(super) fn follow_the_move(&mut self, moved: &MovedItem) {
        rename_the_keys(&mut self.tab_focus, moved);
        rename_the_keys(&mut self.section, moved);
        rename_the_keys(&mut self.group_tab, moved);
        rename_the_keys(&mut self.answer_part, moved);
        rename_the_keys(&mut self.answer_parts, moved);
        self.tree.follow_the_move(moved);
    }

    pub fn leave(&mut self, cx: &mut Context<Self>) {
        self.leave_typed_variables(cx);
        self.close_the_menus();
        if let Some(editor) = &mut self.editor {
            editor.secrets = Secrets::default();
        }
        self.leave_the_card_soon(cx);
        cx.notify();
    }

    pub fn set(&mut self, model: RequestModel, window: &mut Window, cx: &mut Context<Self>) {
        self.ask(model.question.as_ref(), window, cx);
        let has_moved = self.model.menu.active != model.menu.active;
        self.finish_what_the_new_rows_end(model.variables(), window, cx);
        if self.model.variables().document != model.variables().document {
            self.variables.show_another_document();
            self.close_menu(window, cx);
        }
        let before = std::mem::replace(&mut self.model, model);
        self.follow_the_texts(window, cx);
        self.open_what_waited();
        self.keep_menu_open(window, cx);
        let is_open = self.card.card.read(cx).is_open();
        let kept = is_open.then(|| std::mem::replace(&mut self.card, PageCard::new(cx)));
        self.follow_the_page(before.page.as_ref(), window, cx);
        if let Some(kept) = kept {
            self.card = kept;
        }
        self.card.window = Some(window.window_handle());
        self.follow_the_fix(window, cx);
        self.keep_time(window, cx);
        self.keep_the_tree_menu_open(window, cx);
        self.end_a_name_without_an_item(window, cx);
        self.let_the_note_fade(window, cx);
        let menu = &self.model.menu;
        self.tab_focus
            .retain(|path, _| menu.tabs.iter().any(|tab| tab.path == *path));
        self.answer_parts
            .retain(|path, _| menu.tabs.iter().any(|tab| tab.path == *path));
        if has_moved {
            let is_active = |path: &DocPath| menu.active.as_ref() == Some(path);
            if let Some(tab) = menu.tabs.iter().position(|tab| is_active(&tab.path)) {
                self.tab_scroll.scroll_to_item(tab);
            }
            if let Some(row) = self.index_of_the_active() {
                self.side_scroll
                    .scroll_to_item(row, ScrollStrategy::Nearest);
            }
        }
        self.see_to_the_page(window, cx);
        cx.notify();
    }

    pub fn has_tabs(&self) -> bool {
        !self.model.menu.tabs.is_empty()
    }

    pub fn close_the_active(&self, cx: &mut Context<Self>) {
        if let Some(active) = self.model.menu.active.clone() {
            self.send(RequestCommand::Close(active), cx);
        }
    }

    pub fn create(&self, cx: &mut Context<Self>) {
        self.send(RequestCommand::Create, cx);
    }

    fn keep_time(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_sending() {
            self.ticking = None;
        } else if self.ticking.is_none() {
            self.ticking = Some(cx.spawn_in(window, async move |screen, cx| {
                loop {
                    cx.background_executor().timer(TICK).await;
                    if screen.update(cx, |_, cx| cx.notify()).is_err() {
                        return;
                    }
                }
            }));
        }
    }

    fn page(&mut self, page: &Page, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let header = self.header(page, cx);
        let line = self
            .editor
            .as_ref()
            .map(|editor| self.url_line(page, editor, cx));
        let sections = self.sections(page, window, cx);
        let answer = self.answer(page, window, cx);
        let answer = div().size_full().flex().flex_col().min_h_0().child(answer);
        let panes = match self.section_of(&page.item.path) {
            Section::Docs => &self.docs_panes,
            _ => &self.panes,
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(header)
            .children(line)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .border_t_1()
                    .border_color(tokens(cx).line)
                    .child(
                        SplitPanes::new(
                            "request-panes",
                            Msg::RequestPanes.text(cx),
                            panes,
                            sections,
                            answer,
                        )
                        .stacked_under(STACKED_UNDER),
                    ),
            )
            .into_any_element()
    }

    fn nothing_open(&self, cx: &mut Context<Self>) -> AnyElement {
        Notice::new(
            Msg::RequestNothingOpen.text(cx),
            Msg::RequestNothingOpenAbout,
        )
        .action(
            Button::new("create-request", Msg::RequestNewRequest.text(cx))
                .primary()
                .icon(Icon::Plus)
                .on_click(cx.listener(|screen, _, _, cx| screen.create(cx))),
        )
        .into_any_element()
    }

    pub fn main(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let notice = self.notice(cx);
        let skips_tls = self.skips_tls(cx);
        let strip = self.has_tabs().then(|| self.strip(cx));
        let page = self.model.page.clone();
        let body = match &page {
            Some(page) => match page.broken {
                Some(broken) => self.broken(page, broken, cx),
                None if page.group.is_some() => self.group_page(page, window, cx),
                None => self.page(page, window, cx),
            },
            None => self.nothing_open(cx),
        };
        self.follow_the_section(window, cx);
        let card = self.card.card.clone();
        div()
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .children(notice)
            .children(skips_tls)
            .children(strip)
            .child(body)
            .child(card)
            .children(self.menu(cx))
            .into_any_element()
    }
}
