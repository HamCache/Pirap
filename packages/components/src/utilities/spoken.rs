use std::panic::Location;

use gpui_kit::accesskit::{Live, Node};
use gpui_kit::base::{ObservedElement, TestSupportExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Bounds, Div, Element, ElementId, GlobalElementId, InspectorElementId, LayoutId, Pixels,
    Role, SharedString, Stateful, Window, div,
};
use pirap_text::without_word_ends;

type Inner = ObservedElement<Stateful<Div>>;

pub struct Spoken(Inner);

pub fn spoken(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Spoken {
    let text = without_word_ends(&text.into());
    let node = div().id(id).role(Role::Status).aria_value(text);
    Spoken(node.absolute().size_0().test_support())
}

impl Element for Spoken {
    type RequestLayoutState = <Inner as Element>::RequestLayoutState;
    type PrepaintState = <Inner as Element>::PrepaintState;

    fn id(&self) -> Option<ElementId> {
        Element::id(&self.0)
    }

    fn source_location(&self) -> Option<&'static Location<'static>> {
        self.0.source_location()
    }

    fn a11y_role(&self) -> Option<Role> {
        self.0.a11y_role()
    }

    fn write_a11y_info(&self, node: &mut Node) {
        self.0.write_a11y_info(node);
        node.set_live(Live::Polite);
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        self.0.request_layout(id, inspector, window, cx)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        self.0.prepaint(id, inspector, bounds, layout, window, cx)
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.0
            .paint(id, inspector, bounds, layout, prepaint, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_screen_reader_says_the_text_without_a_move_of_the_focus() {
        let spoken = spoken("said", "Git is now 3 of 8");
        let role = spoken.a11y_role().expect("the text has a role");
        assert_eq!(role, Role::Status);
        let mut node = Node::new(role);
        spoken.write_a11y_info(&mut node);
        assert_eq!(node.live(), Some(Live::Polite));
        assert_eq!(node.value(), Some("Git is now 3 of 8"));
    }
}
