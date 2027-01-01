use std::time::Duration;

use gpui_kit::base::Button as BaseButton;
use gpui_kit::prelude::*;
use gpui_kit::{
    Animation, AnimationExt as _, AnyElement, App, ClickEvent, CursorStyle, ElementId, FocusHandle,
    FontWeight, Interactivity, Rgba, Role, SharedString, StyleRefinement, Styled, Transformation,
    Window, div, percentage, px, relative,
};
use pirap_icons::Icon;
use pirap_text::without_word_ends;
use pirap_themes::{LINE_HEIGHT, look, painted, tokens};

use crate::utilities::focus::ring;
use crate::{ModalFocus, focus_ring, words};

const ONE_TURN: Duration = Duration::from_secs(1);

#[derive(IntoElement)]
pub struct Press {
    id: ElementId,
    base: BaseButton,
    focus: Option<FocusHandle>,
    radius: f32,
    ring_offset: f32,
    is_disabled: bool,
    always_shows_focus: bool,
    children: Vec<AnyElement>,
}

impl Press {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        let id = id.into();
        let label = without_word_ends(&label.into());
        Self {
            base: BaseButton::new(id.clone())
                .accessibility_label(label)
                .line_height(relative(LINE_HEIGHT)),
            id,
            focus: None,
            radius: 8.,
            ring_offset: 2.,
            is_disabled: false,
            always_shows_focus: false,
            children: Vec::new(),
        }
    }

    pub fn role(mut self, role: Role) -> Self {
        self.base = self.base.role(role);
        self
    }

    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = radius;
        self
    }

    pub fn ring_inside(mut self) -> Self {
        self.ring_offset = -2.;
        self
    }

    pub fn focus(mut self, focus: &FocusHandle) -> Self {
        self.focus = Some(focus.clone());
        self
    }

    pub fn leaves_the_focus(mut self) -> Self {
        self.base = self.base.focusable(false).tab_stop(false);
        self
    }

    pub fn tab_stop(mut self, is_stop: bool) -> Self {
        self.base = self.base.tab_stop(is_stop);
        self
    }

    pub fn disabled(mut self, is_disabled: bool) -> Self {
        self.is_disabled = is_disabled;
        self.base = self.base.disabled(is_disabled);
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.base = self.base.on_click(handler);
        self
    }
}

impl Styled for Press {
    fn style(&mut self) -> &mut StyleRefinement {
        self.base.style()
    }
}

impl InteractiveElement for Press {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.base.interactivity()
    }

    fn hover(mut self, style: impl FnOnce(StyleRefinement) -> StyleRefinement) -> Self {
        self.base = self.base.hover(style);
        self
    }

    fn group_hover(
        mut self,
        group: impl Into<SharedString>,
        style: impl FnOnce(StyleRefinement) -> StyleRefinement,
    ) -> Self {
        self.base = self.base.group_hover(group, style);
        self
    }
}

impl StatefulInteractiveElement for Press {}

impl ParentElement for Press {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Press {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = self.focus.unwrap_or_else(|| {
            window
                .use_keyed_state(self.id, cx, |_, cx| cx.focus_handle())
                .read(cx)
                .clone()
        });
        let ring = if self.always_shows_focus {
            focus
                .is_focused(window)
                .then(|| ring(self.radius, self.ring_offset, cx))
        } else {
            focus_ring(&focus, self.radius, self.ring_offset, window, cx)
        };
        let cursor = if self.is_disabled {
            CursorStyle::Arrow
        } else {
            CursorStyle::PointingHand
        };
        self.base
            .track_focus(&focus)
            .relative()
            .rounded(px(self.radius))
            .cursor(cursor)
            .children(self.children)
            .children(ring)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    Plain,
    Primary,
    Save,
    Danger,
    Quiet,
}

#[derive(IntoElement)]
pub struct Button {
    press: Press,
    label: SharedString,
    icon: Option<Icon>,
    kind: ButtonKind,
    is_code: bool,
    is_disabled: bool,
    is_working: bool,
}

impl Button {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        let label = label.into();
        Self {
            press: Press::new(id, label.clone()),
            label,
            icon: None,
            kind: ButtonKind::Plain,
            is_code: false,
            is_disabled: false,
            is_working: false,
        }
    }

    pub fn kind(mut self, kind: ButtonKind) -> Self {
        self.kind = kind;
        self
    }

    pub fn primary(self) -> Self {
        self.kind(ButtonKind::Primary)
    }

    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn code(mut self) -> Self {
        self.is_code = true;
        self
    }

    pub fn accessibility_label(mut self, label: impl Into<SharedString>) -> Self {
        let label = without_word_ends(&label.into());
        self.press.base = self.press.base.accessibility_label(label);
        self
    }

