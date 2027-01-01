use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, FontWeight, Role, SharedString, Window, div, px};
use pirap_themes::tokens;

use super::{OnPick, handles, on_arrow};
use crate::{Named as _, Press, words};

const DOT: f32 = 7.;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mark {
    Nothing,
    Count(SharedString),
    Dot,
}

#[derive(Debug, Clone)]
pub struct TabChoice<T> {
    pub value: T,
    pub name: SharedString,
    pub mark: Mark,
    pub spoken: SharedString,
}

impl<T> TabChoice<T> {
    pub fn new(value: T, name: impl Into<SharedString>) -> Self {
        let name = name.into();
        Self {
            value,
            spoken: name.clone(),
            name,
            mark: Mark::Nothing,
        }
    }

    pub fn mark(mut self, mark: Mark, spoken: impl Into<SharedString>) -> Self {
        self.mark = mark;
        self.spoken = spoken.into();
        self
    }
}

#[derive(IntoElement)]
pub struct TabRow<T: Clone + PartialEq + 'static> {
    id: SharedString,
    label: SharedString,
    choices: Vec<TabChoice<T>>,
    current: T,
    on_pick: OnPick<T>,
}

impl<T: Clone + PartialEq + 'static> TabRow<T> {
    pub fn new(
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        choices: Vec<TabChoice<T>>,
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

impl<T: Clone + PartialEq + 'static> RenderOnce for TabRow<T> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = tokens(cx);
        let handles = handles(
            &ElementId::from(self.id.clone()),
            self.choices.len(),
            window,
            cx,
        );
        let values = self.choices.iter().map(|choice| choice.value.clone());
        let values: Rc<Vec<T>> = Rc::new(values.collect());
        let id = self.id.clone();
        let tabs = self.choices.into_iter().enumerate().map(|(index, choice)| {
            let is_current = choice.value == self.current;
            let (pick, value) = (self.on_pick.clone(), choice.value);
            let mark = match choice.mark {
                Mark::Nothing => None,
                Mark::Count(count) => {
                    Some(words(count).text_color(tokens.accent).into_any_element())
                }
                Mark::Dot => Some(
                    div()
                        .size(px(DOT))
                        .rounded_full()
                        .bg(tokens.accent)
                        .into_any_element(),
                ),
            };
            Press::new(SharedString::from(format!("{id}-{index}")), choice.spoken)
                .role(Role::Tab)
                .aria_selected(is_current)
                .focus(&handles[index])
                .tab_stop(is_current)
                .ring_inside()
                .radius(4.)
                .flex_none()
                .h(px(38.))
                .px(px(3.))
                .gap(px(5.))
                .border_b_2()
                .border_color(if is_current {
                    tokens.accent.into()
                } else {
                    gpui_kit::transparent_black()
                })
                .text_color(if is_current { tokens.ink } else { tokens.muted })
                .font_weight(if is_current {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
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
                .child(words(choice.name).whitespace_nowrap())
                .children(mark)
        });
        div()
            .id(self.id)
            .role(Role::TabList)
            .named(self.label)
            .flex()
            .flex_none()
            .w_full()
            .overflow_x_scroll()
            .gap(px(14.))
            .px(px(16.))
            .border_b_1()
            .border_color(tokens.line)
            .children(tabs)
    }
}
