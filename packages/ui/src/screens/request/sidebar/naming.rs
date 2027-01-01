use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Entity, FocusHandle, Focusable as _, KeyDownEvent, ScrollStrategy,
    SharedString, Subscription, Window, div, px,
};
use pirap_application::session::{MovedItem, NewName, TreeItem, TreeKind};
use pirap_components::Field;
use pirap_domain::{DocKind, DocPath};
use pirap_text::Msg;

use super::{NameBox, STEP, SentName, focus_again};
use crate::screens::request::RequestScreen;
use crate::screens::request::model::{RequestCommand, TreeCommand};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum NameFor {
    NewRequest(DocPath),
    NewFolder(DocPath),
    Rename(DocPath),
    Duplicate(DocPath),
}

impl NameFor {
    fn item(&self) -> &DocPath {
        let (Self::NewRequest(path)
        | Self::NewFolder(path)
        | Self::Rename(path)
        | Self::Duplicate(path)) = self;
        path
    }

    pub(super) fn follow_the_move(&mut self, moved: &MovedItem) {
        let (Self::NewRequest(path)
        | Self::NewFolder(path)
        | Self::Rename(path)
        | Self::Duplicate(path)) = self;
        if let Some(target) = moved.target_of(path) {
            *path = target;
        }
    }
}

pub(super) struct TreeNaming {
    pub of: NameFor,
    input: Entity<InputState>,
    usual: String,
    pub problem: Option<Msg>,
    before: Option<FocusHandle>,
    _typing: Subscription,
}

impl TreeNaming {
    pub(super) fn input_and_focus_before(&self) -> (Entity<InputState>, Option<FocusHandle>) {
        (self.input.clone(), self.before.clone())
    }
}

fn free_name(name: &str, taken: &[String]) -> String {
    let mut numbered = (2..).map(|number| format!("{name} {number}"));
    let free = numbered.find(|wanted| !taken.contains(&wanted.to_lowercase()));
    free.unwrap_or_default()
}

impl RequestScreen {
    pub(crate) fn unused_name(&self, cx: &App) -> Option<SharedString> {
        let in_the_tree = self.tree.naming.as_ref();
        let in_the_tree = in_the_tree.map(|naming| (&naming.input, naming.usual.as_str()));
        let of_a_collection = self.naming.as_ref().map(|naming| (&naming.input, ""));
        let mut fields = in_the_tree.into_iter().chain(of_a_collection);
        fields.find_map(|(input, usual)| {
            let typed = input.read(cx).value();
            let typed = typed.trim();
            let is_new = !typed.is_empty() && typed != usual;
            is_new.then(|| typed.to_owned().into())
        })
    }

    fn item_of_the_tree(&self, path: &DocPath) -> Option<&TreeItem> {
        self.model.menu.tree.iter().find(|item| item.path == *path)
    }

    fn names_beside(&self, of: &NameFor) -> Vec<String> {
        let (kind, group, except) = match of {
            NameFor::NewRequest(into) => (DocKind::Request, Some(into.clone()), None),
            NameFor::NewFolder(into) => (DocKind::Folder, Some(into.clone()), None),
            NameFor::Rename(path) => (path.kind(), path.enclosing_group(), Some(path)),
            NameFor::Duplicate(path) => (path.kind(), path.enclosing_group(), None),
        };
        (self.model.menu.tree.iter())
            .filter(|item| item.path.kind() == kind && item.path.enclosing_group() == group)
            .filter(|item| Some(&item.path) != except)
            .map(|item| item.name.to_lowercase())
            .collect()
    }

    pub(super) fn naming_is_possible(&self, of: &NameFor) -> bool {
        self.item_of_the_tree(of.item()).is_some()
    }

    pub(super) fn naming_on_the_screen(&self) -> Option<&TreeNaming> {
        let naming = self.tree.naming.as_ref();
        naming.filter(|naming| self.naming_is_possible(&naming.of))
    }

    fn is_folded_away(&self, item: &DocPath) -> bool {
        let mut around = std::iter::successors(item.enclosing_group(), DocPath::enclosing_group);
        let shown = around.find_map(|group| self.item_of_the_tree(&group));
        shown.is_some_and(|group| !group.is_open)
    }

    pub(in crate::screens::request) fn end_a_name_without_an_item(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(naming) = &self.tree.naming else {
            return;
        };
        if self.naming_is_possible(&naming.of) || self.is_folded_away(naming.of.item()) {
            return;
        }
        if naming.input.read(cx).focus_handle(cx).is_focused(window) {
            self.leave_naming_in_the_tree(window, cx);
        } else {
            self.tree.naming = None;
        }
    }

    pub(super) fn label_of_the_naming(&self, of: &NameFor) -> Msg {
        let name = |path| {
            let item = self.item_of_the_tree(path);
            item.map_or_else(String::new, |item| item.name.clone())
        };
        match of {
            NameFor::NewRequest(_) => Msg::TreeNameNewRequest,
            NameFor::NewFolder(_) => Msg::TreeNameNewFolder,
            NameFor::Rename(path) => Msg::TreeNameRename { name: name(path) },
            NameFor::Duplicate(path) => Msg::TreeNameCopy { name: name(path) },
        }
    }

