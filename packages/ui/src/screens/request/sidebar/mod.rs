mod drag;
mod menu;
mod naming;
mod note;

use std::cell::Cell;
use std::ops::Range;

use gpui_kit::base::ElementExt as _;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Div, Entity, FocusHandle, FontWeight, KeyDownEvent,
    MouseButton, MouseDownEvent, ScrollStrategy, SharedString, Subscription, Svg, Task, Window,
    div, px, uniform_list,
};
use pirap_application::session::{ExampleWords, MovedItem, NewName, Step, TreeItem, TreeKind};
use pirap_components::{Button, Choice, Dropdown, Field, Press, SideRow, dot, heading, words};
use pirap_domain::DocPath;
use pirap_icons::Icon;
use pirap_text::{Msg, digits, without_word_ends};
use pirap_themes::tokens;

use super::model::{RequestCommand, TreeCommand};
use super::{RequestScreen, method};
use crate::shared::Command;

const ROW_HEIGHT: f32 = 30.;
const METHOD_WIDTH: f32 = 36.;
const STEP: f32 = 14.;

#[derive(Debug, Clone, PartialEq, Eq)]
enum New {
    Request,
    Collection,
    Example,
    Folder(DocPath),
}

pub(super) struct TreeUi {
    menu: Option<menu::OpenTreeMenu>,
    naming: Option<naming::TreeNaming>,
    sent_names: Vec<SentName>,
    fading: Option<Task<()>>,
    fading_number: Option<u64>,
    is_note_hovered: bool,
    note_focus: FocusHandle,
    side: FocusHandle,
    landing: FocusHandle,
    lands_on: Option<DocPath>,
    landed_number: u64,
    drag: Option<drag::Drag>,
    rows_built: Cell<usize>,
    row_with_keys: Cell<Option<usize>>,
}

impl TreeUi {
    pub(super) fn new(cx: &mut App) -> Self {
        Self {
            menu: None,
            naming: None,
            sent_names: Vec::new(),
            fading: None,
            fading_number: None,
            is_note_hovered: false,
            note_focus: cx.focus_handle(),
            side: cx.focus_handle(),
            landing: cx.focus_handle(),
            lands_on: None,
            landed_number: 0,
            drag: None,
            row_with_keys: Cell::new(None),
            rows_built: Cell::new(0),
        }
    }

    pub(super) fn close_the_menu(&mut self) {
        self.menu = None;
    }

    pub(super) fn leave(&mut self) {
        self.menu = None;
        self.naming = None;
        self.sent_names.clear();
        self.drag = None;
        self.lands_on = None;
    }

    fn take_the_box_of(&mut self, sent: &TreeCommand) -> Option<NameBox> {
        let mut names = self.sent_names.iter();
        let index = names.position(|name| name.command == *sent)?;
        Some(self.sent_names.remove(index).from)
    }

    pub(super) fn follow_the_move(&mut self, moved: &MovedItem) {
        if let Some(naming) = &mut self.naming {
            naming.of.follow_the_move(moved);
        }
    }
}

pub(super) struct Naming {
    input: Entity<InputState>,
    problem: Option<Msg>,
    before: Option<FocusHandle>,
    _typing: Subscription,
}

struct SentName {
    command: TreeCommand,
    from: NameBox,
}

enum NameBox {
    InTheTree(naming::TreeNaming),
    OfACollection(Naming),
}

