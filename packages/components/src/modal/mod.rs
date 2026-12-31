use gpui_kit::base::{FocusTrapElement as _, TestSupportExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, BoxShadow, Context, FocusHandle, FontWeight, Global, MouseButton, Overflow,
    Role, SharedString, StyleRefinement, Subscription, Window, anchored, black, deferred, div,
    point, px,
};
use pirap_themes::tokens;

use crate::Named as _;
use crate::words;

const MODAL_LAYER: usize = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModalKind {
    Question,
    Form,
}

struct ModalOpened;

impl Global for ModalOpened {}

pub fn when_a_modal_opens<T: 'static>(
    cx: &mut Context<T>,
    then: impl FnMut(&mut T, &mut Context<T>) + 'static,
) -> Subscription {
    cx.observe_global::<ModalOpened>(then)
}

pub struct ModalFocus {
    frame: FocusHandle,
    safe: FocusHandle,
    before: Option<FocusHandle>,
}

impl ModalFocus {
    pub fn open(window: &mut Window, cx: &mut App) -> Self {
        let before = window.focused(cx);
        let safe = cx.focus_handle();
        safe.focus(window, cx);
        cx.set_global(ModalOpened);
        Self {
            frame: cx.focus_handle(),
            safe,
            before,
        }
    }

    pub fn safe(&self) -> &FocusHandle {
        &self.safe
    }

    pub fn close(self, window: &mut Window, cx: &mut App) {
        match self.before {
            Some(before) => before.focus(window, cx),
            None => window.blur(cx),
        }
    }
}

#[derive(IntoElement)]
pub struct ModalFrame {
    id: &'static str,
    name: SharedString,
    kind: ModalKind,
    frame: FocusHandle,
    style: StyleRefinement,
    children: Vec<AnyElement>,
}

impl ModalFrame {
    pub fn new(
        id: &'static str,
        name: impl Into<SharedString>,
        kind: ModalKind,
        focus: &ModalFocus,
    ) -> Self {
        Self {
            id,
            name: name.into(),
            kind,
            frame: focus.frame.clone(),
            style: StyleRefinement::default(),
            children: Vec::new(),
        }
    }
}

impl Styled for ModalFrame {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl ParentElement for ModalFrame {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for ModalFrame {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = tokens(cx);
        let role = match self.kind {
            ModalKind::Question => Role::AlertDialog,
            ModalKind::Form => Role::Dialog,
        };
        let mut panel = div()
            .id("modal-panel")
            .test_support()
            .role(role)
            .named(self.name)
            .flex()
            .max_w_full()
            .max_h_full()
            .rounded(px(14.))
            .border_1()
            .border_color(tokens.line)
            .bg(tokens.popover)
            .text_color(tokens.ink)
            .shadow(vec![
                BoxShadow::new(px(0.), px(24.), black().opacity(0.4)).blur_radius(px(60.)),
            ])
            .children(self.children);
        panel.style().refine(&self.style);
        let scrim = div()
            .flex()
            .items_center()
            .justify_center()
            .w(window.viewport_size().width)
            .h(window.viewport_size().height)
            .p(px(16.))
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .bg(tokens.scrim)
            .child(panel)
            .focus_trap(self.id, &self.frame);
        deferred(anchored().position(point(px(0.), px(0.))).child(scrim)).with_priority(MODAL_LAYER)
    }
}

#[derive(IntoElement)]
pub struct Modal {
    frame: ModalFrame,
    title: SharedString,
    width: f32,
    about: Option<AnyElement>,
    children: Vec<AnyElement>,
    actions: Vec<AnyElement>,
}

impl Modal {
    pub fn new(
        id: &'static str,
        title: impl Into<SharedString>,
        kind: ModalKind,
        focus: &ModalFocus,
    ) -> Self {
        let title = title.into();
        Self {
            frame: ModalFrame::new(id, title.clone(), kind, focus),
            title,
            width: 490.,
            about: None,
            children: Vec::new(),
            actions: Vec::new(),
        }
    }

    pub fn wide(mut self) -> Self {
        self.width = 620.;
        self
    }

    pub fn about(mut self, about: impl IntoElement) -> Self {
        self.about = Some(about.into_any_element());
        self
    }

    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }

    pub fn space(self) -> Self {
        self.action(div().flex_1())
    }
}

impl ParentElement for Modal {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Modal {
    fn render(mut self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        self.frame.style().overflow.y = Some(Overflow::Scroll);
        self.frame
            .flex_col()
            .w(px(self.width))
            .px(px(22.))
            .pt(px(20.))
            .pb(px(18.))
            .child(
                words(self.title)
                    .text_size(px(16.))
                    .font_weight(FontWeight::BOLD),
            )
            .children(
                self.about
                    .map(|about| div().mt(px(4.)).text_color(tokens(cx).muted).child(about)),
            )
            .child(div().h(px(14.)).flex_none())
            .children(self.children)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.))
                    .children(self.actions),
            )
    }
}
