use std::time::Duration;

#[cfg(any(feature = "dev", debug_assertions))]
use gpui_kit::base::ElementExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Bounds, Context, Div, DragMoveEvent, Empty, FontWeight, Pixels, Point, Render,
    SharedString, Stateful, Subscription, Task, Window, anchored, deferred, div, point, px,
};
use pirap_application::session::{Place, TreeItem, TreeKind};
use pirap_components::words;
use pirap_domain::DocPath;
use pirap_text::Msg;
use pirap_themes::tokens;

use super::{ROW_HEIGHT, STEP};
use crate::screens::request::RequestScreen;
use crate::screens::request::model::{RequestCommand, TreeCommand};

const OPENS_AFTER: Duration = Duration::from_millis(700);
const NEAR_AN_EDGE: Pixels = px(28.);
const SCROLLS_BY: Pixels = px(10.);

struct DraggedRow;

struct Unseen;

impl Render for Unseen {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

pub(super) struct Drag {
    item: DocPath,
    pointer: Point<Pixels>,
    list: Bounds<Pixels>,
    opened: Vec<DocPath>,
    held: Option<(DocPath, Task<()>)>,
    _escape: Option<Subscription>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mark {
    Into(usize),
    Line { above: usize, depth: usize },
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Landing {
    Here { place: Place, mark: Mark },
    IntoItself,
}

fn is_a_group(item: &TreeItem) -> bool {
    !matches!(item.kind, TreeKind::Request { .. })
}

fn end_of(tree: &[TreeItem], row: usize) -> usize {
    let below = tree[row + 1..].iter();
    let inside = below.take_while(|item| item.depth > tree[row].depth);
    row + 1 + inside.count()
}

fn sibling_after(tree: &[TreeItem], row: usize) -> Option<DocPath> {
    let next = tree.get(end_of(tree, row))?;
    (next.depth == tree[row].depth).then(|| next.path.clone())
}

fn among_collections(tree: &[TreeItem], row: usize, part: f32) -> Landing {
    let top = (0..=row).rev().find(|&row| tree[row].depth == 0);
    let top = top.unwrap_or(0);
    let is_above = top == row && part < 0.5;
    let (before, above) = if is_above {
        (Some(tree[top].path.clone()), top)
    } else {
        (sibling_after(tree, top), end_of(tree, top))
    };
    Landing::Here {
        place: Place { into: None, before },
        mark: Mark::Line { above, depth: 0 },
    }
}

fn landing_at(tree: &[TreeItem], dragged: &DocPath, row: usize, part: f32) -> Option<Landing> {
    let moved = tree.iter().find(|item| item.path == *dragged)?;
    let over = tree.get(row)?;
    if moved.kind == TreeKind::Collection {
        return Some(among_collections(tree, row, part));
    }
    let goes_into = match over.kind {
        TreeKind::Collection => true,
        TreeKind::Folder => part >= 0.28 && (part <= 0.72 || over.is_open),
        TreeKind::Request { .. } => false,
    };
    let (into, before, mark) = if goes_into {
        let first = tree.get(row + 1).filter(|item| item.depth > over.depth);
        let before = first.map(|item| item.path.clone());
        let mark = if over.is_open {
            Mark::Line {
                above: row + 1,
                depth: over.depth + 1,
            }
        } else {
            Mark::Into(row)
        };
        (Some(over.path.clone()), before, mark)
    } else {
        let is_above = part < 0.5;
        let (before, above) = if is_above {
            (Some(over.path.clone()), row)
        } else {
            (sibling_after(tree, row), end_of(tree, row))
        };
        let mark = Mark::Line {
            above,
            depth: over.depth,
        };
        (over.path.enclosing_group(), before, mark)
    };
    let is_in_itself = into
        .as_ref()
        .is_some_and(|into| is_a_group(moved) && (into == dragged || dragged.holds(into)));
    if is_in_itself {
        return Some(Landing::IntoItself);
    }
    Some(Landing::Here {
        place: Place { into, before },
        mark,
    })
}

impl RequestScreen {
    fn begin_drag(&mut self, item: DocPath, window: &mut Window, cx: &mut Context<Self>) {
        self.close_tree_menu(window, cx);
        let screen = cx.entity().downgrade();
        let escape = cx.intercept_keystrokes(move |event, window, cx| {
            if event.keystroke.key != "escape" {
                return;
            }
            let Some(screen) = screen.upgrade() else {
                return;
            };
            let was_dragging = screen.update(cx, |screen, cx| screen.put_the_drag_back(cx));
            if was_dragging {
                cx.stop_active_drag(window);
                cx.stop_propagation();
            }
        });
        self.tree.drag = Some(Drag {
            item,
            pointer: window.mouse_position(),
            list: Bounds::default(),
            opened: Vec::new(),
            held: None,
            _escape: Some(escape),
        });
        cx.notify();
    }

    fn put_the_drag_back(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(drag) = self.tree.drag.take() else {
            return false;
        };
        for path in drag.opened {
            let command = RequestCommand::OpenGroup {
                path,
                is_open: false,
            };
            self.send(command, cx);
        }
        cx.notify();
        true
    }

    pub(super) fn forget_a_finished_drag(&mut self, cx: &mut Context<Self>) {
        let is_held = self
            .tree
            .drag
            .as_ref()
            .is_some_and(|drag| drag._escape.is_some());
        if is_held && !cx.has_active_drag() {
            let screen = cx.entity();
            cx.defer(move |cx| {
                screen.update(cx, |screen, cx| screen.put_the_drag_back(cx));
            });
        }
    }

    fn landing_of_the_drag(&self) -> Option<Landing> {
        let drag = self.tree.drag.as_ref()?;
        let tree = &self.model.menu.tree;
        if !drag.list.contains(&drag.pointer) || tree.is_empty() {
            return None;
        }
        let scrolled = self.side_scroll.0.borrow().base_handle.offset().y;
        let down = f32::from(drag.pointer.y - drag.list.top() - scrolled) / ROW_HEIGHT;
        let row = down - (self.lines_of_the_drafts() + 1) as f32;
        let last = tree.len() - 1;
        let (row, part) = match row {
            among_the_drafts if among_the_drafts < -1. => return None,
            on_the_heading if on_the_heading < 0. => (0, 0.),
            below if below >= tree.len() as f32 => (last, 1.),
            row => (row as usize, row.fract()),
        };
        landing_at(tree, &drag.item, row, part)
    }

    fn drag_over(
        &mut self,
        pointer: Point<Pixels>,
        list: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(drag) = &mut self.tree.drag else {
            return;
        };
        drag.pointer = pointer;
        drag.list = list;
        if list.contains(&pointer) {
            self.scroll_near_an_edge(pointer, list);
        }
        self.hold_over_a_closed_group(window, cx);
        cx.notify();
    }

    fn scroll_near_an_edge(&self, pointer: Point<Pixels>, list: Bounds<Pixels>) {
        let by = if pointer.y < list.top() + NEAR_AN_EDGE {
            SCROLLS_BY
        } else if pointer.y > list.bottom() - NEAR_AN_EDGE {
            -SCROLLS_BY
        } else {
            return;
        };
        let scroll = self.side_scroll.0.borrow();
        let now = scroll.base_handle.offset();
        let furthest = -scroll.base_handle.max_offset().y;
        let next = (now.y + by).max(furthest).min(px(0.));
        scroll.base_handle.set_offset(point(now.x, next));
    }

    fn hold_over_a_closed_group(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let over = match self.landing_of_the_drag() {
            Some(Landing::Here {
                mark: Mark::Into(row),
                ..
            }) => self.model.menu.tree.get(row).map(|item| item.path.clone()),
            _ => None,
        };
        let Some(drag) = &mut self.tree.drag else {
            return;
        };
        if drag.held.as_ref().map(|(path, _)| path) == over.as_ref() {
            return;
        }
        drag.held = over.map(|path| {
            let opens = path.clone();
            let wait = cx.spawn_in(window, async move |screen, cx| {
                cx.background_executor().timer(OPENS_AFTER).await;
                let _ = screen.update(cx, |screen, cx| screen.open_for_the_drag(opens, cx));
            });
            (path, wait)
        });
    }

    fn open_for_the_drag(&mut self, path: DocPath, cx: &mut Context<Self>) {
        let Some(drag) = &mut self.tree.drag else {
            return;
        };
        drag.opened.push(path.clone());
        let command = RequestCommand::OpenGroup {
            path,
            is_open: true,
        };
        self.send(command, cx);
    }

    fn drop_the_drag(&mut self, cx: &mut Context<Self>) {
        let Some(Landing::Here { place, .. }) = self.landing_of_the_drag() else {
            self.put_the_drag_back(cx);
            return;
        };
        if let Some(Drag { item, .. }) = self.tree.drag.take() {
            let command = TreeCommand::Move { item, place };
            self.send(RequestCommand::Tree(command), cx);
        }
        cx.notify();
    }

    pub(super) fn takes_a_drag(&self, list: Div, cx: &mut Context<Self>) -> Div {
        list.on_drag_move(
            cx.listener(|screen, event: &DragMoveEvent<DraggedRow>, window, cx| {
                screen.drag_over(event.event.position, event.bounds, window, cx);
            }),
        )
        .on_drop(cx.listener(|screen, _: &DraggedRow, _, cx| screen.drop_the_drag(cx)))
        .map(|list| self.shows_a_preview(list, cx))
    }

    fn shows_a_preview(&self, list: Div, cx: &mut Context<Self>) -> Div {
        #[cfg(any(feature = "dev", debug_assertions))]
        {
            let screen = cx.entity();
            list.on_prepaint(move |bounds, window, cx| {
                let screen = screen.clone();
                window.defer(cx, move |_, cx| {
                    screen.update(cx, |screen, cx| screen.place_the_preview(bounds, cx));
                });
            })
        }
        #[cfg(not(any(feature = "dev", debug_assertions)))]
        {
            let _ = cx;
            list
        }
    }

    pub(super) fn can_be_dragged(
        &self,
        row: Stateful<Div>,
        item: &DocPath,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let screen = cx.entity();
        let item = item.clone();
        row.on_drag(DraggedRow, move |_, _, window, cx| {
            let item = item.clone();
            screen.update(cx, |screen, cx| screen.begin_drag(item, window, cx));
            cx.new(|_| Unseen)
        })
    }

    pub(super) fn is_dragged(&self, path: &DocPath) -> bool {
        self.tree
            .drag
            .as_ref()
            .is_some_and(|drag| drag.item == *path || drag.item.holds(path))
    }

    pub(super) fn marks_of_the_drag(&self, row: usize, cx: &Context<Self>) -> Vec<AnyElement> {
        let tokens = tokens(cx);
        let line = |depth: usize| {
            let dot = div()
                .absolute()
                .left(px(-4.))
                .top(px(-3.))
                .size(px(8.))
                .rounded_full()
                .border_2()
                .border_color(tokens.accent);
            div()
                .absolute()
                .left(px(8. + depth as f32 * STEP))
                .right(px(8.))
                .h(px(2.))
                .rounded(px(2.))
                .bg(tokens.accent)
                .child(dot)
        };
        let is_last = row + 1 == self.model.menu.tree.len();
        match self.landing_of_the_drag() {
            Some(Landing::Here {
                mark: Mark::Into(into),
                ..
            }) if into == row => vec![
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(7.))
                    .border_2()
                    .border_color(tokens.accent)
                    .bg(tokens.accent.opacity(0.14))
                    .into_any_element(),
            ],
            Some(Landing::Here {
                mark: Mark::Line { above, depth },
                ..
            }) if above == row => vec![line(depth).top_0().into_any_element()],
            Some(Landing::Here {
                mark: Mark::Line { above, depth },
                ..
            }) if is_last && above == row + 1 => {
                vec![line(depth).bottom_0().into_any_element()]
            }
            _ => Vec::new(),
        }
    }

    pub(super) fn label_of_the_drag(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let drag = self.tree.drag.as_ref()?;
        let tokens = tokens(cx);
        let tree = &self.model.menu.tree;
        let name = tree.iter().find(|item| item.path == drag.item)?;
        let name = SharedString::from(name.name.clone());
        let why_not = (self.landing_of_the_drag() == Some(Landing::IntoItself))
            .then(|| Msg::TreeIntoItself.text(cx));
        let label = div()
            .flex()
            .flex_col()
            .max_w(px(250.))
            .px(px(11.))
            .py(px(6.))
            .rounded(px(9.))
            .border_1()
            .border_color(tokens.line)
            .bg(tokens.popover)
            .shadow_lg()
            .text_size(px(13.))
            .child(
                words(name)
                    .font_weight(FontWeight::SEMIBOLD)
                    .when(why_not.is_some(), |name| name.text_color(tokens.muted)),
            )
            .children(why_not.map(|why| words(why).text_color(tokens.red)));
        let at = drag.pointer + point(px(12.), px(10.));
        Some(
            deferred(anchored().position(at).snap_to_window().child(label))
                .with_priority(2)
                .into_any_element(),
        )
    }
}

#[cfg(any(feature = "dev", debug_assertions))]
impl RequestScreen {
    pub(super) fn preview_the_drag(&mut self, item: DocPath, row: usize, part: f32) {
        let line = (self.lines_of_the_drafts() + 1 + row) as f32 + part;
        self.tree.drag = Some(Drag {
            item,
            pointer: point(px(120.), px(line * ROW_HEIGHT)),
            list: Bounds::default(),
            opened: Vec::new(),
            held: None,
            _escape: None,
        });
    }