fn focus_again(before: Option<&FocusHandle>, window: &mut Window, cx: &mut App) {
    if let Some(before) = before {
        before.focus(window, cx);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Line {
    DraftsHead,
    Draft(usize),
    TreeHead,
    Tree(usize),
    NewName(usize),
    NoCollections,
    Example,
}

impl RequestScreen {
    fn lines_of_the_drafts(&self) -> usize {
        match self.model.menu.drafts.len() {
            0 => 0,
            drafts => drafts + 1,
        }
    }

    fn lines(&self) -> usize {
        self.lines_of_the_drafts()
            + 1
            + match self.model.menu.tree.len() {
                0 => 2,
                rows => rows,
            }
            + usize::from(self.row_of_the_naming().is_some())
    }

    fn line_of_the_naming(&self) -> Option<usize> {
        let (row, _) = self.row_of_the_naming()?;
        Some(self.lines_of_the_drafts() + 1 + row)
    }

    fn line_at(&self, index: usize) -> Line {
        let drafts = self.lines_of_the_drafts();
        match index.checked_sub(drafts) {
            None if index == 0 => Line::DraftsHead,
            None => Line::Draft(index - 1),
            Some(0) => Line::TreeHead,
            Some(1) if self.model.menu.tree.is_empty() => Line::NoCollections,
            Some(_) if self.model.menu.tree.is_empty() => Line::Example,
            Some(row) => match self.row_of_the_naming() {
                Some((named, depth)) if row - 1 == named => Line::NewName(depth),
                Some((named, _)) if row - 1 > named => Line::Tree(row - 2),
                _ => Line::Tree(row - 1),
            },
        }
    }

    fn line_of_the_row(&self, path: &DocPath) -> Option<usize> {
        let tree = &self.model.menu.tree;
        let row = tree.iter().position(|item| item.path == *path)?;
        let is_below = self
            .row_of_the_naming()
            .is_some_and(|(named, _)| named <= row);
        Some(self.lines_of_the_drafts() + 1 + row + usize::from(is_below))
    }

    fn head_for_the_landing(&mut self) {
        let Some(landing) = &self.model.from_tree.landing else {
            return;
        };
        if landing.number == self.tree.landed_number {
            return;
        }
        self.tree.landed_number = landing.number;
        let around = std::iter::successors(Some(landing.path.clone()), DocPath::enclosing_group);
        let shown = around
            .filter_map(|path| Some((self.line_of_the_row(&path)?, path)))
            .next();
        self.tree.lands_on = shown.as_ref().map(|(_, path)| path.clone());
        if let Some((line, _)) = shown {
            self.side_scroll
                .scroll_to_item(line, ScrollStrategy::Nearest);
        }
    }

    fn land(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tree.lands_on.take().is_none() {
            return;
        }
        if self.has_the_focus_or_nothing_has(window, cx) {
            self.tree.landing.focus(window, cx);
            window.focus_next(cx);
        }
        cx.notify();
    }

    fn has_the_focus_or_nothing_has(&self, window: &Window, cx: &mut App) -> bool {
        let side = &self.tree.side;
        window.focused(cx).is_none_or(|focused| {
            !focused.is_rendered(window)
                || side.contains_focused(window, cx)
                || side.within_focused(window, cx)
        })
    }

    pub(super) fn index_of_the_active(&self) -> Option<usize> {
        self.line_of_the_row(self.model.menu.active.as_ref()?)
    }

    pub(super) fn send(&self, command: RequestCommand, cx: &mut Context<Self>) {
        if !matches!(command, RequestCommand::Edit { .. }) {
            self.commit_typed(cx);
        }
        self.outbox.send(Command::Request(command), cx);
    }

    #[cfg(any(feature = "dev", debug_assertions))]
    pub fn rows_built(&self) -> usize {
        self.tree.rows_built.get()
    }

    #[cfg(any(feature = "dev", debug_assertions))]
    pub fn row_with_the_keys(&self) -> Option<usize> {
        self.tree.row_with_keys.get()
    }

    pub fn is_naming(&self) -> bool {
        let in_the_tree = self.tree.naming.as_ref();
        self.naming.is_some()
            || in_the_tree.is_some_and(|naming| self.naming_is_possible(&naming.of))
    }

    pub(super) fn start_naming(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let before = window.focused(cx);
        let input = cx.new(|cx| InputState::new(window, cx));
        input.update(cx, |input, cx| input.focus(window, cx));
        let typing = cx.subscribe_in(
            &input,
            window,
            |screen, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => screen.finish_naming(window, cx),
                InputEvent::Change => {
                    if let Some(naming) = &mut screen.naming {
                        naming.problem = None;
                        cx.notify();
                    }
                }
                InputEvent::Focus | InputEvent::Blur => {}
            },
        );
        self.naming = Some(Naming {
            input,
            problem: None,
            before,
            _typing: typing,
        });
        cx.notify();
    }

    fn leave_naming(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(naming) = self.naming.take() {
            focus_again(naming.before.as_ref(), window, cx);
        }
        cx.notify();
    }

    pub(super) fn name_is_used(&mut self, sent: &TreeCommand) {
        self.tree.take_the_box_of(sent);
    }

    pub(super) fn name_is_refused(
        &mut self,
        sent: &TreeCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(from) = self.tree.take_the_box_of(sent) else {
            return;
        };
        let (input, before) = match &from {
            NameBox::InTheTree(naming) => naming.input_and_focus_before(),
            NameBox::OfACollection(naming) => (naming.input.clone(), naming.before.clone()),
        };
        match from {
            NameBox::InTheTree(naming) if self.tree.naming.is_none() => {
                self.tree.naming = Some(naming);
            }
            NameBox::OfACollection(naming) if self.naming.is_none() => {
                self.naming = Some(naming);
            }
            NameBox::InTheTree(_) | NameBox::OfACollection(_) => return,
        }
        let is_where_it_was = before.is_some_and(|before| before.is_focused(window));
        if is_where_it_was || self.has_the_focus_or_nothing_has(window, cx) {
            input.update(cx, |input, cx| input.focus(window, cx));
        }
        cx.notify();
    }

    fn finish_naming(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(naming) = &mut self.naming else {
            return;
        };
        let typed = naming.input.read(cx).value().trim().to_owned();
        let wanted = typed.to_lowercase();
        let is_taken = (self.model.menu.tree.iter())
            .any(|item| item.kind == TreeKind::Collection && item.name.to_lowercase() == wanted);
        match NewName::parse(&typed) {
            _ if typed.is_empty() => naming.problem = Some(Msg::EnvironmentNameEmpty),
            Err(_) => naming.problem = Some(Msg::EnvironmentNameInvalid),
            Ok(_) if is_taken => naming.problem = Some(Msg::EnvironmentNameTaken),
            Ok(name) => {
                let command = TreeCommand::CreateCollection(name);
                if let Some(naming) = self.naming.take() {
                    focus_again(naming.before.as_ref(), window, cx);
                    self.tree.sent_names.push(SentName {
                        command: command.clone(),
                        from: NameBox::OfACollection(naming),
                    });
                }
                self.send(RequestCommand::Tree(command), cx);
            }
        }
        cx.notify();
    }

    fn new_item(&self, cx: &mut Context<Self>) -> AnyElement {
        let choice = |new, title: Msg, about: Msg, cx: &Context<Self>| {
            Choice::new(new, title.text(cx), about.text(cx))
        };
        let mut choices = vec![
            choice(
                New::Request,
                Msg::RequestNewRequest,
                Msg::RequestNewRequestAbout,
                cx,
            ),
            choice(
                New::Collection,
                Msg::RequestNewCollection,
                Msg::RequestNewCollectionAbout,
                cx,
            ),
            choice(
                New::Example,
                Msg::RequestNewExample,
                Msg::RequestNewExampleAbout,
                cx,
            ),
        ];
        if let Some(into) = self.group_for_a_new_folder() {
            choices.push(choice(
                New::Folder(into),
                Msg::TreeNewFolder,
                Msg::TreeNewFolderAbout,
                cx,
            ));
        }
        let screen = cx.entity();
        let pick = move |new: &New, window: &mut Window, cx: &mut gpui_kit::App| {
            screen.update(cx, |screen, cx| match new {
                New::Request => screen.send(RequestCommand::Create, cx),
                New::Collection => screen.start_naming(window, cx),
                New::Example => screen.send(RequestCommand::CreateExample, cx),
                New::Folder(into) => {
                    let of = naming::NameFor::NewFolder(into.clone());
                    let before = window.focused(cx);
                    screen.start_naming_in_the_tree(of, before, window, cx);
                }
            });
        };
        let label = Msg::RequestNewLabel.text(cx);
        Dropdown::new("new-item", label, choices, None, pick)
            .pill(Icon::Plus)
            .when_empty(Msg::RequestNew.text(cx))
            .into_any_element()
    }

    fn group_for_a_new_folder(&self) -> Option<DocPath> {
        let menu = &self.model.menu;
        let active = menu.active.as_ref().and_then(DocPath::enclosing_group);
        let shown = |path: &DocPath| menu.tree.iter().any(|item| item.path == *path);
        let first = menu.tree.first().map(|item| item.path.clone());
        active.filter(shown).or(first)
    }

    fn name_field(&self, naming: &Naming, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .on_key_down(cx.listener(|screen, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    screen.leave_naming(window, cx);
                }
            }))
            .child(
                words(Msg::RequestCollectionName.text(cx))
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(
                Field::new(
                    "collection-name",
                    Msg::RequestCollectionName.text(cx),
                    &naming.input,
                )
                .wrong(naming.problem.is_some()),
            )
            .children(naming.problem.as_ref().map(|problem| {
                words(problem.text(cx))
                    .px(px(8.))
                    .text_size(px(12.))
                    .text_color(tokens(cx).red)
            }))
            .into_any_element()
    }

    pub fn sidebar(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        self.head_for_the_landing();
        self.forget_a_finished_drag(cx);
        self.tree.rows_built.set(0);
        let total = self.lines();
        self.side_reach.follow(total, &self.side_scroll, window, cx);
        let start = match &self.naming {
            Some(naming) => self.name_field(naming, cx),
            None => self.new_item(cx),
        };
        let screen = cx.entity();
        let reach = self.side_reach.clone();
        let list = uniform_list("requests", total, move |range: Range<usize>, window, cx| {
            reach.rows(range, cx, |index, cx| {
                screen.update(cx, |screen, cx| {
                    let is_there = index < screen.lines();
                    is_there.then(|| screen.line(screen.line_at(index), window, cx))
                })
            })
        })
        .track_scroll(&self.side_scroll)
        .flex_1()
        .min_h_0();
        div()
            .track_focus(&self.tree.side)
            .flex()
            .flex_col()
            .gap(px(6.))
            .h_full()
            .child(start)
            .child(
                self.takes_a_drag(div().flex().flex_col().flex_1().min_h_0(), cx)
                    .child(list),
            )
            .children(self.problem_of_the_naming(cx))
            .children(self.note_of_the_tree(cx))
            .children(self.tree_menu(cx))
            .children(self.label_of_the_drag(cx))
            .into_any_element()
    }

    fn line(&self, line: Line, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.tree.rows_built.set(self.tree.rows_built.get() + 1);
        let tokens = tokens(cx);
        let head = |heading: Div| {
            div()
                .flex()
                .flex_col()
                .justify_end()
                .h(px(ROW_HEIGHT))
                .child(heading)
        };
        match line {
            Line::DraftsHead => {
                let count = digits(self.model.menu.drafts.len() as u64);
                let text = format!("{}  {count}", Msg::RequestDrafts.text(cx));
                head(heading(text, true, cx).mx(px(0.)).w_full())
                    .pl(px(23.))
                    .relative()
                    .child(dot(cx).absolute().left(px(8.)).bottom(px(9.)))
                    .into_any_element()
            }
            Line::TreeHead => {
                head(heading(Msg::RequestCollections.text(cx), true, cx)).into_any_element()
            }
            Line::NoCollections => words(Msg::RequestNoCollections.text(cx))
                .h(px(ROW_HEIGHT))
                .px(px(8.))
                .text_color(tokens.muted)
                .into_any_element(),
            Line::Example => div()
                .h(px(ROW_HEIGHT))
                .child(
                    Button::new("example-collection", Msg::RequestNewExample.text(cx))
                        .icon(Icon::Collection)
                        .w_full()
                        .on_click(cx.listener(|screen, _, _, cx| {
                            screen.send(RequestCommand::CreateExample, cx);
                        })),
                )
                .into_any_element(),
            Line::Draft(index) => self.draft_row(index, cx),
            Line::Tree(index) => self.tree_row(index, window, cx),
            Line::NewName(depth) => div()
                .h(px(ROW_HEIGHT))
                .child(self.name_in_the_tree(depth, cx))
                .into_any_element(),
        }
    }

    pub(super) fn name(&self, name: &str, cx: &gpui_kit::App) -> SharedString {
        if name.is_empty() {
            Msg::RequestNewRequest.text(cx)
        } else {
            name.to_owned().into()
        }
    }

    fn draft_row(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let item = &self.model.menu.drafts[index];
        let name = self.name(&item.name, cx);
        let is_shown = self.model.menu.active.as_ref() == Some(&item.path);
        let is_in_the_tree = !item.path.is_unsaved();
        let spoken = Msg::RequestRow {
            method: item.method.clone(),
            name: name.to_string(),
        };
        let path = item.path.clone();
        SideRow::new(
            ("draft", index),
            name,
            is_shown && !is_in_the_tree,
            cx.listener(move |screen, _, _, cx| {
                screen.send(RequestCommand::Keep(path.clone()), cx);
            }),
        )
        .spoken(spoken.text(cx))
        .leading(method::method(&item.method, cx).w(px(METHOD_WIDTH)))
        .into_any_element()
    }

    fn arrow_of_a_group(
        &self,
        index: usize,
        item: &TreeItem,
        icon: Svg,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = item.name.clone();
        let label = if item.is_open {
            Msg::GroupCollapse { name }
        } else {
            Msg::GroupExpand { name }
        };
        let (path, is_open) = (item.path.clone(), !item.is_open);
        let arrow = Press::new(("row-arrow", index), label.text(cx))
            .tab_stop(false)
            .radius(5.)
            .on_click(cx.listener(move |screen, _, _, cx| {
                cx.stop_propagation();
                let path = path.clone();
                screen.send(RequestCommand::OpenGroup { path, is_open }, cx);
            }))
            .flex()
            .size(px(22.))
            .items_center()
            .justify_center()
            .child(icon);
        div()
            .flex_none()
            .m(px(-4.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(arrow)
            .into_any_element()
    }

    fn press_on_a_group(
        &self,
        path: DocPath,
        (is_open, is_shown, is_again): (bool, bool, bool),
        cx: &mut Context<Self>,
    ) {
        if is_again {
            self.send(RequestCommand::Keep(path), cx);
            return;
        }
        if is_shown || !is_open {
            let (path, is_open) = (path.clone(), !is_open);
            self.send(RequestCommand::OpenGroup { path, is_open }, cx);
        }
        if !is_shown {
            self.send(RequestCommand::Show(path), cx);
        }
    }

    fn tree_row(&self, index: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let focus = window.use_keyed_state(("row-focus", index), cx, |_, cx| cx.focus_handle());
        let focus = focus.read(cx).clone();
        let has_keys = focus.contains_focused(window, cx) && window.last_input_was_keyboard();
        if has_keys {
            self.tree.row_with_keys.set(Some(index));
        } else if self.tree.row_with_keys.get() == Some(index) {
            self.tree.row_with_keys.set(None);
        }
        let tokens = tokens(cx);
        let item = &self.model.menu.tree[index];
        let is_shown = self.model.menu.active.as_ref() == Some(&item.path);
        let is_preview = self.model.menu.preview.as_ref() == Some(&item.path);
        let (path, is_open) = (item.path.clone(), item.is_open);
        let is_group = !matches!(item.kind, TreeKind::Request { .. });
        let title = SharedString::from(item.name.clone());
        let spoken = match &item.kind {
            _ if item.problem.is_some() => Msg::RequestRowBroken {
                name: item.name.clone(),
            }
            .text(cx),
            TreeKind::Request { method } => Msg::RequestRow {
                method: method.clone(),
                name: item.name.clone(),
            }
            .text(cx),
            TreeKind::Collection | TreeKind::Folder => title.clone(),
        };
        let chevron = || {
            let icon = if is_open {
                Icon::Chevron
            } else {
                Icon::ChevronRight
            };
            icon.sized(14.).text_color(tokens.muted)
        };
        let arrow = is_group.then(|| self.arrow_of_a_group(index, item, chevron(), cx));
        let group = |icon: gpui_kit::Svg| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(8.))
                .children(arrow)
                .child(icon)
                .into_any_element()
        };
        let leading = match &item.kind {
            TreeKind::Collection => group(Icon::Collection.sized(16.).text_color(tokens.accent)),
            TreeKind::Folder => group(Icon::Folder.sized(16.).text_color(tokens.muted)),
            TreeKind::Request { method } => method::method(method, cx)
                .w(px(METHOD_WIDTH))
                .into_any_element(),
        };
        let guides = (0..item.depth).map(|level| {
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(px(15. + level as f32 * STEP))
                .w(px(1.))
                .bg(tokens.line)
        });
        let indent = item.depth as f32 * STEP;
        let renaming = self.tree.naming.as_ref().is_some_and(
            |naming| matches!(&naming.of, naming::NameFor::Rename(named) if *named == path),
        );
        let more = self.row_menu_button(index, &path, &item.name, has_keys, cx);
        let (for_menu, for_press) = (path.clone(), path.clone());
        let for_step = path.clone();
        let is_landing = self.tree.lands_on.as_ref() == Some(&path);
        let screen = cx.entity();
        let (by_click, by_key) = (path.clone(), path);
        let row = SideRow::new(
            ("request", index),
            title,
            is_shown,
            cx.listener(move |screen, event: &ClickEvent, _, cx| {
                let path = by_click.clone();
                if is_group {
                    let is_again =
                        event.click_count() > 1 || event.is_keyboard() && is_shown && is_preview;
                    screen.press_on_a_group(path, (is_open, is_shown, is_again), cx);
                    return;
                }
                let command = if event.click_count() > 1 || event.is_keyboard() && is_shown {
                    RequestCommand::Keep(path)
                } else {
                    RequestCommand::Show(path)
                };
                screen.send(command, cx);
            }),
        )
        .spoken(spoken)
        .in_a_tree(item.depth, indent, is_group.then_some(is_open))
        .leading(leading)
        .trailing(
            div().children(
                item.problem
                    .is_some()
                    .then(|| Icon::Warning.sized(15.).text_color(tokens.amber)),
            ),
        );
        let marks = self.marks_of_the_drag(index, cx);
        let is_dragged = self.is_dragged(&item.path);
        let row_frame = div().id(("tree-row", index));
        let row_frame = if self.naming_on_the_screen().is_none() {
            self.can_be_dragged(row_frame, &item.path, cx)
        } else {
            row_frame
        };
        row_frame
            .when(is_dragged, |row| row.opacity(0.45))
            .relative()
            .group("tree-row")
            .when(is_landing, |row| {
                row.track_focus(&self.tree.landing)
                    .on_prepaint(move |_, window, _| {
                        let screen = screen.clone();
                        window.on_next_frame(move |window, cx| {
                            screen.update(cx, |screen, cx| screen.land(window, cx));
                        });
                    })
            })
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |screen, event: &MouseDownEvent, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    screen.open_tree_menu_at(for_press.clone(), event.position, window, cx);
                }),
            )
            .on_key_down(
                cx.listener(move |screen, event: &KeyDownEvent, window, cx| {
                    if renaming {
                        return;
                    }
                    let pressed = &event.keystroke;
                    if pressed.key == "f10" && pressed.modifiers.shift {
                        cx.stop_propagation();
                        screen.open_tree_menu_by_key(for_menu.clone(), window, cx);
                        return;
                    }
                    if pressed.modifiers.alt {
                        let step = match pressed.key.as_str() {
                            "up" => Step::Up,
                            "down" => Step::Down,
                            _ => return,
                        };
                        cx.stop_propagation();
                        let item = for_step.clone();
                        let command = TreeCommand::Step { item, step };
                        screen.send(RequestCommand::Tree(command), cx);
                        return;
                    }
                    let wanted = match event.keystroke.key.as_str() {
                        "right" => true,
                        "left" => false,
                        _ => return,
                    };
                    if is_group && wanted != is_open {
                        let path = by_key.clone();
                        let command = RequestCommand::OpenGroup {
                            path,
                            is_open: wanted,
                        };
                        screen.send(command, cx);
                        cx.stop_propagation();
                    }
                }),
            )
            .child(
                div()
                    .track_focus(&focus)
                    .when(renaming, |row| row.opacity(0.))
                    .child(row),
            )
            .children(guides)
            .child(more)
            .children(marks)
            .children(renaming.then(|| {
                div()
                    .absolute()
                    .inset_0()
                    .occlude()
                    .child(self.name_in_the_tree(item.depth, cx))
            }))
            .into_any_element()
    }
}

pub(super) fn example_words(cx: &gpui_kit::App) -> ExampleWords {
    let text = |message: Msg| without_word_ends(&message.text(cx)).to_string();
    ExampleWords {
        about: text(Msg::ExampleAbout),
        base_url: text(Msg::ExampleBaseUrl),
        user_id: text(Msg::ExampleUserId),
        post_id: text(Msg::ExamplePostId),
        list_posts: text(Msg::ExampleListPosts),
        get_post: text(Msg::ExampleGetPost),
        list_comments: text(Msg::ExampleListComments),
        create_post: text(Msg::ExampleCreatePost),
        replace_post: text(Msg::ExampleReplacePost),
        change_title: text(Msg::ExampleChangeTitle),
        delete_post: text(Msg::ExampleDeletePost),
        list_users: text(Msg::ExampleListUsers),
        get_user: text(Msg::ExampleGetUser),
        list_completed_todos: text(Msg::ExampleListCompletedTodos),
    }
}