    pub(super) fn start_naming_in_the_tree(
        &mut self,
        of: NameFor,
        before: Option<FocusHandle>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.naming_is_possible(&of) {
            return;
        }
        if let NameFor::NewRequest(into) | NameFor::NewFolder(into) = &of {
            let command = RequestCommand::OpenGroup {
                path: into.clone(),
                is_open: true,
            };
            self.send(command, cx);
        }
        let taken = self.names_beside(&of);
        let current = |path| {
            let item = self.item_of_the_tree(path);
            item.map_or_else(String::new, |item| item.name.clone())
        };
        let typed = match &of {
            NameFor::NewRequest(_) | NameFor::NewFolder(_) => String::new(),
            NameFor::Rename(path) => current(path),
            NameFor::Duplicate(path) => free_name(&current(path), &taken),
        };
        let input = cx.new(|cx| InputState::new(window, cx).default_value(typed.clone()));
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        let typing = cx.subscribe_in(
            &input,
            window,
            |screen, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => screen.finish_naming_in_the_tree(window, cx),
                InputEvent::Change => {
                    if let Some(naming) = &mut screen.tree.naming {
                        naming.problem = None;
                        cx.notify();
                    }
                }
                InputEvent::Focus | InputEvent::Blur => {}
            },
        );
        self.tree.naming = Some(TreeNaming {
            of,
            input,
            usual: typed,
            problem: None,
            before,
            _typing: typing,
        });
        if let Some(line) = self.line_of_the_naming() {
            self.side_scroll
                .scroll_to_item(line, ScrollStrategy::Nearest);
        }
        cx.notify();
    }

    fn leave_naming_in_the_tree(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(naming) = self.tree.naming.take() {
            focus_again(naming.before.as_ref(), window, cx);
        }
        cx.notify();
    }

    fn finish_naming_in_the_tree(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(naming) = &self.tree.naming else {
            return;
        };
        let of = naming.of.clone();
        let typed = naming.input.read(cx).value().trim().to_owned();
        let is_unchanged = matches!(&of, NameFor::Rename(path)
            if self.item_of_the_tree(path).is_some_and(|item| item.name == typed));
        if is_unchanged {
            self.leave_naming_in_the_tree(window, cx);
            return;
        }
        let is_taken = self.names_beside(&of).contains(&typed.to_lowercase());
        let problem = match NewName::parse(&typed) {
            _ if typed.is_empty() => Msg::EnvironmentNameEmpty,
            Err(_) => Msg::EnvironmentNameInvalid,
            Ok(_) if is_taken => Msg::EnvironmentNameTaken,
            Ok(name) => {
                let command = match of {
                    NameFor::NewRequest(into) => TreeCommand::CreateRequest { into, name },
                    NameFor::NewFolder(into) => TreeCommand::CreateFolder { into, name },
                    NameFor::Rename(path) => TreeCommand::Rename { path, name },
                    NameFor::Duplicate(path) => TreeCommand::Duplicate { path, name },
                };
                if let Some(naming) = self.tree.naming.take() {
                    focus_again(naming.before.as_ref(), window, cx);
                    self.tree.sent_names.push(SentName {
                        command: command.clone(),
                        from: NameBox::InTheTree(naming),
                    });
                }
                self.send(RequestCommand::Tree(command), cx);
                return;
            }
        };
        if let Some(naming) = &mut self.tree.naming {
            naming.problem = Some(problem);
            cx.notify();
        }
    }

    pub(super) fn row_of_the_naming(&self) -> Option<(usize, usize)> {
        let naming = self.tree.naming.as_ref()?;
        let tree = &self.model.menu.tree;
        let place = |path: &DocPath| tree.iter().position(|item| item.path == *path);
        match &naming.of {
            NameFor::NewRequest(into) | NameFor::NewFolder(into) => {
                let group = place(into)?;
                Some((group + 1, tree[group].depth + 1))
            }
            NameFor::Duplicate(path) => {
                let row = place(path)?;
                let below = tree[row + 1..].iter();
                let inside = below.take_while(|item| item.depth > tree[row].depth);
                Some((row + 1 + inside.count(), tree[row].depth))
            }
            NameFor::Rename(_) => None,
        }
    }

    pub(super) fn name_in_the_tree(&self, depth: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(naming) = &self.tree.naming else {
            return div().into_any_element();
        };
        let label: SharedString = self.label_of_the_naming(&naming.of).text(cx);
        let icon_room = match &naming.of {
            NameFor::Rename(path) | NameFor::Duplicate(path) => {
                match self.item_of_the_tree(path).map(|item| &item.kind) {
                    Some(TreeKind::Request { .. }) => 36.,
                    _ => 30.,
                }
            }
            NameFor::NewRequest(_) => 36.,
            NameFor::NewFolder(_) => 30.,
        };
        div()
            .id("tree-naming")
            .size_full()
            .flex()
            .items_center()
            .pl(px(8. + depth as f32 * STEP + icon_room))
            .pr(px(4.))
            .on_key_down(cx.listener(|screen, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    screen.leave_naming_in_the_tree(window, cx);
                }
            }))
            .child(div().flex_1().min_w_0().child(
                Field::new("tree-name", label, &naming.input).wrong(naming.problem.is_some()),
            ))
            .into_any_element()
    }
}
