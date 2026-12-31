use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, FontWeight, Role, Window, div, linear_color_stop, linear_gradient, px,
};
use pirap_components::{Named as _, Press, menu_badge, words};
use pirap_text::{Msg, digits};
use pirap_themes::tokens;

use crate::shared::Menu;

pub const RAIL_WIDTH: f32 = 84.;

pub fn rail(
    current: Menu,
    waiting: impl Fn(Menu) -> usize,
    on_pick: impl Fn(Menu, &mut Window, &mut App) + Clone + 'static,
    cx: &App,
) -> AnyElement {
    let tokens = tokens(cx);
    let item = |menu: Menu| {
        let is_current = menu == current;
        let name = menu.name().text(cx);
        let count = waiting(menu);
        let label = if count == 0 {
            name.clone()
        } else {
            Msg::RailWaiting {
                menu: name.to_string(),
                count: digits(count as u64),
            }
            .text(cx)
        };
        let (from, to) = tokens.current;
        let on_pick = on_pick.clone();
        let icon_ink = if is_current {
            tokens.current_icon
        } else {
            tokens.ink
        };
        Press::new(("menu", menu as usize), label)
            .role(Role::Tab)
            .aria_selected(is_current)
            .radius(10.)
            .ring_inside()
            .flex_col()
            .w_full()
            .py(px(8.))
            .gap(px(3.))
            .text_size(px(11.))
            .line_height(px(15.))
            .text_color(if is_current {
                tokens.current_ink
            } else {
                tokens.ink
            })
            .when(is_current, |item| {
                item.font_weight(FontWeight::SEMIBOLD).bg(linear_gradient(
                    100.,
                    linear_color_stop(from, 0.),
                    linear_color_stop(to, 1.),
                ))
            })
            .when(!is_current, |item| {
                item.hover(|style| style.bg(tokens.hover))
            })
            .on_click(move |_, window, cx| on_pick(menu, window, cx))
            .child(
                div()
                    .relative()
                    .child(menu.icon().sized(20.).text_color(icon_ink))
                    .children(
                        menu_badge(count, cx)
                            .map(|badge| badge.absolute().top(px(-6.)).left(px(17.))),
                    ),
            )
            .child(words(name).whitespace_nowrap())
    };
    div()
        .id("rail")
        .test_support()
        .role(Role::TabList)
        .named(Msg::RailLabel.text(cx))
        .flex()
        .flex_col()
        .flex_none()
        .w(px(RAIL_WIDTH))
        .h_full()
        .px(px(6.))
        .py(px(10.))
        .gap(px(4.))
        .border_r_1()
        .border_color(tokens.line)
        .children(
            Menu::ALL
                .into_iter()
                .filter(|menu| *menu != Menu::Settings)
                .map(item),
        )
        .child(div().flex_1())
        .child(item(Menu::Settings))
        .into_any_element()
}