    fn place_the_preview(&mut self, list: Bounds<Pixels>, cx: &mut Context<Self>) {
        let Some(drag) = &mut self.tree.drag else {
            return;
        };
        if drag._escape.is_none() && drag.list != list {
            drag.pointer = drag.pointer - drag.list.origin + list.origin;
            drag.list = list;
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_is_split_into_the_halves_the_draft_uses() {
        let item = |path: &str, kind: TreeKind, depth: usize, is_open: bool| TreeItem {
            path: path.parse().unwrap(),
            kind,
            name: path.to_owned(),
            depth,
            is_open,
            is_shown: true,
            has_draft: false,
            problem: None,
        };
        let request = || TreeKind::Request {
            method: "GET".to_owned(),
        };
        let orders = "collections/orders/collection.yaml";
        let folder = "collections/orders/realtime/folder.yaml";
        let tree = [
            item(orders, TreeKind::Collection, 0, true),
            item(folder, TreeKind::Folder, 1, false),
            item("collections/orders/list.yaml", request(), 1, false),
        ];
        let list = &tree[2].path;
        let into = |part| match landing_at(&tree, list, 1, part) {
            Some(Landing::Here { place, mark }) => (place.into, mark),
            other => panic!("{other:?}"),
        };
        let folder = Some(tree[1].path.clone());
        assert_eq!(into(0.5), (folder, Mark::Into(1)));
        let above = Some(tree[0].path.clone());
        let line = |above| Mark::Line { above, depth: 1 };
        assert_eq!(into(0.2), (above.clone(), line(1)));
        assert_eq!(into(0.8), (above, line(2)));
        assert_eq!(
            landing_at(&tree, &tree[1].path, 1, 0.5),
            Some(Landing::IntoItself)
        );
    }
}
