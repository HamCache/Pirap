use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, FontWeight, Role, SharedString, Window, div, px};

use super::tabs::{OnPick, handles, on_arrow};
use super::{Named as _, Press, words};
use crate::theme::tokens;

#[derive(Debug, Clone)]
pub struct SwitchChoice<T> {
    pub value: T,
    pub name: SharedString,
}

#[derive(IntoElement)]
pub struct Switch<T: Clone + PartialEq + 'static> {
    id: ElementId,
    label: SharedString,
    choices: Vec<SwitchChoice<T>>,
    current: T,
    on_pick: OnPick<T>,
}

impl<T: Clone + PartialEq + 'static> Switch<T> {
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        choices: Vec<SwitchChoice<T>>,
        current: T,
        on_pick: impl Fn(&T, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            choices,
            current,
            on_pick: Rc::new(on_pick),
        }
    }
}

impl<T: Clone + PartialEq + 'static> RenderOnce for Switch<T> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = tokens(cx);
        let handles = handles(&self.id, self.choices.len(), window, cx);
        let choices = self.choices.iter();
        let values: Rc<Vec<T>> = Rc::new(choices.map(|choice| choice.value.clone()).collect());
        let tabs = self.choices.into_iter().enumerate().map(|(index, choice)| {
            let is_current = choice.value == self.current;
            let (pick, value) = (self.on_pick.clone(), choice.value);
            Press::new(("switch", index), choice.name.clone())
                .role(Role::Tab)
                .aria_selected(is_current)
                .focus(&handles[index])
                .tab_stop(is_current)
                .radius(6.)
                .ring_inside()
                .flex_1()
                .min_w_0()
                .h(px(26.))
                .text_color(if is_current {
                    tokens.accent
                } else {
                    tokens.muted
                })
                .when(is_current, |tab| {
                    tab.bg(tokens.switch_on).font_weight(FontWeight::SEMIBOLD)
                })
                .when(!is_current, |tab| {
                    tab.hover(|style| style.text_color(tokens.ink))
                })
                .on_click(move |_, window, cx| pick(&value, window, cx))
                .on_key_down(on_arrow(
                    index,
                    values.clone(),
                    handles.clone(),
                    self.on_pick.clone(),
                ))
                .child(words(choice.name).truncate())
        });
        div()
            .id(self.id)
            .role(Role::TabList)
            .named(self.label)
            .flex()
            .flex_1()
            .min_w_0()
            .gap(px(3.))
            .p(px(3.))
            .rounded(px(9.))
            .border_1()
            .border_color(tokens.line)
            .bg(tokens.switch)
            .children(tabs)
    }
}