    pub fn working(mut self, is_working: bool) -> Self {
        self.is_working = is_working;
        self.press = self.press.when(is_working, |press| press.disabled(true));
        self
    }

    pub fn safe(mut self, modal: &ModalFocus) -> Self {
        self.press = self.press.focus(modal.safe());
        self.press.always_shows_focus = true;
        self
    }

    pub fn disabled(mut self, is_disabled: bool) -> Self {
        self.is_disabled = is_disabled;
        self.press = self.press.disabled(is_disabled);
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.press = self.press.on_click(handler);
        self
    }
}

impl Styled for Button {
    fn style(&mut self) -> &mut StyleRefinement {
        self.press.style()
    }
}

impl RenderOnce for Button {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = tokens(cx);
        let (background, edge, ink) = match self.kind {
            ButtonKind::Plain => (tokens.button, tokens.line, tokens.ink),
            ButtonKind::Primary => (tokens.accent, tokens.accent, tokens.on_accent),
            ButtonKind::Save => (tokens.button, tokens.accent, tokens.accent),
            ButtonKind::Danger => (tokens.button, tokens.line, tokens.red),
            ButtonKind::Quiet => (tokens.button, tokens.line, tokens.muted),
        };
        let is_strong = matches!(self.kind, ButtonKind::Primary | ButtonKind::Save);
        let gradient = look(cx)
            .primary
            .clone()
            .filter(|_| self.kind == ButtonKind::Primary);
        let label = if self.is_code {
            crate::code(self.label).text_size(px(12.))
        } else {
            words(self.label)
        };
        self.press
            .flex_none()
            .min_h(px(32.))
            .px(px(13.))
            .py(px(4.))
            .gap(px(7.))
            .border_1()
            .when(gradient.is_none(), |button| {
                button.border_color(edge).bg(background)
            })
            .when(gradient.is_some(), |button| {
                button.border_color(gpui_kit::transparent_black())
            })
            .text_color(ink)
            .whitespace_nowrap()
            .when(is_strong, |button| button.font_weight(FontWeight::SEMIBOLD))
            .when(self.is_disabled && !self.is_working, |button| {
                button.opacity(0.5)
            })
            .hover(|style| style.border_color(tokens.accent))
            .children(gradient.map(|gradient| painted(gradient, 8., 1.)))
            .children(
                self.icon
                    .map(|icon| div().relative().child(icon.sized(16.).text_color(ink))),
            )
            .children(self.is_working.then(|| spinner(ink)))
            .child(label.relative())
    }
}

fn spinner(ink: Rgba) -> impl IntoElement {
    let icon = Icon::Spinner.sized(16.).text_color(ink);
    let turning = Animation::new(ONE_TURN).repeat();
    div()
        .relative()
        .child(icon.with_animation("working", turning, |icon, turned| {
            icon.with_transformation(Transformation::rotate(percentage(turned)))
        }))
}

#[derive(IntoElement)]
pub struct IconButton {
    press: Press,
    icon: Icon,
    is_on: bool,
    is_open: bool,
    size: f32,
}

impl IconButton {
    pub fn new(id: impl Into<ElementId>, icon: Icon, label: impl Into<SharedString>) -> Self {
        Self {
            press: Press::new(id, label).radius(7.),
            icon,
            is_on: false,
            is_open: false,
            size: 30.,
        }
    }

    pub fn disabled(mut self, is_disabled: bool) -> Self {
        self.press = self
            .press
            .disabled(is_disabled)
            .when(is_disabled, |press| press.opacity(0.5));
        self
    }

    pub fn safe(mut self, modal: &ModalFocus) -> Self {
        self.press = self.press.focus(modal.safe());
        self.press.always_shows_focus = true;
        self
    }

    pub fn small(mut self) -> Self {
        self.size = 24.;
        self
    }

    pub fn opens_a_menu(mut self, is_open: bool) -> Self {
        self.press = self.press.aria_expanded(is_open);
        self.is_open = is_open;
        self
    }

    pub fn on(mut self, is_on: bool) -> Self {
        self.is_on = is_on;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.press = self.press.on_click(handler);
        self
    }
}

impl RenderOnce for IconButton {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = tokens(cx);
        let ink = if self.is_on {
            tokens.accent
        } else {
            tokens.muted
        };
        self.press
            .flex_none()
            .size(px(self.size))
            .border_1()
            .map(|press| {
                if self.is_open {
                    press.border_color(tokens.line).bg(tokens.button)
                } else {
                    press.border_color(gpui_kit::transparent_black())
                }
            })
            .hover(|style| style.border_color(tokens.line).bg(tokens.button))
            .child(self.icon.sized(16.).text_color(ink))
    }
}
